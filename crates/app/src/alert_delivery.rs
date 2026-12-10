//! Delivery receipts contain safe errors, never credentials or URLs.
use super::{DeliveryStatus, EMAIL_PASSWORD, EmailTo, TELEGRAM_TOKEN, send_email};
use crate::i18n::{msg, nt};
use crossbeam_channel::{Receiver, Sender, unbounded};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeliveryResult {
    pub channel: String,
    pub status: DeliveryStatus,
    pub reason: Option<String>,
}

impl DeliveryResult {
    pub fn failed(channel: &str, reason: String) -> Self {
        Self {
            channel: channel.into(),
            status: DeliveryStatus::Failed,
            reason: Some(reason),
        }
    }

    fn pending(channel: &str) -> Self {
        Self {
            channel: channel.into(),
            status: DeliveryStatus::Pending,
            reason: None,
        }
    }

    fn finish(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => self.status = DeliveryStatus::Success,
            Err(e) => {
                self.status = DeliveryStatus::Failed;
                self.reason = Some(e);
            }
        }
    }
}

pub struct Delivery {
    pub id: i64,
    pub title: String,
    pub body: String,
    pub notify: bool,
    pub sound: bool,
    pub webhook: String,
    pub telegram: bool,
    pub telegram_chat: Option<String>,
    pub email_requested: bool,
    pub email: Option<EmailTo>,
}

impl Delivery {
    pub fn pending_results(&self) -> Vec<DeliveryResult> {
        let mut results = Vec::new();
        if self.notify {
            results.push(DeliveryResult::pending(nt!("Desktop notification")));
        }
        if !self.webhook.trim().is_empty() {
            results.push(DeliveryResult::pending(nt!("Webhook")));
        }
        if self.telegram {
            results.push(if self.telegram_chat.is_none() {
                DeliveryResult::failed(nt!("Telegram"), msg!("No Telegram chat ID is configured."))
            } else {
                DeliveryResult::pending(nt!("Telegram"))
            });
        }
        if self.email_requested {
            results.push(if self.email.is_none() {
                DeliveryResult::failed(nt!("Email"), msg!("Email server, login or recipient is missing."))
            } else {
                DeliveryResult::pending(nt!("Email"))
            });
        }
        if results.is_empty() {
            results.push(DeliveryResult {
                channel: nt!("In-app message").into(),
                status: DeliveryStatus::Success,
                reason: None,
            });
        }
        results
    }
}

type Receipt = (i64, Vec<DeliveryResult>);
type Worker = (
    Option<Sender<Delivery>>,
    Receiver<Receipt>,
    Option<std::thread::JoinHandle<()>>,
);

pub fn deliverer() -> Worker {
    let (receipt_tx, receipt_rx) = unbounded();
    if std::env::var_os("OPENTERN_HEADLESS").is_some() && !crate::browser_worker::enabled() {
        return (None, receipt_rx, None);
    }
    let (tx, rx) = unbounded::<Delivery>();
    let handle = std::thread::Builder::new()
        .name("alert-delivery".into())
        .spawn(move || {
            for d in rx {
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| deliver(&d))).unwrap_or_else(|_| {
                        d.pending_results()
                            .into_iter()
                            .map(|mut r| {
                                if r.status == DeliveryStatus::Pending {
                                    r.finish(Err(msg!("The delivery worker could not finish this request.")));
                                }
                                r
                            })
                            .collect()
                    });
                let _ = receipt_tx.send((d.id, result));
            }
        })
        .ok();
    if handle.is_some() {
        (Some(tx), receipt_rx, handle)
    } else {
        (None, receipt_rx, None)
    }
}

/// Network errors are classified without formatting raw errors, which
/// may include a webhook path, Telegram token or an SMTP credential.
fn http_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(code) => msg!("The server returned HTTP {code}."),
        ureq::Error::Timeout(_) => msg!("The request timed out."),
        ureq::Error::HostNotFound => msg!("The server name could not be resolved."),
        ureq::Error::BadUri(_) | ureq::Error::Http(_) => msg!("The server URL or request is invalid."),
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => {
            msg!("The server redirected the request. Use the final webhook address.")
        }
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => msg!("TLS verification failed. Check the server certificate."),
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            msg!("The server refused the connection.")
        }
        _ => msg!("The connection failed. Check the address, network and TLS certificate."),
    }
}

/// Accept the raw BotFather token and the `bot` prefix copied from API URLs.
/// Validate before constructing a credential-bearing URL; errors stay generic.
pub(crate) fn normalize_telegram_token(value: &str) -> Result<&str, String> {
    let value = value.trim();
    let token = if value.get(..3).is_some_and(|prefix| prefix.eq_ignore_ascii_case("bot")) {
        &value[3..]
    } else {
        value
    };
    if let Some((id, secret)) = token.split_once(':')
        && !id.is_empty()
        && id.bytes().all(|c| c.is_ascii_digit())
        && !secret.is_empty()
        && secret
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return Ok(token);
    }
    Err(nt!("Invalid Telegram bot token. Paste the token from @BotFather.").into())
}

fn telegram_url(token: &str) -> Result<String, String> {
    let token = normalize_telegram_token(token)?;
    Ok(format!("https://api.telegram.org/bot{token}/sendMessage"))
}

fn telegram_error(code: Option<u64>) -> String {
    match code {
        Some(400) => msg!("Telegram rejected the chat ID or message format (400)."),
        Some(401) => msg!("Telegram rejected the bot token (401)."),
        Some(403) => msg!("The bot cannot send to this chat (403)."),
        Some(404) => msg!("Telegram could not find the bot (404). Check the bot token."),
        Some(429) => msg!("Telegram rate limit reached (429)."),
        Some(code) => msg!("Telegram returned error {code}."),
        None => msg!("Telegram did not accept the message."),
    }
}

fn telegram_http_error(error: ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(code) => telegram_error(Some(u64::from(code))),
        other => http_error(other),
    }
}

fn deliver(d: &Delivery) -> Vec<DeliveryResult> {
    let mut results = d.pending_results();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(0)
        .build()
        .into();
    for r in &mut results {
        if r.status != DeliveryStatus::Pending {
            continue;
        }
        let outcome = match r.channel.as_str() {
            "Desktop notification" => {
                if crate::browser_worker::enabled() {
                    crate::browser_worker::notify(&d.title, &d.body, d.sound);
                    r.finish(Ok(()));
                    continue;
                }
                let mut n = notify_rust::Notification::new();
                n.summary(&d.title).body(&d.body).appname("wantotrading");
                if d.sound {
                    n.sound_name("message-new-instant");
                }
                n.show().map(|_| ()).map_err(|_| {
                    msg!("The operating system could not show the notification. Check notification permissions.")
                })
            }
            "Webhook" => {
                let json = serde_json::from_str::<serde_json::Value>(&d.body).is_ok();
                agent
                    .post(d.webhook.trim())
                    .header(
                        "Content-Type",
                        if json {
                            "application/json"
                        } else {
                            "text/plain; charset=utf-8"
                        },
                    )
                    .send(&d.body)
                    .map(|res| res.status().as_u16())
                    .map_err(http_error)
                    .and_then(|code| {
                        if (200..300).contains(&code) {
                            Ok(())
                        } else {
                            Err(msg!("The server returned HTTP {code}."))
                        }
                    })
            }
            "Telegram" => match opentern_core::secrets::get(TELEGRAM_TOKEN) {
                None => Err(msg!("No Telegram bot token is saved in the keychain.")),
                Some(token) => telegram_url(&token).and_then(|url| {
                    let text = format!("{}\n{}", d.title, d.body);
                    agent
                        .post(&url)
                        .send_form([
                            ("chat_id", d.telegram_chat.as_deref().unwrap_or("").trim()),
                            ("text", text.as_str()),
                        ])
                        .map_err(telegram_http_error)
                        .and_then(|mut res| {
                            let body = res.body_mut().read_to_string().map_err(http_error)?;
                            telegram_response(&body)
                        })
                }),
            },
            "Email" => match opentern_core::secrets::get(EMAIL_PASSWORD) {
                None => Err(msg!("No email password is saved in the keychain.")),
                Some(password) => send_email(
                    d.email.as_ref().expect("validated email settings"),
                    &password,
                    &d.title,
                    &d.body,
                ),
            },
            _ => Ok(()),
        };
        r.finish(outcome);
    }
    results
}

fn telegram_response(body: &str) -> Result<(), String> {
    let json: serde_json::Value =
        serde_json::from_str(body).map_err(|_| msg!("Telegram returned an invalid response."))?;
    if json.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        return Ok(());
    }
    // Telegram descriptions are remote text and can echo credentials or
    // user content; expose a useful safe reason for its documented codes.
    Err(telegram_error(json.get("error_code").and_then(|v| v.as_u64())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telegram_accepts_a_raw_or_prefixed_token_without_doubling_bot() {
        let expected = "https://api.telegram.org/bot12345:test_token/sendMessage";
        for value in [
            "12345:test_token",
            "bot12345:test_token",
            "  bot12345:test_token\r\n",
            "BOT12345:test_token",
        ] {
            assert_eq!(telegram_url(value).unwrap(), expected);
            assert_eq!(normalize_telegram_token(value).unwrap(), "12345:test_token");
        }
        for value in [
            "",
            "bot",
            "botbot12345:test_token",
            "abc:test_token",
            "12345:",
            "12345:private/path",
            "12345:private?query",
            "https://api.telegram.org/bot12345:test_token",
        ] {
            let error = telegram_url(value).unwrap_err();
            assert!(!error.contains("12345") && !error.contains("private") && !error.contains("test_token"));
        }
    }

    #[test]
    fn telegram_http_failures_have_safe_channel_specific_reasons() {
        for code in [400, 401, 403, 404, 429, 500] {
            let reason = telegram_http_error(ureq::Error::StatusCode(code));
            assert!(reason.contains(&code.to_string()), "{reason}");
            let body = serde_json::json!({"ok": false, "error_code": code, "description": "private-token"});
            assert_eq!(telegram_response(&body.to_string()).unwrap_err(), reason);
            assert!(!reason.contains("private-token"));
        }
        assert!(telegram_http_error(ureq::Error::StatusCode(404)).contains("bot token"));
    }
    #[test]
    fn telegram_checks_the_api_result_not_just_http() {
        assert!(telegram_response(r#"{"ok":true}"#).is_ok());
        assert!(
            telegram_response(r#"{"ok":false,"error_code":403,"description":"secret"}"#)
                .unwrap_err()
                .contains("403")
        );
        assert!(
            !telegram_response(r#"{"ok":false,"description":"secret"}"#)
                .unwrap_err()
                .contains("secret")
        );
        assert!(telegram_response("not json").is_err());
    }

    #[test]
    fn missing_channel_configuration_is_a_failure() {
        let d = Delivery {
            id: 1,
            title: String::new(),
            body: String::new(),
            notify: false,
            sound: false,
            webhook: String::new(),
            telegram: true,
            telegram_chat: None,
            email_requested: true,
            email: None,
        };
        let results = d.pending_results();
        assert_eq!(results.len(), 2);
        assert!(
            results
                .iter()
                .all(|r| r.status == DeliveryStatus::Failed && r.reason.is_some())
        );
    }

    #[test]
    fn webhook_failure_has_a_status_without_exposing_the_url() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut buf = [0; 4096];
            let mut request = Vec::new();
            loop {
                let n = socket.read(&mut buf).unwrap();
                assert!(n > 0, "request ended before its body");
                request.extend_from_slice(&buf[..n]);
                if let Some(end) = request.windows(4).position(|s| s == b"\r\n\r\n") {
                    let header = String::from_utf8_lossy(&request[..end]);
                    let length = header
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
                assert!(request.len() < 64 * 1024);
            }
            socket
                .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        });
        let d = Delivery {
            id: 1,
            title: "Test".into(),
            body: "test".into(),
            notify: false,
            sound: false,
            webhook: format!("http://{address}/private-token?key=secret"),
            telegram: false,
            telegram_chat: None,
            email_requested: false,
            email: None,
        };
        let receipts = deliver(&d);
        server.join().unwrap();
        assert_eq!(receipts[0].status, DeliveryStatus::Failed);
        let reason = receipts[0].reason.as_ref().unwrap();
        assert!(reason.contains("403"), "{reason}");
        assert!(!reason.contains("private-token") && !reason.contains("secret"));
    }
}

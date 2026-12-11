//! Shared account transport for the native desktop. The browser worker uses
//! the same snapshot protocol through its authenticated gateway instead.
use crate::app::App;
use crate::i18n::tr;
use opentern_core::transfer::CloudData;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Session {
    pub origin: String,
    pub id: String,
    pub name: String,
    pub email: String,
    pub home: PathBuf,
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct Base {
    version: u64,
    data: CloudData,
}
struct LoginResult {
    session: Session,
    token: String,
    merge: bool,
    initial: Base,
}
enum Reply {
    Login(Result<LoginResult, String>),
    Sync(Result<(Base, CloudData, Vec<String>, Vec<Value>), String>),
}
pub(crate) struct Account {
    pub open: bool,
    pub language_open: bool,
    pub session: Option<Session>,
    origin: String,
    email: String,
    password: String,
    merge: bool,
    status: String,
    base: Base,
    token: Option<String>,
    rx: Option<crossbeam_channel::Receiver<Reply>>,
    due: Instant,
}
impl Account {
    pub fn load(dir: &Path) -> Self {
        let session: Option<Session> = if crate::browser_worker::enabled() {
            None
        } else {
            std::fs::read(dir.join(".account.json"))
                .ok()
                .and_then(|s| serde_json::from_slice(&s).ok())
        };
        let token = session
            .as_ref()
            .and_then(|s| opentern_core::secrets::account_token(&key(s)));
        let base = std::fs::read(dir.join(".sync-base.json"))
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default();
        Self {
            open: false,
            language_open: false,
            origin: session
                .as_ref()
                .map_or_else(|| "http://127.0.0.1:8787".into(), |s| s.origin.clone()),
            email: session.as_ref().map_or_else(String::new, |s| s.email.clone()),
            password: String::new(),
            merge: false,
            status: String::new(),
            session,
            base,
            token,
            rx: None,
            due: Instant::now(),
        }
    }
    pub fn cloud_profile(&self) -> bool {
        self.session.is_some()
    }
}
fn key(s: &Session) -> String {
    opentern_core::transfer::script_hash(format!("{}:{}", s.origin, s.id).as_bytes())
}
fn valid_origin(s: &str) -> bool {
    let Ok(url) = ureq::http::Uri::try_from(s) else {
        return false;
    };
    !url.authority().is_some_and(|a| a.as_str().contains('@'))
        && url.path() == "/"
        && url.query().is_none()
        && url.authority().is_some()
        && (url.scheme_str() == Some("https")
            || url.scheme_str() == Some("http") && matches!(url.host(), Some("127.0.0.1" | "localhost" | "[::1]")))
}

fn request(origin: &str, path: &str, token: Option<&str>, body: &Value) -> Result<Value, String> {
    if !valid_origin(origin) {
        return Err("Use HTTPS, or a local loopback server".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .max_redirects(0)
        .build()
        .into();
    let mut request = agent
        .post(format!("{origin}{path}"))
        .header("Origin", origin)
        .header("Content-Type", "application/json");
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let mut response = request
        .send(serde_json::to_vec(body).map_err(|_| "Invalid sync request")?)
        .map_err(|_| "Account server request failed; check server address and sign in again")?;
    let text = response
        .body_mut()
        .with_config()
        .limit(12 * 1024 * 1024)
        .read_to_string()
        .map_err(|_| "Invalid account server response")?;
    serde_json::from_str(&text).map_err(|_| "Invalid account server response".into())
}
pub(crate) fn startup_dir(home: &Path) -> PathBuf {
    let selected = std::fs::read_to_string(home.join(".account-current"))
        .ok()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    let dir = selected
        .map(|id| home.join("accounts").join(id))
        .filter(|p| p.join(".account.json").is_file())
        .unwrap_or_else(|| home.to_owned());
    configure_identity(&dir);
    dir
}
fn configure_identity(dir: &Path) {
    let session: Option<Session> = std::fs::read(dir.join(".account.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    opentern_core::secrets::desktop_account(session.as_ref().map(key).as_deref());
}
impl App {
    pub(crate) fn cloud_snapshot(&mut self) -> Result<CloudData, String> {
        self.save_for_transfer();
        let layout = serde_json::to_value(&self.layout).map_err(|e| e.to_string())?;
        let keys = [
            "widget_w",
            "panel_h",
            "toolbar",
            "fav_toolbar",
            "fav_toolbar_vertical",
            "fav_toolbar_at",
            "fav_toolbar_collapsed",
            "magnet",
            "back_to_cursor",
            "lock_drawings",
            "hide_drawings",
        ];
        let visual: serde_json::Map<String, Value> = keys
            .into_iter()
            .filter_map(|k| layout.get(k).map(|v| (k.into(), v.clone())))
            .collect();
        let _ = self
            .store
            .set_value("ui_preferences", &Value::Object(visual).to_string());
        opentern_core::transfer::cloud_snapshot(self.store.dir()).map_err(|e| e.to_string())
    }
    pub(crate) fn cloud_apply(&mut self, data: &CloudData, expected: Option<&CloudData>) -> Result<bool, String> {
        let current = self.cloud_snapshot()?;
        if expected.is_some_and(|v| v != &current) {
            return Ok(false);
        }
        let changed: Vec<_> = data
            .iter()
            .filter(|(k, v)| current.get(*k) != Some(*v))
            .map(|(k, _)| k.clone())
            .collect();
        if changed.is_empty() {
            return Ok(true);
        }
        opentern_core::transfer::cloud_apply(self.store.dir(), data, &changed).map_err(|e| e.to_string())?;
        let store = opentern_core::Store::open(self.store.dir()).map_err(|e| e.to_string())?;
        let mut next = App::with_context(&self.egui_ctx, self.layout.clone(), store, self.demo);
        // Keep in-flight delivery receipts, watch cursors, agents and unsaved editor
        // buffers. Only definitions which actually changed get a new watch state.
        std::mem::swap(&mut next.alerts, &mut self.alerts);
        next.alerts.reconcile_cloud(&next.store);
        std::mem::swap(&mut next.claude, &mut self.claude);
        std::mem::swap(&mut next.editor, &mut self.editor);
        std::mem::swap(&mut next.account, &mut self.account);
        next.app_lock = self.app_lock.take();
        *self = next;
        Ok(true)
    }
    fn cloud_receipts(&mut self, events: Vec<Value>) {
        use crate::alerts::{DeliveryStatus, Fired};
        fn status(s: &str) -> DeliveryStatus {
            match s {
                "success" => DeliveryStatus::Success,
                "failed" => DeliveryStatus::Failed,
                "partial" => DeliveryStatus::Partial,
                "pending" => DeliveryStatus::Pending,
                "skipped" => DeliveryStatus::Skipped,
                _ => DeliveryStatus::Unknown,
            }
        }
        let mut entries = Vec::new();
        for row in events {
            let Some(id) = row["nativeId"].as_i64().filter(|id| *id > 0) else {
                continue;
            };
            let Some(alert_id) = row["alertId"]
                .as_str()
                .and_then(|s| s.rsplit(':').next())
                .and_then(|s| s.parse().ok())
            else {
                continue;
            };
            let results = row["receipts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| crate::alerts::delivery::DeliveryResult {
                    channel: r["channel"].as_str().unwrap_or("").into(),
                    status: status(r["status"].as_str().unwrap_or("")),
                    reason: r["error"].as_str().map(String::from),
                })
                .collect();
            let fired = Fired {
                id,
                alert_id,
                name: row["name"].as_str().unwrap_or("").into(),
                symbol: row["symbol"].as_str().unwrap_or("").into(),
                tf: row["tf"].as_str().unwrap_or("").into(),
                time: row["barTime"].as_i64().unwrap_or_default(),
                message: row["message"].as_str().unwrap_or("").into(),
                results,
                completed: row["finishedAt"]
                    .as_str()
                    .and_then(|s| s.parse::<jiff::Timestamp>().ok())
                    .map(|t| t.as_millisecond()),
            };
            entries.push((fired, row["read"].as_bool() == Some(true)));
        }
        self.alerts.cloud_log(&mut self.store, entries);
    }
    pub(crate) fn account_tick(&mut self) {
        if crate::browser_worker::enabled() {
            return;
        }
        if let Some(reply) = self.account.rx.as_ref().and_then(|r| r.try_recv().ok()) {
            self.account.rx = None;
            match reply {
                Reply::Login(Ok(LoginResult {
                    session,
                    token,
                    merge,
                    initial,
                })) => {
                    let target = session.home.join("accounts").join(key(&session));
                    let install = (|| -> Result<(), String> {
                        std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                        let mut store = opentern_core::Store::open(&target).map_err(|e| e.to_string())?;
                        store
                            .set_value("scripts_dir", &target.join("scripts").to_string_lossy())
                            .map_err(|e| e.to_string())?;
                        if merge {
                            let _backup =
                                opentern_core::transfer::backup(self.store.dir()).map_err(|e| e.to_string())?;
                        }
                        opentern_core::transfer::cloud_apply(
                            &target,
                            &initial.data,
                            &initial.data.keys().cloned().collect::<Vec<_>>(),
                        )
                        .map_err(|e| e.to_string())?;
                        std::fs::write(
                            target.join(".sync-base.json"),
                            serde_json::to_vec(&initial).map_err(|e| e.to_string())?,
                        )
                        .map_err(|e| e.to_string())?;
                        opentern_core::secrets::save_account_token(&key(&session), &token)?;
                        std::fs::write(
                            target.join(".account.json"),
                            serde_json::to_vec(&session).map_err(|e| e.to_string())?,
                        )
                        .map_err(|e| e.to_string())?;
                        std::fs::write(session.home.join(".account-current"), key(&session))
                            .map_err(|e| e.to_string())?;
                        Ok(())
                    })();
                    if let Err(e) = install {
                        self.account.status = e;
                    } else {
                        self.switch_account_workspace(&target);
                        self.account.open = true;
                    }
                }
                Reply::Sync(Ok((remote, sent, conflicts, events))) => {
                    self.cloud_receipts(events);
                    if !conflicts.is_empty() {
                        let _ = std::fs::write(
                            self.store.dir().join(".sync-conflict.json"),
                            serde_json::to_vec(&sent).unwrap_or_default(),
                        );
                        self.account.status = crate::i18n::msg!(
                            "Sync conflict kept a local backup: {conflicts}",
                            conflicts = conflicts.join(", ")
                        );
                    }
                    match self.cloud_apply(&remote.data, Some(&sent)) {
                        Ok(true) => {
                            self.account.base = remote;
                            let _ = std::fs::write(
                                self.store.dir().join(".sync-base.json"),
                                serde_json::to_vec(&self.account.base).unwrap_or_default(),
                            );
                            if conflicts.is_empty() {
                                self.account.status = crate::i18n::msg!("Synced");
                            }
                        }
                        Ok(false) => {
                            self.account.due = Instant::now();
                        }
                        Err(e) => self.account.status = e,
                    }
                }
                Reply::Login(Err(e)) | Reply::Sync(Err(e)) => self.account.status = e,
            }
        }
        if self.account.rx.is_none()
            && self.account.due <= Instant::now()
            && self.account.token.is_some()
            && self.account.session.is_some()
        {
            self.account.due = Instant::now() + Duration::from_secs(5);
            if self.egui_ctx.egui_wants_keyboard_input() || self.egui_ctx.egui_is_using_pointer() {
                return;
            }
            let Ok(data) = self.cloud_snapshot() else { return };
            let unread: std::collections::HashSet<_> = self.store.unread_alert_log_ids().into_iter().collect();
            let read_ids: Vec<_> = self
                .store
                .alert_log_entries(2000)
                .into_iter()
                .map(|(id, _)| id)
                .filter(|id| !unread.contains(id))
                .collect();
            let base = self.account.base.clone();
            let session = self.account.session.clone().unwrap();
            let token = self.account.token.clone().unwrap();
            let (tx, rx) = crossbeam_channel::bounded(1);
            self.account.rx = Some(rx);
            let ctx = self.egui_ctx.clone();
            std::thread::spawn(move || {
                let result = request(
                    &session.origin,
                    "/api/sync",
                    Some(&token),
                    &json!({"version":base.version,"base":base.data,"data":data,"readNativeIds":read_ids}),
                )
                .and_then(|v| {
                    let remote: Base = serde_json::from_value(v.clone()).map_err(|_| "Invalid sync response")?;
                    let conflicts: Vec<String> = serde_json::from_value(v["conflicts"].clone()).unwrap_or_default();
                    let events = serde_json::from_value(v["events"].clone()).unwrap_or_default();
                    Ok((remote, data, conflicts, events))
                });
                let _ = tx.send(Reply::Sync(result));
                ctx.request_repaint();
            });
        }
        if self.account.session.is_some() {
            self.egui_ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
    fn switch_account_workspace(&mut self, dir: &Path) {
        self.save_for_transfer();
        self.claude.clients.clear();
        let layout = self.layout.clone();
        let ctx = self.egui_ctx.clone();
        let demo = self.demo;
        if let Ok(store) = opentern_core::Store::open(dir) {
            configure_identity(dir);
            let mut next = App::with_context(&ctx, layout, store, demo);
            drop(self.app_lock.take());
            next.app_lock = crate::daemon::take_app_lock(dir);
            *self = next;
        }
    }
    pub(crate) fn account_windows(&mut self, ctx: &egui::Context) {
        if self.account.language_open {
            let mut open = true;
            let mut pick = None;
            egui::Window::new(tr("Language"))
                .id(egui::Id::new("global-language"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-54., -30.))
                .show(ctx, |ui| {
                    for lang in [crate::i18n::Lang::Chinese, crate::i18n::Lang::English] {
                        let option = ui.selectable_label(crate::i18n::current() == lang, lang.name());
                        crate::browser_worker::rail_target(&format!("lang:{}", lang.code()), lang.name(), option.rect);
                        if option.clicked() {
                            pick = Some(lang);
                        }
                    }
                });
            if let Some(lang) = pick {
                let _ = self.store.set_value(crate::i18n::KEY, lang.code());
                self.set_language(lang, ctx);
                open = false;
            }
            self.account.language_open = open;
        }
        if !self.account.open || crate::browser_worker::enabled() {
            return;
        }
        let mut open = true;
        let mut login = false;
        let mut logout = false;
        egui::Window::new(tr("Account"))
            .id(egui::Id::new("cloud-account"))
            .open(&mut open)
            .collapsible(false)
            .default_width(420.)
            .show(ctx, |ui| {
                if let Some(session) = &self.account.session {
                    ui.label(&session.name);
                    ui.label(&session.email);
                    ui.label(&session.origin);
                    ui.label(tr("Watchlists"));
                    ui.label(tr("Watchlists, indicators, alerts, drawings and settings sync every 5 seconds. The server monitors alerts."));
                    if ui.button(tr("Sign out")).clicked() {
                        logout = true;
                    }
                } else {
                    ui.label(tr("Use the same account as the website"));
                    ui.label(tr("Server address"));
                    ui.text_edit_singleline(&mut self.account.origin);
                    ui.label(tr("Email"));
                    ui.text_edit_singleline(&mut self.account.email);
                    ui.label(tr("Password"));
                    ui.add(egui::TextEdit::singleline(&mut self.account.password).password(true));
                    ui.checkbox(&mut self.account.merge, tr("Merge this computer's data on first sign-in (backed up first)"));
                    login = ui
                        .add_enabled(self.account.rx.is_none(), egui::Button::new(tr("Sign in")))
                        .clicked();
                }
                if !self.account.status.is_empty() {
                    ui.label(crate::i18n::trm(&self.account.status));
                }
            });
        self.account.open = open;
        if login {
            let origin = self.account.origin.trim().trim_end_matches('/').to_string();
            let email = self.account.email.trim().to_string();
            let password = std::mem::take(&mut self.account.password);
            let merge = self.account.merge;
            let local_data = if merge {
                match self.cloud_snapshot() {
                    Ok(data) => Some(data),
                    Err(e) => {
                        self.account.status = e;
                        return;
                    }
                }
            } else {
                None
            };
            let home = self
                .account
                .session
                .as_ref()
                .map_or_else(|| self.store.dir().to_path_buf(), |s| s.home.clone());
            let (tx, rx) = crossbeam_channel::bounded(1);
            self.account.rx = Some(rx);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let result = request(
                    &origin,
                    "/api/devices/sign-in",
                    None,
                    &json!({"email":email,"password":password}),
                )
                .and_then(|v| {
                    let id = v["user"]["id"]
                        .as_str()
                        .filter(|s| s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                        .ok_or("Invalid account identity")?
                        .to_string();
                    let token = v["token"].as_str().ok_or("Invalid account token")?.to_string();
                    let session = Session {
                        origin,
                        id,
                        name: v["user"]["name"].as_str().unwrap_or("").into(),
                        email,
                        home,
                    };
                    let target = session.home.join("accounts").join(key(&session));
                    let initial = (|| -> Result<Base, String> {
                        let (cached, base) = if target.join("opentern.db").is_file() {
                            (
                                opentern_core::transfer::cloud_snapshot(&target).map_err(|e| e.to_string())?,
                                std::fs::read(target.join(".sync-base.json"))
                                    .ok()
                                    .and_then(|b| serde_json::from_slice::<Base>(&b).ok())
                                    .unwrap_or_default(),
                            )
                        } else {
                            (CloudData::new(), Base::default())
                        };
                        let mut current: Base = serde_json::from_value(request(
                            &session.origin,
                            "/api/sync",
                            Some(&token),
                            &json!({"version":base.version,"base":base.data,"data":cached}),
                        )?)
                        .map_err(|_| "Invalid account sync response")?;
                        if let Some(local) = local_data {
                            current = serde_json::from_value(request(
                                &session.origin,
                                "/api/sync",
                                Some(&token),
                                &json!({"version":0,"base":{},"data":local}),
                            )?)
                            .map_err(|_| "Invalid account sync response")?;
                        }
                        Ok(current)
                    })();
                    match initial {
                        Ok(initial) => Ok(LoginResult {
                            session,
                            token,
                            merge,
                            initial,
                        }),
                        Err(e) => {
                            let _ = request(&session.origin, "/api/devices/sign-out", Some(&token), &json!({}));
                            Err(e)
                        }
                    }
                });
                let _ = tx.send(Reply::Login(result));
                ctx.request_repaint();
            });
        }
        if logout && let Some(session) = self.account.session.clone() {
            if let Some(token) = self.account.token.clone() {
                let origin = session.origin.clone();
                std::thread::spawn(move || {
                    let _ = request(&origin, "/api/devices/sign-out", Some(&token), &json!({}));
                });
            }
            let _ = opentern_core::secrets::save_account_token(&key(&session), "");
            let _ = std::fs::remove_file(session.home.join(".account-current"));
            self.switch_account_workspace(&session.home);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_origin_requires_https_or_loopback_without_paths_or_embedded_credentials() {
        for origin in ["http://127.0.0.1:8787", "https://trading.example.test"] {
            assert!(valid_origin(origin));
        }
        for origin in [
            "http://example.test",
            "https://name:password@example.test",
            "https://example.test/api",
            "file:///private",
        ] {
            assert!(!valid_origin(origin));
        }
    }
    #[test]
    #[ignore = "requires an isolated account server fixture"]
    fn native_account_transport_roundtrip() {
        let origin = std::env::var("WANTO_ACCOUNT_TEST_ORIGIN").expect("synthetic fixture origin");
        let login = request(
            &origin,
            "/api/devices/sign-in",
            None,
            &json!({"email":"native-transport@example.test","password":"Synthetic-native-transport-2026!"}),
        )
        .unwrap();
        let token = login["token"].as_str().unwrap();
        let first=request(&origin,"/api/sync",Some(token),&json!({"version":0,"base":{},"data":{"settings":{"language":"zh-Hans"},"scripts":{"PC/中文.pine":"//@version=6\nindicator(\"顶底\")\nplot(close)"}}})).unwrap();
        assert_eq!(first["data"]["settings"]["language"], "zh-Hans");
        assert!(first["version"].as_u64().unwrap() > 0);
        request(&origin, "/api/devices/sign-out", Some(token), &json!({})).unwrap();
        assert!(request(&origin, "/api/sync", Some(token), &json!({"version":0,"data":{}})).is_err());
    }
}

//! Alerts in the app: evaluated as prices arrive (whether or not the
//! symbol is on the chart, for price alerts), fired into the Alerts log, a
//! toast, and the channels the alert asks for. Desktop notifications,
//! webhooks, Telegram and email are sent from a background thread, so a
//! slow network never stalls a frame. The Telegram bot token and the email
//! password live in the OS keychain; the rest in settings.

use crate::app::App;
use crate::chart::draw::Tool;
use crate::i18n::{msg, nt, tr, trf, trm};
use crate::shell::small_button;
use crate::theme::{self, Theme};
use crossbeam_channel::{Receiver, Sender};
use egui::{Align, Align2, CornerRadius, Layout, Sense, Stroke, Ui, pos2, vec2};
use opentern_core::Timeframe;
use opentern_engine::alerts::{Alert, Condition, Freq, Watch};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[path = "alert_delivery.rs"]
pub(crate) mod delivery;
pub(crate) use delivery::normalize_telegram_token;
use delivery::{Delivery, DeliveryResult, deliverer};

pub const TELEGRAM_TOKEN: &str = "telegram-bot-token";
pub const TELEGRAM_CHAT: &str = "telegram_chat_id";
/// Email: the SMTP password in the keychain; server, port, login and
/// recipient in settings.
pub const EMAIL_PASSWORD: &str = "email-smtp-password";
pub const EMAIL_HOST: &str = "email_smtp_host";
pub const EMAIL_PORT: &str = "email_smtp_port";
pub const EMAIL_USER: &str = "email_smtp_user";
pub const EMAIL_TO: &str = "email_to";

/// Where an alert's email goes.
#[derive(Clone, Debug)]
pub struct EmailTo {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub to: String,
}

/// Sends one email over SMTP (STARTTLS on 587 and others, TLS on 465).
pub fn send_email(e: &EmailTo, password: &str, subject: &str, body: &str) -> Result<(), String> {
    use lettre::message::header::ContentType;
    use lettre::transport::smtp::authentication::Credentials;
    use lettre::{Message, SmtpTransport, Transport};
    let from = e.user.parse().map_err(|_| msg!("The sender isn't an email address."))?;
    let to =
        e.to.parse()
            .map_err(|_| msg!("The recipient isn't an email address."))?;
    let msg = Message::builder()
        .from(from)
        .to(to)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN)
        .body(body.to_string())
        .map_err(|_| msg!("The email message format is invalid."))?;
    let builder = if e.port == 465 {
        SmtpTransport::relay(&e.host)
    } else {
        SmtpTransport::starttls_relay(&e.host)
    }
    .map_err(smtp_error)?;
    let mailer = builder
        .port(e.port)
        .credentials(Credentials::new(e.user.clone(), password.to_string()))
        .timeout(Some(std::time::Duration::from_secs(20)))
        .build();
    mailer.send(&msg).map(|_| ()).map_err(smtp_error)
}

fn smtp_error(e: lettre::transport::smtp::Error) -> String {
    if e.is_timeout() {
        return msg!("The SMTP request timed out.");
    }
    if e.is_tls() {
        return msg!("SMTP TLS negotiation failed. Check the certificate and port.");
    }
    if let Some(status) = e.status() {
        let code = status.to_string();
        return if code == "535" || code == "534" {
            msg!("SMTP authentication was rejected ({code}). Check the login and password.")
        } else {
            msg!("The SMTP server rejected the message ({code}). Check the recipient and server policy.")
        };
    }
    msg!("Could not connect to SMTP. Check the server address, port and network.")
}

/// One fired alert, as kept in the log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fired {
    #[serde(skip)]
    pub id: i64,
    pub alert_id: i64,
    pub name: String,
    pub symbol: String,
    pub time: i64,
    pub message: String,
    /// Snapshot: later edits to an alert must not rewrite its history.
    #[serde(default)]
    pub tf: String,
    #[serde(default)]
    pub results: Vec<DeliveryResult>,
    #[serde(default)]
    pub completed: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryStatus {
    #[default]
    Unknown,
    Pending,
    Success,
    Failed,
    Partial,
    Skipped,
}

impl DeliveryStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Unknown => nt!("Not recorded"),
            Self::Pending => nt!("Sending"),
            Self::Success => nt!("Success"),
            Self::Failed => nt!("Failed"),
            Self::Partial => nt!("Partially failed"),
            Self::Skipped => nt!("Not sent"),
        }
    }
}

impl Fired {
    pub fn status(&self) -> DeliveryStatus {
        if self.results.is_empty() {
            return DeliveryStatus::Unknown;
        }
        if self.results.iter().any(|r| r.status == DeliveryStatus::Pending) {
            return DeliveryStatus::Pending;
        }
        if self.results.iter().any(|r| r.status == DeliveryStatus::Unknown) {
            return DeliveryStatus::Unknown;
        }
        let failed = self
            .results
            .iter()
            .filter(|r| r.status == DeliveryStatus::Failed)
            .count();
        let sent = self
            .results
            .iter()
            .filter(|r| r.status == DeliveryStatus::Success)
            .count();
        if failed > 0 {
            if sent > 0 {
                DeliveryStatus::Partial
            } else {
                DeliveryStatus::Failed
            }
        } else if sent > 0 {
            DeliveryStatus::Success
        } else {
            DeliveryStatus::Skipped
        }
    }

    fn detail(&self) -> String {
        self.results
            .iter()
            .map(|r| {
                let channel = tr(&r.channel);
                let status = tr(r.status.label());
                match &r.reason {
                    Some(reason) => format!("{channel}: {status} — {}", trm(reason)),
                    None => format!("{channel}: {status}"),
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ScriptKey {
    Message(i64, String),
    // Intrabar and close-only calls are separate script notification layers.
    Bar(i64, bool),
}

fn script_key(event: &crate::watcher::ScriptEvent, freq: Freq, forming: i64) -> Option<ScriptKey> {
    use crate::watcher::ScriptFrequency as S;
    let close = freq == Freq::OncePerBarClose || event.frequency == S::OncePerBarClose;
    if close && event.time >= forming {
        return None;
    }
    Some(match freq {
        Freq::OncePerBar => ScriptKey::Bar(event.time, false),
        Freq::OncePerBarClose => ScriptKey::Bar(event.time, true),
        _ => match event.frequency {
            S::OncePerBar => ScriptKey::Bar(event.time, false),
            S::OncePerBarClose => ScriptKey::Bar(event.time, true),
            S::All => ScriptKey::Message(event.time, event.message.clone()),
        },
    })
}

pub struct Alerts {
    pub list: Vec<(Alert, Watch)>,
    pub log: Vec<Fired>,
    pub toasts: Vec<(Fired, Instant)>,
    /// Last values fed per alert (only new values are fed).
    fed: HashMap<i64, (f64, f64, i64)>,
    /// Script events already handled, keyed by the requested frequency.
    seen: HashMap<i64, HashSet<ScriptKey>>,
    /// Newest forming bar observed by each alert. Recalculated history is not live.
    script_bars: HashMap<i64, i64>,
    tx: Option<Sender<Delivery>>,
    receipts: Receiver<(i64, Vec<DeliveryResult>)>,
    delivery: Option<std::thread::JoinHandle<()>>,
    pub history_open: bool,
    pub history_filter: String,
    unread: HashSet<i64>,
    errors_seen: HashMap<i64, String>,
    pending: HashMap<i64, Fired>,
    handoff_pending: HashSet<i64>,
    /// Alerts whose symbol or study isn't on the chart.
    pub watcher: crate::watcher::Watcher,
}

pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

impl Alerts {
    pub(crate) fn cloud_log(&mut self, store: &mut opentern_core::Store, entries: Vec<(Fired, bool)>) {
        for (f, read) in entries {
            if let Ok(json) = serde_json::to_string(&f) {
                if store.cloud_alert_log(f.id, f.alert_id, f.time, &json, read).is_err() {
                    continue;
                }
                if let Some(old) = self.log.iter_mut().find(|old| old.id == f.id) {
                    *old = f;
                } else {
                    self.log.push(f);
                }
            }
        }
        self.log.sort_by_key(|a| std::cmp::Reverse(a.time));
        self.log.truncate(2000);
        self.unread = store.unread_alert_log_ids().into_iter().collect();
    }
    pub(crate) fn reconcile_cloud(&mut self, store: &opentern_core::Store) {
        let mut previous = std::mem::take(&mut self.list);
        self.list = store
            .alerts()
            .into_iter()
            .filter_map(|(id, json)| {
                let mut alert: Alert = serde_json::from_str(&json).ok()?;
                alert.id = id;
                let watch = previous
                    .iter()
                    .position(|(a, _)| {
                        a.id == id
                            && a.symbol == alert.symbol
                            && a.tf == alert.tf
                            && a.condition == alert.condition
                            && a.freq == alert.freq
                            && a.active == alert.active
                    })
                    .map(|at| previous.swap_remove(at).1)
                    .unwrap_or_default();
                Some((alert, watch))
            })
            .collect();
    }
    pub fn load(store: &opentern_core::Store, scripts: std::path::PathBuf) -> Alerts {
        let list = store
            .alerts()
            .into_iter()
            .filter_map(|(id, json)| {
                let mut a: Alert = serde_json::from_str(&json).ok()?;
                a.id = id;
                Some((a, Watch::default()))
            })
            .collect();
        let mut handoff_pending = HashSet::new();
        let background_running = crate::daemon::is_running(store.dir());
        let log: Vec<Fired> = store
            .alert_log_entries(2000)
            .into_iter()
            .filter_map(|(id, json)| {
                let mut f: Fired = serde_json::from_str(&json).ok()?;
                f.id = id;
                // A process that ended before its receipt arrived cannot
                // claim delivery succeeded or remain "sending" forever.
                for r in &mut f.results {
                    if r.status == DeliveryStatus::Pending {
                        handoff_pending.insert(id);
                        if !background_running {
                            r.status = DeliveryStatus::Unknown;
                            r.reason = Some(msg!("The app closed before a delivery result was recorded."));
                        }
                    }
                }
                Some(f)
            })
            .collect();
        let present: HashSet<_> = log.iter().map(|f| f.id).collect();
        let unread = store
            .unread_alert_log_ids()
            .into_iter()
            .filter(|id| present.contains(id))
            .collect();
        let (tx, receipts, delivery) = deliverer();
        Alerts {
            list,
            log,
            toasts: Vec::new(),
            fed: HashMap::new(),
            seen: HashMap::new(),
            script_bars: HashMap::new(),
            tx,
            receipts,
            delivery,
            history_open: false,
            history_filter: String::new(),
            unread,
            errors_seen: HashMap::new(),
            pending: HashMap::new(),
            handoff_pending,
            watcher: crate::watcher::Watcher::new(scripts),
        }
    }

    /// Waits for messages still being sent (the background process,
    /// before it exits).
    pub fn flush(&mut self, store: &mut opentern_core::Store) {
        self.tx = None;
        if let Some(h) = self.delivery.take() {
            let _ = h.join();
        }
        self.poll_delivery(store);
    }

    pub fn poll_delivery(&mut self, store: &mut opentern_core::Store) {
        while let Ok((id, results)) = self.receipts.try_recv() {
            let Some(mut f) = self.pending.remove(&id) else {
                continue;
            };
            f.results = results;
            f.completed = Some(now_ms());
            if let Ok(json) = serde_json::to_string(&f)
                && let Err(e) = store.update_alert_log(id, &json)
            {
                crate::diag::crumb(format!("couldn't update alert delivery: {e}"));
            }
            if let Some(row) = self.log.iter_mut().find(|row| row.id == id) {
                *row = f;
            }
        }
        // A daemon may still be finishing a bounded network request when
        // the UI takes over. Refresh those rows until its lock is released;
        // never freeze their initial snapshot as Unknown or Sending.
        if !self.handoff_pending.is_empty() {
            let running = crate::daemon::is_running(store.dir());
            let rows: HashMap<_, _> = store.alert_log_entries(2000).into_iter().collect();
            let ids: Vec<_> = self.handoff_pending.iter().copied().collect();
            for id in ids {
                let Some(mut f) = rows.get(&id).and_then(|j| serde_json::from_str::<Fired>(j).ok()) else {
                    self.handoff_pending.remove(&id);
                    continue;
                };
                let sending = f.results.iter().any(|r| r.status == DeliveryStatus::Pending);
                if sending && running {
                    continue;
                }
                if sending {
                    for r in &mut f.results {
                        if r.status == DeliveryStatus::Pending {
                            r.status = DeliveryStatus::Unknown;
                            r.reason = Some(msg!("The app closed before a delivery result was recorded."));
                        }
                    }
                    if let Ok(json) = serde_json::to_string(&f) {
                        let _ = store.update_alert_log(id, &json);
                    }
                }
                f.id = id;
                if let Some(row) = self.log.iter_mut().find(|row| row.id == id) {
                    *row = f;
                }
                self.handoff_pending.remove(&id);
            }
        }
    }

    fn record(&mut self, store: &mut opentern_core::Store, mut f: Fired) -> Fired {
        match serde_json::to_string(&f)
            .map_err(|e| e.to_string())
            .and_then(|j| store.log_alert(f.alert_id, f.time, &j).map_err(|e| e.to_string()))
        {
            Ok(id) => f.id = id,
            Err(e) => crate::diag::crumb(format!("couldn't log an alert: {e}")),
        }
        self.log.insert(0, f.clone());
        self.log.truncate(2000);
        if f.id > 0 {
            self.unread.insert(f.id);
        }
        let present: HashSet<_> = self.log.iter().map(|f| f.id).collect();
        self.unread.retain(|id| present.contains(id));
        f
    }

    pub(crate) fn is_read(&self, id: i64) -> bool {
        !self.unread.contains(&id)
    }
    pub fn unread_count(&self) -> usize {
        self.unread.len()
    }

    pub(crate) fn mark_read(&mut self, store: &mut opentern_core::Store, ids: &[i64]) {
        if ids.is_empty() {
            return;
        }
        match store.mark_alert_log_read(ids) {
            Ok(()) => self.unread.retain(|id| !ids.contains(id)),
            Err(e) => crate::diag::crumb(format!("couldn't mark alert messages read: {e}")),
        }
    }

    /// Saves an alert (new ones get their id) and keeps it in the list.
    pub fn save(&mut self, store: &mut opentern_core::Store, mut a: Alert) {
        if a.created == 0 {
            a.created = now_ms();
        }
        let json = match serde_json::to_string(&a) {
            Ok(j) => j,
            Err(e) => {
                crate::diag::crumb(format!("couldn't save an alert: {e}"));
                return;
            }
        };
        match store.save_alert(a.id, &json) {
            Ok(id) => {
                a.id = id;
                match self.list.iter_mut().find(|(x, _)| x.id == id) {
                    Some(slot) => *slot = (a, Watch::default()),
                    None => self.list.push((a, Watch::default())),
                }
                self.fed.remove(&id);
                self.seen.remove(&id);
                self.script_bars.remove(&id);
            }
            Err(e) => crate::diag::crumb(format!("couldn't save an alert: {e}")),
        }
    }

    /// Feeds every active alert what it sees now (`probe`) and returns the
    /// ones that fire, with a script's message if it has one. Expired
    /// alerts are switched off and saved.
    pub fn evaluate(
        &mut self,
        store: &mut opentern_core::Store,
        mut probe: impl FnMut(&Alert, &mut crate::watcher::Watcher, i64) -> crate::watcher::Probe,
    ) -> Vec<(usize, String)> {
        use crate::watcher::Probe;
        self.poll_delivery(store);
        let now = now_ms();
        let mut fire: Vec<(usize, String)> = Vec::new();
        let mut expired = Vec::new();
        let mut errors = Vec::new();
        for i in 0..self.list.len() {
            let a = &self.list[i].0;
            if !a.active {
                continue;
            }
            if a.expired(now) {
                expired.push(i);
                continue;
            }
            match probe(a, &mut self.watcher, now) {
                Probe::Failed(reason) => {
                    if self.errors_seen.get(&a.id) != Some(&reason) {
                        self.errors_seen.insert(a.id, reason.clone());
                        errors.push((a.clone(), reason));
                    }
                }
                Probe::Nothing => {}
                Probe::ScriptReset(raised, forming) => {
                    // Recompiled scripts include their complete backfill.
                    // Seed it as already seen even if the message changed.
                    self.errors_seen.remove(&a.id);
                    self.script_bars
                        .entry(a.id)
                        .and_modify(|bar| *bar = (*bar).max(forming))
                        .or_insert(forming);
                    let Condition::Script { title, .. } = &a.condition else {
                        continue;
                    };
                    let baseline = raised
                        .into_iter()
                        .filter_map(|event| {
                            let wanted = title
                                .as_ref()
                                .map_or(event.title.is_empty(), |title| *title == event.title);
                            wanted.then(|| script_key(&event, a.freq, forming)).flatten()
                        })
                        .collect::<Vec<_>>();
                    // Source reloads must not rearm an already delivered bar.
                    self.seen.entry(a.id).or_default().extend(baseline);
                }
                Probe::Script(raised, forming) => {
                    self.errors_seen.remove(&a.id);
                    let Condition::Script { title, .. } = &a.condition else {
                        continue;
                    };
                    let id = a.id;
                    let previous = self.script_bars.entry(id).or_insert(forming);
                    // A live transition can close the bar we just observed.
                    // Reconnects / queued updates can jump across many bars;
                    // those intermediate events must never become a backlog
                    // of notifications. Keep the cursor monotonic if an older
                    // cached snapshot arrives after a newer live tick.
                    let gap = Timeframe::parse(&a.tf)
                        .and_then(|tf| tf.millis())
                        .is_some_and(|span| forming.saturating_sub(*previous) > span);
                    let live_from = if gap { forming } else { *previous };
                    *previous = (*previous).max(forming);
                    let first = !self.seen.contains_key(&id);
                    let seen = self.seen.entry(id).or_default();
                    let mut once_queued = false;
                    for event in raised {
                        let wanted = match title {
                            Some(t) => &event.title == t,
                            None => event.title.is_empty(),
                        };
                        if !wanted {
                            continue;
                        }
                        let Some(key) = script_key(&event, a.freq, forming) else {
                            continue;
                        };
                        // Alerts from history don't fire when the alert is
                        // made or the app starts; only new ones do.
                        if seen.insert(key)
                            && !first
                            && event.time >= live_from
                            && !(a.freq == Freq::Once && once_queued)
                        {
                            fire.push((i, event.message));
                            once_queued = true;
                        }
                    }
                }
                Probe::Values(v, l, b) => {
                    self.errors_seen.remove(&a.id);
                    let id = a.id;
                    if self.fed.get(&id) == Some(&(v, l, b)) {
                        continue;
                    }
                    self.fed.insert(id, (v, l, b));
                    let (a, w) = &mut self.list[i];
                    if w.feed(a, v, l, now, b) {
                        fire.push((i, String::new()));
                    }
                }
            }
        }
        for i in expired {
            let mut a = self.list[i].0.clone();
            a.active = false;
            self.save(store, a);
        }
        for (a, reason) in errors {
            self.record(
                store,
                Fired {
                    id: 0,
                    alert_id: a.id,
                    name: a.name,
                    symbol: a.symbol,
                    time: now,
                    tf: a.tf,
                    message: msg!("Alert evaluation failed"),
                    results: vec![DeliveryResult::failed(nt!("Evaluation"), reason)],
                    completed: Some(now),
                },
            );
        }
        fire
    }

    /// Fires alert `i`: counts it, logs it, and sends it where it asks.
    /// `price` fills `{{close}}`; a script's own message wins.
    pub fn fire(&mut self, store: &mut opentern_core::Store, i: usize, price: f64, script_message: String) -> Fired {
        let now = now_ms();
        let a = &mut self.list[i].0;
        a.fired += 1;
        a.last_fired = Some(now);
        if a.freq == Freq::Once {
            a.active = false;
        }
        let a = a.clone();
        let ticker = a.symbol.rsplit(':').next().unwrap_or(&a.symbol).to_string();
        let exchange = a.symbol.split_once(':').map(|x| x.0).unwrap_or("").to_string();
        let time = jiff::Timestamp::from_millisecond(now)
            .map(|t| t.to_string())
            .unwrap_or_default();
        let message = if !script_message.is_empty() {
            script_message
        } else if a.message.trim().is_empty() {
            format!("{} — {}", ticker, a.condition.summary())
        } else {
            opentern_engine::alerts::fill_message(&a.message, &ticker, &exchange, &a.tf, price, &time)
        };
        // Kept in English, sent in the interface's language.
        let body = if message == format!("{ticker} — {}", a.condition.summary()) {
            format!("{ticker} — {}", condition(&a.condition))
        } else {
            message.clone()
        };
        let name = if a.name.is_empty() {
            ticker.clone()
        } else {
            a.name.clone()
        };
        let d = Delivery {
            id: 0,
            title: format!("wantotrading: {name}"),
            body,
            notify: a.notify,
            sound: a.sound,
            webhook: a.webhook.clone(),
            telegram: a.telegram,
            telegram_chat: store.value(TELEGRAM_CHAT).filter(|c| !c.trim().is_empty()),
            email_requested: a.email,
            email: email_to(store),
        };
        let mut results = d.pending_results();
        if self.tx.is_none() {
            for r in &mut results {
                if r.status == DeliveryStatus::Pending {
                    if std::env::var_os("OPENTERN_HEADLESS").is_some() {
                        r.status = DeliveryStatus::Skipped;
                        r.reason = Some(msg!("Delivery is disabled in this session."));
                    } else {
                        r.status = DeliveryStatus::Failed;
                        r.reason = Some(msg!("The delivery worker stopped."));
                    }
                }
            }
        }
        let f = Fired {
            id: 0,
            alert_id: a.id,
            name: name.clone(),
            symbol: a.symbol.clone(),
            time: now,
            message: message.clone(),
            tf: a.tf.clone(),
            completed: (!results.iter().any(|r| r.status == DeliveryStatus::Pending)).then_some(now),
            results,
        };
        let mut f = self.record(store, f);
        crate::diag::crumb(format!("alert {} fired", a.id));
        if let Some(tx) = &self.tx
            && f.completed.is_none()
        {
            self.pending.insert(f.id, f.clone());
            if tx.send(Delivery { id: f.id, ..d }).is_err() {
                for r in &mut f.results {
                    if r.status == DeliveryStatus::Pending {
                        r.status = DeliveryStatus::Failed;
                        r.reason = Some(msg!("The delivery worker stopped."));
                    }
                }
                f.completed = Some(now_ms());
                self.pending.remove(&f.id);
                if let Some(row) = self.log.iter_mut().find(|row| row.id == f.id) {
                    *row = f.clone();
                }
                if let Ok(json) = serde_json::to_string(&f) {
                    let _ = store.update_alert_log(f.id, &json);
                }
            }
        }
        // Counter persistence is not a user edit/re-arm. Preserve the
        // evaluator and script baseline so the next tick cannot replay
        // this occurrence or skip the next bar by reseeding history.
        if let Ok(json) = serde_json::to_string(&a)
            && let Err(e) = store.save_alert(a.id, &json)
        {
            crate::diag::crumb(format!("couldn't save alert counters: {e}"));
        }
        self.list[i].0 = a;
        f
    }
}

/// [`Condition::summary`] in the interface's language.
pub(crate) fn condition(c: &Condition) -> String {
    let op = |o: &opentern_engine::alerts::Op| tr(o.name()).to_lowercase();
    match c {
        Condition::Price { op: o, value } => trf!("Price {} {}", op(o), num(*value)),
        Condition::Line { op: o, .. } => trf!("Price {} the line", op(o)),
        Condition::Plot {
            title,
            op: o,
            value: Some(v),
            ..
        } => format!("{title} {} {}", op(o), num(*v)),
        Condition::Plot { title, op: o, .. } => trf!("{title} {} the price", op(o)),
        Condition::Script { study, title: None, .. } => trf!("{study}: any alert() call"),
        Condition::Script { .. } => c.summary(),
    }
}

fn num(v: f64) -> String {
    let s = format!("{v:.8}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub(crate) fn interval_label(tf: &str) -> String {
    use opentern_core::Unit;
    let Some(tf) = Timeframe::parse(tf) else {
        return tr("Not recorded").to_string();
    };
    let n = tf.count;
    if n == 1 {
        return match tf.unit {
            Unit::Second => tr("1 second"),
            Unit::Minute => tr("1 minute"),
            Unit::Hour => tr("1 hour"),
            Unit::Day => tr("1 day"),
            Unit::Week => tr("1 week"),
            Unit::Month => tr("1 month"),
        }
        .to_string();
    }
    match tf.unit {
        Unit::Second => trf!("{n} seconds"),
        Unit::Minute => trf!("{n} minutes"),
        Unit::Hour => trf!("{n} hours"),
        Unit::Day => trf!("{n} days"),
        Unit::Week => trf!("{n} weeks"),
        Unit::Month => trf!("{n} months"),
    }
}

/// A fired alert's message as people read it: the default one ("BTCUSDT —
/// Price crossing 81650") is kept in English and translated here; the
/// user's own and a script's stay as written.
pub(crate) fn shown(symbol: &str, message: &str) -> String {
    let ticker = symbol.rsplit(':').next().unwrap_or(symbol);
    match message.split_once(" — ") {
        Some((t, rest)) if t == ticker => format!("{t} — {}", trm(rest)),
        _ => message.to_string(),
    }
}

/// The email settings, if they're filled in.
pub(crate) fn email_to(store: &opentern_core::Store) -> Option<EmailTo> {
    let get = |k: &str| store.value(k).filter(|v| !v.trim().is_empty());
    Some(EmailTo {
        host: get(EMAIL_HOST)?,
        port: get(EMAIL_PORT).and_then(|p| p.trim().parse().ok()).unwrap_or(587),
        user: get(EMAIL_USER)?,
        to: get(EMAIL_TO)?,
    })
}

/// The open time of the `tf` bar containing `t` (fixed-length intervals;
/// months fall back to days).
fn bucket(tf: &str, t: i64) -> i64 {
    let ms = Timeframe::parse(tf).and_then(|t| t.millis()).unwrap_or(86_400_000);
    t.div_euclid(ms) * ms
}

impl App {
    /// Saves an alert (new ones get their id) and keeps it in the list.
    /// It also keeps what's needed to watch it with no chart: the
    /// symbol's details and, for plot and script alerts, the study.
    pub(crate) fn save_alert(&mut self, mut a: Alert) {
        self.fill_alert_context(&mut a);
        self.alerts.save(&mut self.store, a);
    }

    /// Fills an alert's symbol details and study from the charts showing
    /// them (unchanged when no chart has them).
    pub(crate) fn fill_alert_context(&self, a: &mut Alert) {
        let slots = self.slots.iter().flatten().map(|s| &s.chart);
        for c in std::iter::once(&self.chart).chain(slots) {
            if c.symbol.id != a.symbol {
                continue;
            }
            a.sym = Some(c.symbol.clone());
            if c.tf.label() != a.tf || a.study_spec.is_some() {
                continue;
            }
            let uid = match &a.condition {
                Condition::Plot { uid, .. } | Condition::Script { uid, .. } => *uid,
                _ => continue,
            };
            // Existing specs are the alert's creation-time snapshot. Local
            // uids cannot identify which of two same-symbol charts owns it.
            if let Some(s) = c.studies.iter().find(|s| s.uid == uid) {
                a.study_spec = Some(opentern_engine::alerts::StudySpec {
                    id: s.meta().id.to_string(),
                    inputs: serde_json::to_value(&s.inst.inputs).unwrap_or_default(),
                });
                break;
            }
        }
        if a.sym.is_none() {
            a.sym = self
                .watchlists
                .iter()
                .flat_map(|w| w.symbols())
                .find(|s| s.id == a.symbol);
        }
    }

    /// Before the app closes: every alert keeps its symbol and study as
    /// they are now, for the background process.
    pub(crate) fn refresh_alert_context(&mut self) {
        for i in 0..self.alerts.list.len() {
            let mut a = self.alerts.list[i].0.clone();
            self.fill_alert_context(&mut a);
            if a != self.alerts.list[i].0 {
                self.alerts.save(&mut self.store, a);
            }
        }
    }

    pub(crate) fn delete_alert(&mut self, id: i64) {
        if let Err(e) = self.store.delete_alert(id) {
            crate::diag::crumb(format!("couldn't delete an alert: {e}"));
        }
        self.alerts.list.retain(|(a, _)| a.id != id);
    }

    /// Whether the active chart can answer for this alert itself: its
    /// symbol, and (plot and script alerts) its study.
    fn on_chart(&self, a: &Alert) -> bool {
        if a.symbol != self.chart.symbol.id || a.tf != self.chart.tf.label() {
            return false;
        }
        match &a.condition {
            Condition::Plot { uid, .. } | Condition::Script { uid, .. } => self.chart.studies.iter().any(|s| {
                s.uid == *uid
                    && a.study_spec.as_ref().is_none_or(|spec| {
                        spec.id == s.meta().id
                            && serde_json::to_value(&s.inst.inputs).ok().as_ref() == Some(&spec.inputs)
                    })
            }),
            _ => true,
        }
    }

    /// The chart's view of an alert: the value it watches, the level, and
    /// the bar.
    fn chart_probe(&self, a: &Alert, now: i64) -> crate::watcher::Probe {
        use crate::watcher::Probe;
        if let Condition::Plot { uid, .. } | Condition::Script { uid, .. } = &a.condition
            && let Some(error) = self.chart.study_errors.get(uid).cloned().or_else(|| {
                self.chart
                    .studies
                    .iter()
                    .find(|s| s.uid == *uid)
                    .and_then(|s| crate::watcher::study_error(&s.inst))
            })
        {
            return Probe::Failed(error);
        }
        let Some(price) = self.chart.bars.last().map(|b| b.close) else {
            return Probe::Nothing;
        };
        let b = if a.tf == self.chart.tf.label() {
            self.chart
                .bars
                .last()
                .map(|b| b.time)
                .unwrap_or_else(|| bucket(&a.tf, now))
        } else {
            bucket(&a.tf, now)
        };
        match &a.condition {
            Condition::Price { value, .. } => Probe::Values(price, *value, b),
            Condition::Line { drawing, .. } => {
                // Follow the drawing if it moved.
                let cond = match drawing.and_then(|id| self.chart.drawings.iter().find(|d| d.id == id)) {
                    Some(d) => line_condition(d, opentern_engine::alerts::Op::Crossing).unwrap_or(a.condition.clone()),
                    None => a.condition.clone(),
                };
                match cond.line_price(now) {
                    Some(l) => Probe::Values(price, l, b),
                    None => Probe::Nothing,
                }
            }
            Condition::Plot { uid, plot, value, .. } => {
                let v = self
                    .chart
                    .studies
                    .iter()
                    .find(|s| s.uid == *uid)
                    .and_then(|s| s.inst.out.plots.get(*plot)?.last().copied());
                match v {
                    Some(v) => Probe::Values(v, value.unwrap_or(price), b),
                    None => Probe::Nothing,
                }
            }
            Condition::Script { uid, .. } => {
                let forming = self.chart.bars.last().map(|b| b.time).unwrap_or(i64::MAX);
                self.chart
                    .studies
                    .iter()
                    .find(|s| s.uid == *uid)
                    .and_then(|s| crate::watcher::script_alerts(&s.inst))
                    .map_or(Probe::Nothing, |l| Probe::Script(l, forming))
            }
        }
    }

    /// Every frame: checks alerts against new values and fires them. The
    /// chart answers for alerts on its symbol and studies; the watcher
    /// follows the rest (other symbols, studies no longer on the chart).
    pub(crate) fn poll_alerts(&mut self) {
        if crate::browser_worker::guest() {
            return;
        }
        if self.account.cloud_profile() && !crate::browser_worker::enabled() {
            return;
        }
        let off: Vec<Alert> = self
            .alerts
            .list
            .iter()
            .map(|(a, _)| a)
            .filter(|a| a.active && !self.on_chart(a))
            .cloned()
            .collect();
        let hub = self.hub.sender();
        self.alerts.watcher.set_scripts_dir(self.scripts_dir());
        self.alerts.watcher.sync(off.iter(), &|r| {
            let _ = hub.send(r);
        });
        if off.iter().any(|a| {
            a.study_spec
                .as_ref()
                .is_some_and(|s| opentern_series::builtins::by_id(&s.id).is_none())
        }) {
            // Off-chart scripts must recover after an edit even when the
            // market is closed and no new price requests a frame.
            self.egui_ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        let now = now_ms();
        let mut probes: HashMap<i64, crate::watcher::Probe> = self
            .alerts
            .list
            .iter()
            .filter(|(a, _)| a.active && self.on_chart(a))
            .map(|(a, _)| (a.id, self.chart_probe(a, now)))
            .collect();
        let fire = self
            .alerts
            .evaluate(&mut self.store, |a, w, now| match probes.remove(&a.id) {
                Some(p) => p,
                None => w.probe(a, now),
            });
        for (i, msg) in fire {
            self.fire_alert(i, msg);
        }
        self.alerts.toasts.retain(|(_, t)| t.elapsed().as_secs_f32() < 8.0);
        if !self.alerts.toasts.is_empty() || !self.alerts.pending.is_empty() || !self.alerts.handoff_pending.is_empty()
        {
            self.egui_ctx
                .request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    fn fire_alert(&mut self, i: usize, script_message: String) {
        let symbol = self.alerts.list[i].0.symbol.clone();
        let price = self
            .last_price(&symbol)
            .or_else(|| self.alerts.watcher.price(&symbol))
            .unwrap_or(f64::NAN);
        let f = self.alerts.fire(&mut self.store, i, price, script_message);
        self.alerts.toasts.push((f.clone(), Instant::now()));
        let body = shown(&f.symbol, &f.message);
        self.notify(crate::icons::ph::ALARM, &f.name, &body, None, false);
        self.egui_ctx.request_repaint();
    }

    /// Alerts that fired while the app was closed: one notification.
    pub(crate) fn alerts_fired_away(&mut self) {
        let key = crate::daemon::FIRED_AWAY;
        let n: u64 = self.store.value(key).and_then(|v| v.parse().ok()).unwrap_or(0);
        if n == 0 {
            return;
        }
        let _ = self.store.set_value(key, "0");
        let title = if n == 1 {
            nt!("An alert fired while wantotrading was closed").to_string()
        } else {
            msg!("{n} alerts fired while wantotrading was closed")
        };
        self.notify(crate::icons::ph::ALARM, &title, "", None, true);
    }

    /// The window is closing: alerts carry on in the background process
    /// if that's on and any is active.
    pub(crate) fn alerts_on_exit(&mut self) {
        if self.account.cloud_profile() && !crate::browser_worker::enabled() {
            self.alerts.flush(&mut self.store);
            self.app_lock.take();
            return;
        }
        self.refresh_alert_context();
        self.alerts.flush(&mut self.store);
        let Some(lock) = self.app_lock.take() else { return };
        drop(lock);
        let active = self.alerts.list.iter().any(|(a, _)| a.active);
        let importing = opentern_core::transfer::pending(self.store.dir());
        if active && !importing && crate::daemon::background_on(&self.store) && !crate::app::headless() {
            crate::daemon::spawn(self.store.dir(), self.demo);
        }
    }

    /// The email settings, if they're filled in.
    pub(crate) fn email_to(&self) -> Option<EmailTo> {
        email_to(&self.store)
    }

    /// Toasts for fired alerts, top right over the chart.
    pub(crate) fn alert_toasts(&mut self, ctx: &egui::Context) {
        if self.alerts.toasts.is_empty() {
            return;
        }
        let t = self.t();
        let screen = ctx.content_rect();
        let mut y = screen.top() + 56.0;
        let mut dismiss = None;
        for (k, (f, born)) in self.alerts.toasts.iter().enumerate().rev().take(4) {
            let age = born.elapsed().as_secs_f32();
            let alpha = ((8.0 - age) / 0.6).clamp(0.0, 1.0);
            let w = 300.0;
            egui::Area::new(egui::Id::new(("toast", k, f.time)))
                .fixed_pos(pos2(screen.right() - w - 60.0, y))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    ui.set_opacity(alpha);
                    let r = egui::Frame::new()
                        .fill(t.elevated)
                        .stroke(Stroke::new(1.0, t.border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(w - 28.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(crate::icons::ph::ALARM)
                                        .font(theme::regular(15.0))
                                        .color(t.accent),
                                );
                                ui.label(egui::RichText::new(&f.name).font(theme::semibold(13.0)));
                            });
                            ui.label(
                                egui::RichText::new(shown(&f.symbol, &f.message))
                                    .color(t.text2)
                                    .size(12.5),
                            );
                        });
                    if r.response.interact(Sense::click()).clicked() {
                        dismiss = Some(k);
                    }
                    y += r.response.rect.height() + 8.0;
                });
        }
        if let Some(k) = dismiss {
            self.alerts.toasts.remove(k);
        }
    }

    /// The Alerts widget: every alert, its state, and what it does.
    pub(crate) fn alerts_widget(&mut self, ui: &mut Ui, t: &Theme) {
        ui.horizontal(|ui| {
            if small_button(ui, t, tr("Alerts"), !self.alerts.history_open).clicked() {
                self.alerts.history_open = false;
            }
            let messages = small_button(ui, t, tr("Messages"), self.alerts.history_open);
            if messages.clicked() {
                self.alerts.history_open = true;
            }
            let unread = self.alerts.unread_count();
            if unread > 0 {
                let rect = crate::widgets::unread_badge(
                    ui,
                    t,
                    messages.rect.right_top() + vec2(-6.0, -4.0),
                    Align2::LEFT_TOP,
                    unread,
                );
                ui.add_space((rect.width() - 6.0).max(0.0));
                if ui
                    .interact(rect, messages.id.with("unread"), Sense::click())
                    .on_hover_text(trf!("{} unread messages", unread))
                    .clicked()
                {
                    self.alerts.history_open = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if crate::widgets::tool_button(ui, t, crate::icons::ph::PLUS, tr("Create alert (Alt+A)"), false, 26.0)
                    .clicked()
                {
                    self.open_alert_dialog(None);
                }
            });
        });
        ui.add_space(6.0);
        if self.alerts.history_open {
            self.alert_log_tab(ui, t);
            return;
        }
        if self.alerts.list.is_empty() {
            crate::widgets::empty_state(ui, t, crate::icons::ph::ALARM, tr("No alerts yet"));
            return;
        }
        let mut edit = None;
        let mut delete = None;
        let mut toggle = None;
        let now = now_ms();
        egui::ScrollArea::vertical().id_salt("alerts-list").show(ui, |ui| {
            for (a, _) in self.alerts.list.iter().rev() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
                let p = ui.painter();
                // Pointer inside, not `hovered()`: the buttons would steal it.
                let inside = ui.rect_contains_pointer(r);
                let hover = crate::motion::hover_if(&resp, inside);
                p.rect_filled(
                    r,
                    CornerRadius::same(6),
                    crate::motion::with_alpha(t.hover_wash(), hover),
                );
                let (state, c) = if a.expired(now) {
                    (tr("Expired"), t.text3)
                } else if a.active {
                    (tr("Active"), t.pos)
                } else if a.fired > 0 && a.freq == Freq::Once {
                    (tr("Triggered"), t.warn)
                } else {
                    (tr("Stopped"), t.text3)
                };
                p.circle_filled(pos2(r.left() + 10.0, r.top() + 15.0), 4.0, c);
                let name = if a.name.is_empty() {
                    a.symbol.rsplit(':').next().unwrap_or(&a.symbol).to_string()
                } else {
                    a.name.clone()
                };
                p.text(
                    pos2(r.left() + 22.0, r.top() + 15.0),
                    Align2::LEFT_CENTER,
                    name,
                    theme::medium(13.0),
                    t.text,
                );
                p.text(
                    pos2(r.left() + 22.0, r.top() + 33.0),
                    Align2::LEFT_CENTER,
                    format!("{} · {}", interval_label(&a.tf), condition(&a.condition)),
                    theme::regular(12.0),
                    t.text2,
                );
                let (line, c) = match self.alerts.watcher.error(a.id) {
                    Some(e) if a.active => (trm(e).into_owned(), t.warn),
                    _ => (trf!("{state} · {} · fired {}×", tr(a.freq.name()), a.fired), t.text3),
                };
                p.text(
                    pos2(r.left() + 22.0, r.top() + 48.0),
                    Align2::LEFT_CENTER,
                    line,
                    theme::regular(11.0),
                    c,
                );
                if inside {
                    // Pause/resume, edit and delete, on hover.
                    let mut x = r.right() - 4.0;
                    for (glyph, what) in [
                        (crate::icons::ph::TRASH, 2),
                        (crate::icons::ph::PENCIL_SIMPLE, 1),
                        (
                            if a.active {
                                crate::icons::ph::PAUSE
                            } else {
                                crate::icons::ph::PLAY
                            },
                            0,
                        ),
                    ] {
                        let br = egui::Rect::from_min_size(pos2(x - 24.0, r.top() + 4.0), vec2(24.0, 24.0));
                        x -= 26.0;
                        let b = ui.interact(br, ui.id().with((a.id, what)), Sense::click());
                        let col = crate::motion::with_alpha(
                            crate::motion::lerp_color(t.text2, t.text, crate::motion::hover(&b)),
                            hover,
                        );
                        ui.painter()
                            .text(br.center(), Align2::CENTER_CENTER, glyph, theme::regular(14.0), col);
                        if b.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            match what {
                                0 => toggle = Some(a.id),
                                1 => edit = Some(a.id),
                                _ => delete = Some(a.id),
                            }
                        }
                    }
                }
                if resp.double_clicked() {
                    edit = Some(a.id);
                }
                ui.painter()
                    .hline(r.x_range(), r.bottom(), Stroke::new(1.0, t.border.gamma_multiply(0.5)));
            }
        });
        if let Some(id) = toggle
            && let Some((a, _)) = self.alerts.list.iter().find(|(a, _)| a.id == id)
        {
            let mut a = a.clone();
            a.active = !a.active;
            if a.active && a.expired(now) {
                a.expires = None;
            }
            self.save_alert(a);
        }
        if let Some(id) = edit
            && let Some((a, _)) = self.alerts.list.iter().find(|(a, _)| a.id == id)
        {
            self.open_alert_dialog(Some(a.clone()));
        }
        if let Some(id) = delete {
            self.delete_alert(id);
        }
    }

    /// Shared history in the right-hand widget and the bottom panel.
    pub(crate) fn alert_log_tab(&mut self, ui: &mut Ui, t: &Theme) {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(trf!("{} records", self.alerts.log.len())).color(t.text2));
            let unread = self.alerts.unread_count();
            if ui
                .add_enabled_ui(unread > 0, |ui| small_button(ui, t, tr("Mark all read"), false))
                .inner
                .clicked()
            {
                let ids: Vec<_> = self.alerts.unread.iter().copied().collect();
                self.alerts.mark_read(&mut self.store, &ids);
                ui.ctx().request_repaint();
            }
            if !self.alerts.log.is_empty() && small_button(ui, t, tr("Clear log"), false).clicked() {
                match self.store.clear_alert_log() {
                    Ok(()) => {
                        self.alerts.log.clear();
                        self.alerts.pending.clear();
                        self.alerts.handoff_pending.clear();
                        self.alerts.unread.clear();
                    }
                    Err(e) => crate::diag::crumb(format!("couldn't clear the alert log: {e}")),
                }
            }
        });
        ui.add(
            crate::widgets::field(&mut self.alerts.history_filter)
                .hint_text(tr("Search alert messages"))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(6.0);
        let query = self.alerts.history_filter.trim().to_lowercase();
        let rows: Vec<_> = self
            .alerts
            .log
            .iter()
            .filter(|f| {
                query.is_empty()
                    || format!(
                        "{} {} {} {} {} {}",
                        f.name,
                        f.symbol,
                        interval_label(&f.tf),
                        f.message,
                        tr(f.status().label()),
                        f.detail()
                    )
                    .to_lowercase()
                    .contains(&query)
            })
            .collect();
        if rows.is_empty() {
            crate::widgets::empty_state(
                ui,
                t,
                crate::icons::ph::CLOCK_COUNTER_CLOCKWISE,
                if query.is_empty() {
                    tr("No alert messages yet")
                } else {
                    tr("No matching messages")
                },
            );
            return;
        }
        let tz = self.message_timezone();
        let can_read = ui
            .ctx()
            .input(|i| i.focused && !i.viewport().minimized.unwrap_or(false))
            && self.modal.is_none()
            && !egui::Popup::is_any_open(ui.ctx());
        let mut read = Vec::new();
        egui::ScrollArea::vertical()
            .id_salt(ui.id().with("alert-message-history"))
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for f in rows {
                    let unread = self.alerts.unread.contains(&f.id);
                    let status = f.status();
                    let color = match status {
                        DeliveryStatus::Success => t.pos,
                        DeliveryStatus::Failed | DeliveryStatus::Partial => t.neg,
                        DeliveryStatus::Pending => t.warn,
                        _ => t.text3,
                    };
                    let card = egui::Frame::new()
                        .fill(if unread {
                            crate::motion::lerp_color(t.card, t.accent, 0.12)
                        } else {
                            t.card
                        })
                        .stroke(Stroke::new(
                            1.0,
                            if unread {
                                t.accent.gamma_multiply(0.45)
                            } else {
                                t.border
                            },
                        ))
                        .corner_radius(6)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width()).max(0.0));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(egui::RichText::new(&f.name).font(theme::semibold(13.0)));
                                ui.label(egui::RichText::new(tr(status.label())).color(color).size(12.0))
                                    .on_hover_text(tr(
                                        "Success means the operating system or server accepted the message.",
                                    ));
                            });
                            let time = jiff::Timestamp::from_millisecond(f.time)
                                .map(|ts| ts.to_zoned(tz.clone()).strftime("%Y-%m-%d %H:%M:%S").to_string())
                                .unwrap_or_default();
                            ui.label(
                                egui::RichText::new(format!("{time} · {} · {}", f.symbol, interval_label(&f.tf)))
                                    .color(t.text3)
                                    .size(11.0),
                            );
                            let message = if f.results.iter().any(|r| r.channel == "Evaluation") {
                                trm(&f.message).into_owned()
                            } else {
                                shown(&f.symbol, &f.message)
                            };
                            ui.label(
                                egui::RichText::new(message)
                                    .color(if unread { t.text } else { t.text2 })
                                    .size(12.5),
                            );
                            if !f.results.is_empty() {
                                ui.label(egui::RichText::new(f.detail()).color(t.text2).size(11.5));
                            }
                        });
                    if unread {
                        let stripe = egui::Rect::from_min_size(
                            card.response.rect.min + vec2(1.0, 6.0),
                            vec2(3.0, (card.response.rect.height() - 12.0).max(0.0)),
                        );
                        ui.painter().rect_filled(stripe, CornerRadius::same(2), t.accent);
                    }
                    let response = ui
                        .interact(
                            card.response.rect,
                            ui.id().with(("alert-message", f.id)),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if can_read && unread && response.clicked() {
                        read.push(f.id);
                    }
                    ui.add_space(5.0);
                }
            });
        if !ui.ctx().will_discard() {
            self.alerts.mark_read(&mut self.store, &read);
            if !read.is_empty() {
                ui.ctx().request_repaint();
            }
        }
    }
}

/// A line drawing as an alert condition (`None` for other tools).
pub fn line_condition(d: &crate::chart::draw::Drawing, op: opentern_engine::alerts::Op) -> Option<Condition> {
    let (a, b) = (d.pts.first()?, d.pts.get(1).or(d.pts.first())?);
    let (extend, t1, p1, t2, p2) = match d.tool {
        Tool::TrendLine => (false, a.t, a.p, b.t, b.p),
        Tool::Ray | Tool::ExtendedLine => (true, a.t, a.p, b.t, b.p),
        Tool::HorizontalLine | Tool::HorizontalRay => (true, 0, a.p, 1, a.p),
        _ => return None,
    };
    Some(Condition::Line {
        op,
        t1,
        p1,
        t2,
        p2,
        extend,
        drawing: Some(d.id),
    })
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::unbounded;

    fn occurrence() -> Fired {
        serde_json::from_str(r#"{"alert_id":1,"name":"测试","symbol":"TEST","time":123,"message":"中文消息"}"#).unwrap()
    }

    #[test]
    fn unread_history_requires_click_and_mark_all_read_keeps_history() {
        let mut d = crate::drive::Driver::new("alert-unread-history");
        for k in 0..40 {
            let mut f = occurrence();
            f.message = format!("message {k}!");
            f.results = vec![DeliveryResult::failed("Telegram", "HTTP 500".into())];
            d.app.alerts.record(&mut d.app.store, f);
        }
        d.app.layout.widget = Some(crate::shell::Widget::Alerts);
        d.frame(vec![]);
        let painted = d.labelled_rects();
        let tab = painted.iter().find(|(text, _, _)| text == tr("Messages")).unwrap().1;
        let badge = painted
            .iter()
            .find(|(text, rect, _)| {
                text == "40" && rect.left() >= tab.right() - 2.0 && rect.left() < tab.right() + 15.0
            })
            .expect("count attached to Messages");
        assert!(badge.1.top() < tab.top() && badge.2.contains_rect(badge.1));
        assert_eq!(
            d.app.alerts.unread_count(),
            40,
            "opening Alerts is not reading Messages"
        );
        d.app.alerts.history_open = true;
        d.app.alerts.history_filter = "no match".into();
        d.frame(vec![]);
        assert_eq!(d.app.alerts.unread_count(), 40, "filtered-out messages stay unread");
        d.app.alerts.history_filter = "message 0!".into();
        let app = &mut d.app;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, d.screen)),
            focused: false,
            ..Default::default()
        };
        let mut out = d.ctx.run_ui(raw, |ui| app.frame(ui));
        out.textures_delta.clear();
        assert_eq!(
            d.app.alerts.unread_count(),
            40,
            "an unfocused window does not read messages"
        );
        d.frame(vec![]);
        assert_eq!(
            d.app.alerts.unread_count(),
            40,
            "visible messages stay unread until clicked"
        );
        let row = d.text_rect("message 0!").unwrap();
        d.click(row.center());
        assert_eq!(d.app.alerts.unread_count(), 39);
        let restored = Alerts::load(&d.app.store, d.app.scripts_dir());
        assert_eq!(restored.unread_count(), 39, "reading survives restart");
        let all = d.text_rect(tr("Mark all read")).unwrap();
        d.click(all.center());
        assert_eq!(
            d.app.alerts.unread_count(),
            0,
            "mark all includes filtered-out messages"
        );
        assert_eq!(d.app.alerts.log.len(), 40, "reading never deletes history");
        let restored = Alerts::load(&d.app.store, d.app.scripts_dir());
        assert_eq!(restored.unread_count(), 0);
        assert_eq!(d.app.panics, 0);
    }

    #[test]
    fn old_history_does_not_claim_success_or_invent_an_interval() {
        crate::i18n::set(crate::i18n::Lang::English);
        let f = occurrence();
        assert_eq!(f.status(), DeliveryStatus::Unknown);
        assert_eq!(f.tf, "");
        assert_eq!(interval_label("5m"), "5 minutes");
        assert_eq!(interval_label("1M"), "1 month");
    }

    #[test]
    fn partial_delivery_and_unknown_receipts_are_not_success() {
        let mut f = occurrence();
        f.results = vec![
            DeliveryResult {
                channel: "Webhook".into(),
                status: DeliveryStatus::Success,
                reason: None,
            },
            DeliveryResult::failed("Email", "SMTP refused".into()),
        ];
        assert_eq!(f.status(), DeliveryStatus::Partial);
        f.results[1].status = DeliveryStatus::Unknown;
        assert_eq!(f.status(), DeliveryStatus::Unknown);
        f.results[1].status = DeliveryStatus::Pending;
        assert_eq!(f.status(), DeliveryStatus::Pending);
    }

    #[test]
    fn a_daemon_receipt_refreshes_after_the_ui_takes_over() {
        let dir = std::env::temp_dir().join(format!("opentern-handoff-receipt-{}", std::process::id()));
        let mut store = opentern_core::Store::open(&dir).unwrap();
        store.clear_alert_log().unwrap();
        let mut f = occurrence();
        f.results = vec![DeliveryResult {
            channel: "Webhook".into(),
            status: DeliveryStatus::Pending,
            reason: None,
        }];
        let id = store.log_alert(1, f.time, &serde_json::to_string(&f).unwrap()).unwrap();
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("alerts.lock"))
            .unwrap();
        lock.try_lock().unwrap();
        let mut ui = Alerts::load(&store, dir.join("scripts"));
        assert_eq!(ui.log[0].status(), DeliveryStatus::Pending);
        f.results[0].status = DeliveryStatus::Success;
        f.completed = Some(now_ms());
        store.update_alert_log(id, &serde_json::to_string(&f).unwrap()).unwrap();
        ui.poll_delivery(&mut store);
        assert_eq!(ui.log[0].status(), DeliveryStatus::Success);
        assert!(ui.handoff_pending.is_empty());
        lock.unlock().unwrap();
        ui.flush(&mut store);
    }

    #[test]
    fn saving_fire_counters_does_not_rearm_once_per_bar_alerts() {
        let mut d = crate::drive::Driver::new("once-per-bar-receipts");
        d.app.alerts.save(
            &mut d.app.store,
            Alert {
                symbol: "TEST".into(),
                tf: "1m".into(),
                notify: false,
                condition: Condition::Price {
                    op: opentern_engine::alerts::Op::GreaterThan,
                    value: 10.0,
                },
                freq: Freq::OncePerBar,
                ..Alert::default()
            },
        );
        let fire = d
            .app
            .alerts
            .evaluate(&mut d.app.store, |_, _, _| crate::watcher::Probe::Values(11.0, 10.0, 0));
        assert_eq!(fire.len(), 1);
        d.app.alerts.fire(&mut d.app.store, 0, 11.0, String::new());
        assert!(
            d.app
                .alerts
                .evaluate(&mut d.app.store, |_, _, _| crate::watcher::Probe::Values(12.0, 10.0, 0))
                .is_empty()
        );
        assert_eq!(
            d.app
                .alerts
                .evaluate(&mut d.app.store, |_, _, _| crate::watcher::Probe::Values(
                    13.0, 10.0, 60_000
                ))
                .len(),
            1
        );
    }

    #[test]
    fn chinese_history_is_visible_beside_alerts_and_searchable_in_a_small_window() {
        let mut d = crate::drive::Driver::new("chinese-alert-history");
        d.screen = vec2(1000.0, 640.0);
        let ctx = d.ctx.clone();
        d.app.set_language(crate::i18n::Lang::Chinese, &ctx);
        let mut f = occurrence();
        f.tf = "5m".into();
        f.results = vec![DeliveryResult::failed(
            "Webhook",
            msg!("The server returned HTTP {code}.", code = 403),
        )];
        d.app.alerts.record(&mut d.app.store, f);
        d.app.layout.widget = Some(crate::shell::Widget::Alerts);
        d.app.alerts.history_open = true;
        let texts = d.texts();
        for expected in [
            tr("Alerts").to_string(),
            tr("Messages").to_string(),
            interval_label("5m"),
            "中文消息".into(),
        ] {
            assert!(
                texts.iter().any(|s| s.contains(&expected)),
                "missing {expected}: {texts:?}"
            );
        }
        assert!(texts.iter().any(|s| s.contains("403")));
        d.app.alerts.history_filter = "does-not-match".into();
        let texts = d.texts();
        assert!(!texts.iter().any(|s| s.contains("中文消息")));
        assert_eq!(d.app.panics, 0);
        crate::i18n::set(crate::i18n::Lang::English);
    }

    #[test]
    fn receipts_persist_and_evaluation_errors_are_deduplicated() {
        let dir = std::env::temp_dir().join(format!("opentern-receipts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = opentern_core::Store::open(&dir).unwrap();
        store.clear_alert_log().unwrap();
        let mut alerts = Alerts::load(&store, dir.join("scripts"));
        let mut f = occurrence();
        f.tf = "15m".into();
        f = alerts.record(&mut store, f);
        alerts.pending.insert(f.id, f.clone());
        let (tx, rx) = unbounded();
        alerts.receipts = rx;
        tx.send((f.id, vec![DeliveryResult::failed("Webhook", "HTTP 500".into())]))
            .unwrap();
        alerts.poll_delivery(&mut store);
        let restored = Alerts::load(&store, dir.join("scripts"));
        assert_eq!(restored.log[0].status(), DeliveryStatus::Failed);
        assert_eq!(restored.log[0].tf, "15m");
        assert!(restored.log[0].completed.is_some());
        alerts.save(
            &mut store,
            Alert {
                symbol: "TEST".into(),
                notify: false,
                ..Alert::default()
            },
        );
        for _ in 0..3 {
            alerts.evaluate(&mut store, |_, _, _| crate::watcher::Probe::Failed("bad script".into()));
        }
        assert_eq!(alerts.log.len(), 2);
        alerts.evaluate(&mut store, |_, _, _| crate::watcher::Probe::Values(0.0, 10.0, 1));
        alerts.evaluate(&mut store, |_, _, _| crate::watcher::Probe::Failed("bad script".into()));
        assert_eq!(alerts.log.len(), 3, "a new failure after recovery is recorded");
        alerts.flush(&mut store);
    }

    #[test]
    fn email_errors_are_plain() {
        let to = EmailTo {
            host: "smtp.example.invalid".into(),
            port: 587,
            user: "not an address".into(),
            to: "you@example.com".into(),
        };
        let e = send_email(&to, "pw", "s", "b").unwrap_err();
        assert!(e.contains("isn't an email address"), "{e}");
    }

    use super::*;

    #[test]
    fn buckets() {
        assert_eq!(bucket("1h", 3_600_000 * 5 + 10), 3_600_000 * 5);
        assert_eq!(bucket("nonsense", 86_400_000 + 1), 86_400_000);
    }

    fn script_driver(tf: &str, freq: Freq) -> crate::drive::Driver {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut d = crate::drive::Driver::new(&format!("script-alert-frequency-{n}"));
        d.app.alerts.save(
            &mut d.app.store,
            Alert {
                symbol: "TEST".into(),
                tf: tf.into(),
                condition: Condition::Script {
                    uid: 1,
                    study: "Synthetic signals".into(),
                    title: None,
                },
                freq,
                notify: false,
                sound: false,
                ..Alert::default()
            },
        );
        d
    }

    fn script_event(time: i64, price: f64, frequency: crate::watcher::ScriptFrequency) -> crate::watcher::ScriptEvent {
        crate::watcher::ScriptEvent {
            time,
            message: format!("TEST signal price {price}"),
            title: String::new(),
            frequency,
        }
    }

    fn script_poll(
        d: &mut crate::drive::Driver,
        forming: i64,
        events: Vec<crate::watcher::ScriptEvent>,
    ) -> Vec<(usize, String)> {
        d.app.alerts.evaluate(&mut d.app.store, |_, _, _| {
            crate::watcher::Probe::Script(events.clone(), forming)
        })
    }

    #[test]
    fn script_frequency_suppresses_changed_prices_in_three_and_five_minute_bars() {
        use crate::watcher::ScriptFrequency as S;
        for (tf, span) in [("3m", 180_000), ("5m", 300_000)] {
            let mut d = script_driver(tf, Freq::EveryTime);
            assert!(script_poll(&mut d, span, vec![]).is_empty());
            assert_eq!(
                script_poll(&mut d, span, vec![script_event(span, 100.0, S::OncePerBar)]).len(),
                1
            );
            for tick in 1..30 {
                assert!(
                    script_poll(
                        &mut d,
                        span,
                        vec![script_event(span, 100.0 + tick as f64, S::OncePerBar)]
                    )
                    .is_empty(),
                    "{tf}: price update {tick} repeated the same bar's signal"
                );
            }
            assert_eq!(
                script_poll(&mut d, span * 2, vec![script_event(span * 2, 200.0, S::OncePerBar)]).len(),
                1
            );
        }
    }

    #[test]
    fn script_close_frequency_waits_for_close_and_emits_only_once() {
        use crate::watcher::ScriptFrequency as S;
        let mut d = script_driver("5m", Freq::EveryTime);
        // A close-only call in the initial forming bar must not be seeded as
        // already delivered, even though historical events are seeded.
        assert!(script_poll(&mut d, 300_000, vec![script_event(300_000, 100.0, S::OncePerBarClose)]).is_empty());
        assert!(script_poll(&mut d, 300_000, vec![script_event(300_000, 101.0, S::OncePerBarClose)]).is_empty());
        let fire = script_poll(&mut d, 600_000, vec![script_event(300_000, 102.0, S::OncePerBarClose)]);
        assert_eq!(fire.len(), 1);
        assert!(fire[0].1.ends_with("102"));
        assert!(script_poll(&mut d, 600_000, vec![script_event(300_000, 103.0, S::OncePerBarClose)]).is_empty());
    }

    #[test]
    fn dialog_once_per_bar_limits_even_all_frequency_and_mixed_script_calls() {
        use crate::watcher::ScriptFrequency as S;
        let mut d = script_driver("3m", Freq::OncePerBar);
        assert!(script_poll(&mut d, 180_000, vec![]).is_empty());
        assert_eq!(
            script_poll(&mut d, 180_000, vec![script_event(180_000, 100.0, S::All)]).len(),
            1
        );
        assert!(script_poll(&mut d, 180_000, vec![script_event(180_000, 101.0, S::All)]).is_empty());
        assert!(script_poll(&mut d, 360_000, vec![script_event(180_000, 102.0, S::OncePerBarClose)]).is_empty());
        assert_eq!(
            script_poll(&mut d, 360_000, vec![script_event(360_000, 103.0, S::All)]).len(),
            1
        );
    }

    #[test]
    fn explicit_all_frequency_keeps_distinct_messages_and_once_queues_only_one() {
        use crate::watcher::ScriptFrequency as S;
        for (freq, expected) in [(Freq::EveryTime, 2), (Freq::Once, 1)] {
            let mut d = script_driver("5m", freq);
            assert!(script_poll(&mut d, 300_000, vec![]).is_empty());
            assert_eq!(
                script_poll(
                    &mut d,
                    300_000,
                    vec![
                        script_event(300_000, 100.0, S::All),
                        script_event(300_000, 101.0, S::All)
                    ]
                )
                .len(),
                expected
            );
        }
    }

    #[test]
    fn script_reload_does_not_rearm_an_already_delivered_bar() {
        use crate::watcher::{Probe, ScriptFrequency as S};
        let mut d = script_driver("5m", Freq::EveryTime);
        assert!(script_poll(&mut d, 300_000, vec![]).is_empty());
        assert_eq!(
            script_poll(&mut d, 300_000, vec![script_event(300_000, 100.0, S::OncePerBar)]).len(),
            1
        );
        assert!(
            d.app
                .alerts
                .evaluate(&mut d.app.store, |_, _, _| Probe::ScriptReset(vec![], 300_000))
                .is_empty()
        );
        assert!(script_poll(&mut d, 300_000, vec![script_event(300_000, 101.0, S::OncePerBar)]).is_empty());
        assert_eq!(
            script_poll(&mut d, 600_000, vec![script_event(600_000, 102.0, S::OncePerBar)]).len(),
            1
        );
    }

    #[test]
    fn history_catchup_does_not_deliver_recomputed_past_signals_in_any_interval() {
        use crate::watcher::ScriptFrequency as S;
        for (tf, span) in [("1m", 60_000), ("3m", 180_000), ("5m", 300_000), ("15m", 900_000)] {
            let mut d = script_driver(tf, Freq::EveryTime);
            assert!(script_poll(&mut d, span, vec![]).is_empty());
            // Reconnection delivers several bars at once. Different prices on
            // old bars are recalculation results, not new realtime signals.
            let history = (2..=10)
                .map(|n| script_event(span * n, 100.0 + n as f64, S::OncePerBar))
                .collect();
            let fired = script_poll(&mut d, span * 10, history);
            assert_eq!(fired.len(), 1, "{tf}: replayed a backlog as live alerts");
            assert!(fired[0].1.ends_with("110"));
            assert!(
                script_poll(
                    &mut d,
                    span * 10,
                    vec![script_event(span * 8, 999.0, S::OncePerBarClose)]
                )
                .is_empty(),
                "{tf}: a late historical close must not be delivered"
            );
            // A bar actually observed forming still closes normally.
            let fired = script_poll(
                &mut d,
                span * 11,
                vec![script_event(span * 10, 111.0, S::OncePerBarClose)],
            );
            assert_eq!(fired.len(), 1, "{tf}: suppressed a genuine live close");
        }
    }
}

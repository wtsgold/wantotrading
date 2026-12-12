//! Independent, locally hosted dashboards in separate native child
//! webview. Research can request public data and a chart handoff, never orders,
//! credentials, scripts or workspace files.
use crate::{
    app::App,
    i18n::{msg, nt, tr, trf, trm},
    shell::Widget,
    theme::Theme,
    widgets as w,
};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Deserialize)]
struct Installation {
    schema: u32,
    node: PathBuf,
    root: PathBuf,
    server: PathBuf,
    #[serde(default = "default_entry_marker")]
    entry_marker: PathBuf,
}
fn default_entry_marker() -> PathBuf {
    "dist/dashboard.html".into()
}
fn installed_runtime(dir: &Path) -> bool {
    std::fs::read(dir.join("runtime.json"))
        .ok()
        .filter(|b| b.len() < 65536)
        .and_then(|b| serde_json::from_slice::<Installation>(&b).ok())
        .is_some_and(|i| {
            i.schema == 1 && i.node.is_file() && i.server.is_file() && i.root.join(i.entry_marker).is_file()
        })
}

#[derive(Clone, Copy)]
pub(crate) enum Dashboard {
    WorldMonitor,
    Osiris,
    TickStock,
    OpenStock,
}
impl Dashboard {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn path(self) -> &'static str {
        if matches!(self, Self::TickStock) {
            "/global-research"
        } else {
            "/dashboard"
        }
    }
    fn widget(self) -> Widget {
        match self {
            Self::WorldMonitor => Widget::WorldMonitor,
            Self::Osiris => Widget::Osiris,
            Self::TickStock => Widget::TickStock,
            Self::OpenStock => Widget::OpenStock,
        }
    }
    fn folder(self) -> &'static str {
        match self {
            Self::WorldMonitor => "world-monitor",
            Self::Osiris => "osiris",
            Self::TickStock => "tick-stock-panel",
            Self::OpenStock => "openstock",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::WorldMonitor => "world_monitor_folder",
            Self::Osiris => "osiris_folder",
            Self::TickStock => "tick_stock_folder",
            Self::OpenStock => "open_stock_folder",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::WorldMonitor => "wantotrading",
            Self::Osiris => "wantotrading",
            Self::TickStock => "wantotrading",
            Self::OpenStock => "wantotrading",
        }
    }
}

#[derive(Deserialize)]
struct Ready {
    url: String,
    token: String,
}

impl Ready {
    fn valid(&self) -> bool {
        self.url
            .strip_prefix("http://127.0.0.1:")
            .is_some_and(|s| s.parse::<u16>().is_ok_and(|n| n > 0))
            && self.token.len() == 64
            && self.token.bytes().all(|c| c.is_ascii_hexdigit())
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn entry(&self, path: &str, lang: &str) -> String {
        format!("{}{path}?lang={lang}&_opentern_token={}", self.url, self.token)
    }
}

struct Runtime {
    ready: crossbeam_channel::Receiver<Result<Ready, String>>,
    // Dropping the sender closes the child's stdin, shutting down this owned
    // host and its data service. The child is never adopted from another app.
    _stop: crossbeam_channel::Sender<()>,
}

fn start(dir: &Path, ctx: egui::Context) -> Result<Runtime, String> {
    let manifest = dir.join("runtime.json");
    let data = std::fs::read(&manifest)
        .map_err(|_| nt!("Install World Monitor or select its local installation folder.").to_string())?;
    let install: Installation =
        serde_json::from_slice(&data).map_err(|_| nt!("The World Monitor installation is incomplete.").to_string())?;
    if install.schema != 1
        || !install.node.is_file()
        || !install.root.join(&install.entry_marker).is_file()
        || !install.server.is_file()
    {
        return Err(nt!("The World Monitor installation is incomplete.").into());
    }
    let (tx, rx) = crossbeam_channel::bounded(1);
    let (stop, stopped) = crossbeam_channel::bounded::<()>(0);
    let dir = dir.to_path_buf();
    std::thread::Builder::new()
        .name("world-monitor-host".into())
        .spawn(move || {
            use std::{
                io::{BufRead, BufReader, Read},
                process::{Command, Stdio},
            };
            let result = (|| {
                let log = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join("host.log"))
                    .map_err(|e| e.to_string())?;
                let mut command = Command::new(&install.node);
                command
                    .arg(&install.server)
                    .arg(&manifest)
                    .env(
                        "WANTO_MARKET_BINARY",
                        std::env::current_exe().map_err(|e| e.to_string())?,
                    )
                    .current_dir(&install.root)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(log);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    command.creation_flags(0x08000000);
                }
                let mut child = command.spawn().map_err(|e| {
                    let e = e.to_string();
                    msg!("Couldn't start World Monitor: {e}")
                })?;
                let input = child.stdin.take();
                let stdout = child.stdout.take().expect("piped child output");
                let mut line = String::new();
                // Node emits just one bounded ready record; errors stay local and
                // never expose its per-session token in diagnostics or the UI.
                let read = BufReader::new(stdout).take(4096).read_line(&mut line);
                let ready = read
                    .ok()
                    .filter(|n| *n > 0)
                    .and_then(|_| serde_json::from_str::<Ready>(&line).ok())
                    .filter(Ready::valid);
                match ready {
                    Some(ready) => {
                        let _ = tx.send(Ok(ready));
                        ctx.request_repaint();
                    }
                    None => {
                        drop(input);
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(nt!("World Monitor couldn't start. Check its local installation.").into());
                    }
                }
                loop {
                    match stopped.recv_timeout(Duration::from_millis(500)) {
                        Ok(()) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                    }
                    if child.try_wait().ok().flatten().is_some() {
                        return Err(nt!("World Monitor couldn't start. Check its local installation.").into());
                    }
                }
                drop(input);
                let began = Instant::now();
                loop {
                    if child.try_wait().ok().flatten().is_some() {
                        break;
                    }
                    if began.elapsed() > Duration::from_secs(15) {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(30));
                }
                Ok::<(), String>(())
            })();
            if let Err(e) = result {
                let _ = tx.send(Err(e));
                ctx.request_repaint();
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Runtime { ready: rx, _stop: stop })
}

#[derive(Default)]
pub struct Monitor {
    install: Option<crate::module_install::Job>,
    install_error: Option<String>,
    resume_after: Option<Instant>,
    navigation: Arc<Mutex<Option<MarketNavigation>>>,
    rect: Option<egui::Rect>,
    loaded: bool,
    folder: Option<PathBuf>,
    runtime: Option<Runtime>,
    ready: Option<Ready>,
    error: Option<String>,
    rail_hint: Option<(String, f32)>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    painted_hint: Option<(String, f32)>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    language: String,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    view: Option<wry::WebView>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    context: Option<wry::WebContext>,
    shown: bool,
}

#[derive(Clone)]
pub(crate) struct MarketNavigation {
    pub symbol: opentern_core::Symbol,
    pub interval: opentern_core::Timeframe,
    pub backtest: bool,
}

#[cfg(any(target_os = "windows", target_os = "macos", test))]
fn parse_market_navigation(message: &str) -> Option<MarketNavigation> {
    if message.len() > 512 {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    let object = value.as_object()?;
    if object
        .keys()
        .any(|key| !["action", "symbol", "interval", "view"].contains(&key.as_str()))
        || value["action"] != "open-market-chart"
        || !matches!(value["view"].as_str(), Some("chart" | "backtest"))
    {
        return None;
    }
    let symbol = opentern_data::research::symbol(value["symbol"].as_str()?).ok()?;
    // A-share settlement and lot rules live in the dedicated research engine.
    if value["view"] == "backtest" && symbol.currency == "CNY" {
        return None;
    }
    let interval = opentern_core::Timeframe::parse(value["interval"].as_str()?).filter(|tf| tf.count <= 10080)?;
    Some(MarketNavigation {
        symbol,
        interval,
        backtest: value["view"] == "backtest",
    })
}

#[cfg(any(target_os = "windows", target_os = "macos", test))]
fn queue_market_navigation(queue: &Mutex<Option<MarketNavigation>>, message: &str, source: &str, origin: &str) -> bool {
    if source != origin && !source.starts_with(&(origin.to_owned() + "/")) {
        return false;
    }
    let Some(navigation) = parse_market_navigation(message) else {
        return false;
    };
    if let Ok(mut pending) = queue.lock() {
        *pending = Some(navigation);
        return true;
    }
    false
}

impl Monitor {
    pub(crate) fn take_navigation(&self) -> Option<MarketNavigation> {
        self.navigation.lock().ok().and_then(|mut pending| pending.take())
    }
    pub fn begin_frame(&mut self) {
        self.rect = None;
        self.rail_hint = None;
    }
    pub(crate) fn rail_hint(&mut self, response: &egui::Response, text: &str) {
        if response.hovered() {
            self.rail_hint = Some((text.to_owned(), response.rect.center().y));
        }
    }
    fn hide(&mut self) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if let Some(view) = &self.view {
            let _ = view.set_visible(false);
        }
    }
    fn release(&mut self) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            self.view = None;
            self.context = None;
            self.painted_hint = None;
        }
        self.shown = false;
        self.ready = None;
        self.runtime = None;
    }
    fn reset(&mut self) {
        self.release();
        self.error = None;
    }
}

impl App {
    fn dashboard(&self, kind: Dashboard) -> &Monitor {
        match kind {
            Dashboard::WorldMonitor => &self.world_monitor,
            Dashboard::Osiris => &self.osiris,
            Dashboard::TickStock => &self.tick_stock,
            Dashboard::OpenStock => &self.open_stock,
        }
    }
    fn dashboard_mut(&mut self, kind: Dashboard) -> &mut Monitor {
        match kind {
            Dashboard::WorldMonitor => &mut self.world_monitor,
            Dashboard::Osiris => &mut self.osiris,
            Dashboard::TickStock => &mut self.tick_stock,
            Dashboard::OpenStock => &mut self.open_stock,
        }
    }
    fn dashboard_folder(&self, kind: Dashboard) -> PathBuf {
        if !crate::browser_worker::enabled()
            && let Some(folder) = crate::bundled::dashboard(
                self.store.dir(),
                kind.folder(),
                self.account
                    .session
                    .as_ref()
                    .map(|s| serde_json::json!({"id":s.id,"name":s.name,"email":s.email})),
            )
        {
            return folder;
        }
        if let Some(session) = &self.account.session {
            let target = self.store.dir().join("integrations").join(kind.folder());
            if !target.join("runtime.json").is_file() {
                let source = session.home.join("integrations").join(kind.folder());
                if let Ok(bytes) = std::fs::read(source.join("runtime.json"))
                    && let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(&bytes)
                {
                    let mut config = serde_json::Map::new();
                    for key in ["schema", "node", "root", "server", "entry_marker", "python", "mongo"] {
                        if let Some(value) = manifest.get(key) {
                            config.insert(key.into(), value.clone());
                        }
                    }
                    config.insert("application".into(), kind.folder().into());
                    config.insert("state".into(), target.to_string_lossy().to_string().into());
                    config.insert("port".into(), 0.into());
                    config.insert(
                        "identity".into(),
                        serde_json::json!({"id":session.id,"name":session.name,"email":session.email}),
                    );
                    if std::fs::create_dir_all(&target).is_ok() {
                        let _ = std::fs::write(
                            target.join("runtime.json"),
                            serde_json::to_vec(&config).unwrap_or_default(),
                        );
                        for archive in ["source.zip", "worldmonitor-source.zip"] {
                            if source.join(archive).is_file() {
                                let _ = std::fs::copy(source.join(archive), target.join(archive));
                            }
                        }
                    }
                }
            }
            return target;
        }
        self.dashboard(kind)
            .folder
            .clone()
            .unwrap_or_else(|| self.store.dir().join("integrations").join(kind.folder()))
    }
    pub(crate) fn world_monitor_page(&mut self, ui: &mut egui::Ui, t: &Theme) {
        self.dashboard_page(ui, t, Dashboard::WorldMonitor);
    }
    pub(crate) fn browser_surface(&self) -> serde_json::Value {
        if self.settings.is_some() || self.account.language_open || self.account.open {
            return serde_json::Value::Null;
        }
        if self.layout.widget == Some(Widget::Claude) {
            return self.browser_agent_rect.map_or(
                serde_json::Value::Null,
                |r| serde_json::json!({"key":"agent","rect":[r.min.x,r.min.y,r.max.x,r.max.y]}),
            );
        }
        let (key, kind) = match self.layout.widget {
            Some(Widget::WorldMonitor) => ("world", Dashboard::WorldMonitor),
            Some(Widget::Osiris) => ("intel", Dashboard::Osiris),
            Some(Widget::TickStock) => ("research", Dashboard::TickStock),
            Some(Widget::OpenStock) => ("markets", Dashboard::OpenStock),
            _ => return serde_json::Value::Null,
        };
        let monitor = self.dashboard(kind);
        monitor.rect.map_or(
            serde_json::Value::Null,
            |r| serde_json::json!({"key":key,"rect":[r.min.x,r.min.y,r.max.x,r.max.y],"hint":monitor.rail_hint}),
        )
    }
    pub(crate) fn dashboard_page(&mut self, ui: &mut egui::Ui, t: &Theme, kind: Dashboard) {
        if crate::browser_worker::enabled() {
            self.dashboard_mut(kind).rect = Some(ui.available_rect_before_wrap());
            return;
        }

        if !self.dashboard(kind).loaded {
            let folder = self.store.value(kind.key()).map(PathBuf::from);
            let m = self.dashboard_mut(kind);
            m.folder = folder;
            m.loaded = true;
        }
        self.dashboard_mut(kind).rect = Some(ui.available_rect_before_wrap());
        if crate::module_install::supported()
            && (self.dashboard(kind).install.is_some()
                || !installed_runtime(&self.dashboard_folder(kind))
                || crate::module_install::needs_webview())
        {
            self.module_install_page(ui, t, kind);
            return;
        }
        ui.vertical_centered(|ui| {
            ui.add_space(30.0);
            if let Some(e) = &self.dashboard(kind).error {
                ui.colored_label(
                    t.neg,
                    if !matches!(kind, Dashboard::WorldMonitor) {
                        tr("The local dashboard could not start. Check its installation.").to_owned()
                    } else {
                        trm(e).to_string()
                    },
                );
                if w::secondary(ui, &trf!("Select {name} folder", name = kind.title())).clicked()
                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                {
                    self.dashboard_mut(kind).folder = Some(folder.clone());
                    let _ = self.store.set_value(kind.key(), &folder.to_string_lossy());
                    self.dashboard_mut(kind).reset();
                }
                if w::secondary(ui, tr("Try again")).clicked() {
                    self.dashboard_mut(kind).reset();
                }
            } else if !self.dashboard(kind).shown {
                ui.spinner();
                ui.label(trf!("Starting {name}…", name = kind.title()));
            }
        });
    }

    pub(crate) fn sync_world_monitor(&mut self, frame: &eframe::Frame) {
        self.sync_dashboard(frame, Dashboard::WorldMonitor);
        self.sync_dashboard(frame, Dashboard::Osiris);
        self.sync_dashboard(frame, Dashboard::TickStock);
        self.sync_dashboard(frame, Dashboard::OpenStock);
    }
    pub(crate) fn poll_module_installs(&mut self) {
        for kind in [
            Dashboard::WorldMonitor,
            Dashboard::Osiris,
            Dashboard::TickStock,
            Dashboard::OpenStock,
        ] {
            if let Some(result) = self.dashboard(kind).install.as_ref().and_then(|job| job.finish()) {
                let m = self.dashboard_mut(kind);
                m.install = None;
                match result {
                    Ok(()) => {
                        m.install_error = None;
                        m.reset();
                    }
                    Err(error) => m.install_error = Some(crate::module_install::error_message(&error)),
                }
                self.module_updates.invalidate();
            }
        }
    }
    pub(crate) fn module_updates_panel(&mut self, ui: &mut egui::Ui, t: &Theme) {
        if !crate::module_install::supported() || crate::browser_worker::enabled() {
            return;
        }
        crate::dialogs::section(ui, t, tr("Module updates"));
        if w::secondary(
            ui,
            if self.module_updates.checking() {
                tr("Checking")
            } else {
                tr("Check module updates")
            },
        )
        .clicked()
        {
            self.module_updates.check(ui.ctx());
        }
        if self.module_updates.error {
            ui.colored_label(t.text2, tr("Couldn't check module updates. Try again later."));
        }
        let mut any = false;
        for (kind, label) in [
            (Dashboard::WorldMonitor, tr("Global dashboard")),
            (Dashboard::Osiris, tr("Intelligence hub")),
            (Dashboard::TickStock, tr("Stock research")),
            (Dashboard::OpenStock, tr("Market heatmap")),
        ] {
            if crate::module_install::payload_root(kind.folder()).is_none() {
                continue;
            }
            any = true;
            ui.horizontal(|ui| {
                ui.label(label);
                if let Some(job) = &self.dashboard(kind).install {
                    if let Some(p) = job.progress() {
                        ui.label(trf!(
                            "{done:.1} / {total:.1} MB",
                            done = p.done as f64 / 1e6,
                            total = p.total as f64 / 1e6
                        ));
                    }
                    ui.spinner();
                } else if self.module_updates.available(kind.folder()) {
                    if w::primary(ui, tr("Upgrade module")).clicked() {
                        let catalog = self.module_updates.latest.clone();
                        let ctx = self.egui_ctx.clone();
                        let m = self.dashboard_mut(kind);
                        m.resume_after = Some(Instant::now() + Duration::from_secs(3));
                        m.release();
                        m.install_error = None;
                        m.install = Some(crate::module_install::Job::start_catalog(kind.folder(), catalog, ctx));
                    }
                } else {
                    ui.label(trf!(
                        "Installed: {version}",
                        version = crate::module_install::selected_catalog(kind.folder()).version
                    ));
                }
            });
            if let Some(error) = &self.dashboard(kind).install_error {
                ui.colored_label(t.neg, trm(error));
            }
        }
        if !any {
            ui.label(tr("No downloaded modules yet."));
        }
    }
    fn module_install_page(&mut self, ui: &mut egui::Ui, t: &Theme, kind: Dashboard) {
        use opentern_core::addons::Phase;
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.heading(tr("Install this workspace"));
            ui.label(tr("This module runs on your computer."));
            if let Some(job) = &self.dashboard(kind).install {
                let status = job.progress();
                let phase = status.as_ref().map_or(Phase::Waiting, |p| p.phase);
                ui.label(match phase {
                    Phase::Waiting => tr("Waiting for another module installation…"),
                    Phase::Downloading => tr("Downloading module…"),
                    Phase::Verifying => tr("Verifying download…"),
                    Phase::Extracting => tr("Unpacking module…"),
                    Phase::Installing => tr("Installing module and system components…"),
                });
                if let Some(p) = status.filter(|p| p.total > 0) {
                    ui.add(egui::ProgressBar::new(p.done as f32 / p.total as f32).text(trf!(
                        "{done:.1} / {total:.1} MB",
                        done = p.done as f64 / 1e6,
                        total = p.total as f64 / 1e6
                    )));
                }
                ui.add_enabled_ui(phase != Phase::Installing, |ui| {
                    if w::secondary(ui, tr("Cancel")).clicked() {
                        job.cancel();
                    }
                });
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            } else {
                ui.label(trf!(
                    "Download: {size:.1} MB",
                    size = crate::module_install::remaining(kind.folder()) as f64 / 1e6
                ));
                ui.label(trf!(
                    "Disk space: {size:.1} MB",
                    size = crate::module_install::disk_bytes(kind.folder()) as f64 / 1e6
                ));
                ui.label(tr(
                    "Installed dependencies are reused. A system web component may require an additional download.",
                ));
                if let Some(error) = &self.dashboard(kind).install_error {
                    ui.colored_label(t.neg, trm(error));
                }
                if w::primary(ui, tr("Download and open")).clicked() {
                    let ctx = self.egui_ctx.clone();
                    let m = self.dashboard_mut(kind);
                    m.install_error = None;
                    m.install = Some(crate::module_install::Job::start(kind.folder(), ctx));
                }
            }
        });
    }
    fn sync_dashboard(&mut self, frame: &eframe::Frame, kind: Dashboard) {
        let selected = self.layout.widget == Some(kind.widget());
        if !selected {
            // Keep this session's page, map, scroll and data caches alive.
            // Monitor and its owned host are dropped when wantotrading exits.
            self.dashboard_mut(kind).hide();
            return;
        }
        if self.dashboard(kind).install.is_some()
            || self.dashboard(kind).resume_after.is_some_and(|t| Instant::now() < t)
        {
            self.egui_ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        let dir = self.dashboard_folder(kind);
        if crate::module_install::supported() && (!installed_runtime(&dir) || crate::module_install::needs_webview()) {
            return;
        }
        let ctx = self.egui_ctx.clone();
        let blocked = self.modal.is_some()
            || self.settings.is_some()
            || self.account.open
            || self.account.language_open
            || egui::Popup::is_any_open(&ctx);
        let lang = crate::i18n::current().code();
        let lang = if lang == "zh-Hans" { "zh" } else { lang };
        let dark = self.t().dark;
        let m = self.dashboard_mut(kind);
        if m.runtime.is_none() && m.error.is_none() {
            match start(&dir, ctx.clone()) {
                Ok(r) => m.runtime = Some(r),
                Err(e) => m.error = Some(e),
            }
        }
        if let Some(runtime) = &m.runtime {
            match runtime.ready.try_recv() {
                Ok(Ok(ready)) => m.ready = Some(ready),
                Ok(Err(e)) => {
                    m.error = Some(e);
                    m.release();
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) if m.ready.is_none() => {
                    m.error = Some(nt!("World Monitor couldn't start. Check its local installation.").into())
                }
                _ => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            let Some(ready) = &m.ready else {
                return;
            };
            let Some(rect) = m.rect.filter(|r| r.width() > 2.0 && r.height() > 2.0) else {
                if let Some(v) = &m.view {
                    let _ = v.set_visible(false);
                }
                return;
            };
            if blocked {
                if let Some(v) = &m.view {
                    let _ = v.set_visible(false);
                }
                return;
            }
            let scale = ctx.pixels_per_point() as f64;
            let bounds = wry::Rect {
                position: wry::dpi::PhysicalPosition::new(
                    (rect.min.x as f64 * scale).round() as i32,
                    (rect.min.y as f64 * scale).round() as i32,
                )
                .into(),
                size: wry::dpi::PhysicalSize::new(
                    (rect.width() as f64 * scale).round() as u32,
                    (rect.height() as f64 * scale).round() as u32,
                )
                .into(),
            };
            if m.view.is_none() {
                if m.context.is_none() {
                    m.context = Some(wry::WebContext::new(Some(dir.join("webview"))));
                }
                let theme = if dark { "dark" } else { "light" };
                let script = format!("localStorage.setItem('worldmonitor-theme','{theme}');");
                let origin = ready.url.clone();
                let external = ctx.clone();
                let links = ctx.clone();
                let chart_origin = ready.url.clone();
                let chart_queue = m.navigation.clone();
                let chart_wake = ctx.clone();
                let builder = wry::WebViewBuilder::new_with_web_context(m.context.as_mut().unwrap())
                    .with_bounds(bounds)
                    .with_background_color((12, 17, 19, 255))
                    .with_autoplay(false)
                    .with_initialization_script(script)
                    .with_ipc_handler(move |request| {
                        if matches!(kind, Dashboard::TickStock)
                            && queue_market_navigation(
                                &chart_queue,
                                request.body(),
                                &request.uri().to_string(),
                                &chart_origin,
                            )
                        {
                            chart_wake.request_repaint();
                        }
                    })
                    .with_navigation_handler(move |url| {
                        if url.starts_with(&(origin.clone() + "/")) {
                            return true;
                        }
                        if url.starts_with("https://") || url.starts_with("http://") {
                            external.open_url(egui::OpenUrl::new_tab(url));
                        }
                        false
                    })
                    .with_new_window_req_handler(move |url, _| {
                        if url.starts_with("https://") || url.starts_with("http://") {
                            links.open_url(egui::OpenUrl::new_tab(url));
                        }
                        wry::NewWindowResponse::Deny
                    })
                    .with_url(ready.entry(kind.path(), lang));
                match builder.build_as_child(frame) {
                    Ok(view) => {
                        m.view = Some(view);
                        m.shown = true;
                        m.language = lang.into();
                        ctx.request_repaint();
                    }
                    Err(e) => {
                        let e = e.to_string();
                        m.error = Some(msg!("Couldn't open World Monitor: {e}"));
                        m.release();
                        return;
                    }
                }
            }
            if let Some(view) = &m.view {
                let _ = view.set_bounds(bounds);
                let _ = view.set_visible(true);
                // A child webview paints above egui, including egui tooltips.
                // Mirror rail hints in its DOM, clear of the page scrollbar.
                if m.painted_hint != m.rail_hint {
                    let hint = m
                        .rail_hint
                        .as_ref()
                        .map(|(text, y)| (text, (y - rect.min.y) / rect.height()));
                    let _ = view.evaluate_script(&rail_hint_script(hint.map(|(text, y)| (text.as_str(), y))));
                    m.painted_hint = m.rail_hint.clone();
                }
                if m.language != lang {
                    let simple = if lang.starts_with("zh") { "zh" } else { "en" };
                    let init = format!(
                        "localStorage.setItem('wm-locale-explicit',{0:?});localStorage.setItem('wantotrading-intel-language',{0:?});localStorage.setItem('wanto-global-language',{1:?});document.cookie='NEXT_LOCALE='+{0:?}+'; Path=/; SameSite=Lax';",
                        simple, lang
                    );
                    let _ = view.evaluate_script(&init);
                    let url = serde_json::to_string(&format!("{}{}?lang={lang}", ready.url, kind.path())).unwrap();
                    let _ = view.evaluate_script(&format!("location.replace({url});"));
                    m.language = lang.into();
                }
            }
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = (frame, lang, dark);
            m.error = Some(nt!("Embedded World Monitor requires Windows or macOS.").into());
            m.release();
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn rail_hint_script(hint: Option<(&str, f32)>) -> String {
    let hint = serde_json::to_string(&hint).unwrap();
    format!(
        "(()=>{{const hint={hint};let n=document.getElementById('ot-native-rail-hint');if(!hint){{n?.remove();return;}}if(!document.body)return;if(!n){{n=document.createElement('div');n.id='ot-native-rail-hint';n.setAttribute('role','tooltip');n.style.cssText='position:fixed;right:20px;z-index:2147483647;pointer-events:none;padding:7px 10px;border:1px solid #657180;border-radius:6px;background:#202731;color:#f0f4f8;font:13px sans-serif;max-width:240px;';document.body.append(n);}}n.textContent=hint[0];n.style.top=Math.max(5,Math.min(innerHeight-42,hint[1]*innerHeight-15))+'px';}})();"
    )
}

/// Exercise the real Windows child-webview path in an owned hidden window.
/// The report contains only geometry and DOM readiness, never the host token.
#[cfg(windows)]
#[allow(deprecated)]
pub fn verify_native(folder: &Path, report: &Path) -> Result<(), String> {
    let application = std::fs::read(folder.join("runtime.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|v| v["application"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let osiris = application == "osiris";
    let stock = matches!(application.as_str(), "tick-stock-panel" | "openstock");
    use winit::{
        application::ApplicationHandler,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        platform::pump_events::EventLoopExtPumpEvents,
        window::{Window, WindowId},
    };
    struct Pump;
    impl ApplicationHandler for Pump {
        fn resumed(&mut self, _: &ActiveEventLoop) {}
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }
    let runtime = start(folder, egui::Context::default())?;
    let ready = runtime
        .ready
        .recv_timeout(Duration::from_secs(if stock { 90 } else { 20 }))
        .map_err(|e| e.to_string())??;
    let mut events = EventLoop::new().map_err(|e| e.to_string())?;
    let window = events
        .create_window(
            Window::default_attributes()
                .with_visible(false)
                .with_inner_size(winit::dpi::LogicalSize::new(1400.0, 900.0)),
        )
        .map_err(|e| e.to_string())?;
    let mut context = wry::WebContext::new(Some(folder.join("verify-webview")));
    let navigation = Arc::new(Mutex::new(None));
    let ipc_navigation = navigation.clone();
    let ipc_origin = ready.url.clone();
    let view = wry::WebViewBuilder::new_with_web_context(&mut context)
        .with_ipc_handler(move |request| {
            let _ = queue_market_navigation(&ipc_navigation, request.body(), &request.uri().to_string(), &ipc_origin);
        })
        .with_bounds(wry::Rect {
            position: wry::dpi::LogicalPosition::new(0.0, 0.0).into(),
            size: wry::dpi::LogicalSize::new(1354.0, 900.0).into(),
        })
        .with_initialization_script(
            "localStorage.setItem('worldmonitor-theme','dark');localStorage.setItem('worldmonitor-variant','full');",
        )
        .with_url(ready.entry(
            if application == "tick-stock-panel" {
                "/global-research"
            } else {
                "/dashboard"
            },
            "zh",
        ))
        .build_as_child(&window)
        .map_err(|e| e.to_string())?;
    let began = Instant::now();
    let mut last = Instant::now() - Duration::from_secs(2);
    let (tx, rx) = crossbeam_channel::bounded(4);
    let mut pump = Pump;
    let mut cycled = false;
    while began.elapsed() < Duration::from_secs(60) {
        events.pump_app_events(Some(Duration::from_millis(20)), &mut pump);
        if last.elapsed() > Duration::from_millis(500) {
            last = Instant::now();
            let tx = tx.clone();
            let probe = if stock {
                "({title:document.title,language:document.documentElement.lang,panels:document.querySelectorAll('[data-wanto-market-widget],#root>*').length,width:innerWidth,height:innerHeight,sourceLink:!!document.querySelector('#wanto-source a'),languagePicker:false,sessionProbe:window.__openternSessionProbe===true,railHint:document.getElementById('ot-native-rail-hint')?.textContent})"
            } else if osiris {
                "({title:document.title,language:document.documentElement.lang,panels:document.querySelectorAll('.maplibregl-canvas').length,width:innerWidth,height:innerHeight,sourceLink:!!document.querySelector('#ot-osiris-source a'),languagePicker:false,sessionProbe:window.__openternSessionProbe===true,railHint:document.getElementById('ot-native-rail-hint')?.textContent})"
            } else {
                "({title:document.title,language:document.documentElement.lang,panels:document.querySelectorAll('#panelsGrid .panel[data-panel]').length,width:innerWidth,height:innerHeight,sourceLink:!!document.querySelector('#ot-source-notice a[download]'),languagePicker:!!document.querySelector('#ot-language'),sessionProbe:window.__openternSessionProbe===true,railHint:document.getElementById('ot-native-rail-hint')?.textContent})"
            };
            view.evaluate_script_with_callback(probe, move |s| {
                let _ = tx.try_send(s);
            })
            .map_err(|e| e.to_string())?;
        }
        while let Ok(text) = rx.try_recv() {
            let parsed = serde_json::from_str::<serde_json::Value>(&text).ok();
            let value = parsed.and_then(|v| {
                if let Some(s) = v.as_str() {
                    serde_json::from_str(s).ok()
                } else {
                    Some(v)
                }
            });
            if let Some(value) = value.filter(|v| {
                v["panels"].as_u64().unwrap_or(0) > 0 && v["title"].as_str().unwrap_or("").contains("wantotrading")
            }) {
                if cycled {
                    if value["sessionProbe"] != true
                        || value["railHint"] != "Chart home"
                        || !osiris && !stock && value["languagePicker"] != true
                        || value["sourceLink"] != true
                    {
                        continue;
                    }
                    if application == "tick-stock-panel"
                        && !navigation.lock().ok().is_some_and(|n| {
                            n.as_ref()
                                .is_some_and(|n: &MarketNavigation| n.symbol.id == "NASDAQ:AAPL")
                        })
                    {
                        continue;
                    }
                    let data = serde_json::json!({"native_child_webview":true,"hidden_test_window":true,"resize_and_visibility":true,"cached_page_preserved":true,"rail_hint_above_webview":true,"dom":value});
                    std::fs::write(report, serde_json::to_vec_pretty(&data).unwrap()).map_err(|e| e.to_string())?;
                    drop(view);
                    drop(runtime);
                    return Ok(());
                }
                view.evaluate_script("window.__openternSessionProbe=true;")
                    .map_err(|e| e.to_string())?;
                if application == "tick-stock-panel" {
                    view.evaluate_script(r#"window.ipc.postMessage(JSON.stringify({action:'open-market-chart',symbol:'NASDAQ:AAPL',interval:'15m',view:'chart'}));"#)
                        .map_err(|e| e.to_string())?;
                }
                view.set_visible(false).map_err(|e| e.to_string())?;
                view.set_bounds(wry::Rect {
                    position: wry::dpi::LogicalPosition::new(0.0, 0.0).into(),
                    size: wry::dpi::LogicalSize::new(1200.0, 700.0).into(),
                })
                .map_err(|e| e.to_string())?;
                view.set_visible(true).map_err(|e| e.to_string())?;
                view.evaluate_script(&rail_hint_script(Some(("Chart home", 0.5))))
                    .map_err(|e| e.to_string())?;
                cycled = true;
            }
        }
    }
    Err("World Monitor native webview did not finish loading".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires explicit owned loopback package sources and isolated cache"]
    fn local_module_download_and_upgrade_from_the_real_ui() {
        let config = std::env::var_os("WANTO_MODULE_QA_CONFIG").expect("explicit isolated QA configuration");
        crate::module_install::configure_qa(std::path::Path::new(&config)).unwrap();
        let mut d = crate::drive::Driver::new("module-install-interaction");
        let symbol = d.app.chart.symbol.id.clone();
        d.app.store.set_value("module-ui-sentinel", "keep").unwrap();
        d.frame(vec![]);
        assert!(d.app.world_monitor.install.is_none());
        assert!(crate::module_install::payload_root("world-monitor").is_none());
        d.app.layout.widget = Some(Widget::WorldMonitor);
        d.frame(vec![]);
        assert!(d.text_rect("Download and open").is_some());
        assert!(d.app.world_monitor.install.is_none());
        let button = d.text_rect("Download and open").unwrap();
        d.click(button.center());
        assert!(d.app.world_monitor.install.is_some());
        let began = Instant::now();
        while d.app.world_monitor.install.is_some() && began.elapsed() < Duration::from_secs(180) {
            d.frame(vec![]);
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(d.app.world_monitor.install.is_none());
        assert!(
            d.app.world_monitor.install_error.is_none(),
            "{:?}",
            d.app.world_monitor.install_error
        );
        let first = crate::module_install::payload_root("world-monitor").unwrap();
        assert!(first.join("runtime/node/node.exe").is_file());
        d.app.layout.widget = Some(Widget::Watchlist);
        d.frame(vec![]);
        d.app.layout.widget = Some(Widget::WorldMonitor);
        d.frame(vec![]);
        assert!(d.app.world_monitor.install.is_none());
        d.app.module_updates.check(&d.ctx);
        let began = Instant::now();
        while d.app.module_updates.checking() && began.elapsed() < Duration::from_secs(10) {
            d.app.module_updates.tick(&d.ctx, false);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(d.app.module_updates.available("world-monitor"));
        assert!(
            !d.app.module_updates.tick(&d.ctx, false),
            "the update notice must not repeat every frame"
        );
        d.app.open_settings(crate::settings::Cat::About);
        d.frame(vec![]);
        let button = d.text_rect("Upgrade module").expect("one explicit upgrade control");
        d.click(button.center());
        assert!(d.app.world_monitor.install.is_some());
        let began = Instant::now();
        while d.app.world_monitor.install.is_some() && began.elapsed() < Duration::from_secs(180) {
            d.frame(vec![]);
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(d.app.world_monitor.install.is_none());
        assert!(
            d.app.world_monitor.install_error.is_none(),
            "{:?}",
            d.app.world_monitor.install_error
        );
        let upgraded = crate::module_install::payload_root("world-monitor").unwrap();
        assert_ne!(first, upgraded);
        assert!(first.join("runtime/node/node.exe").is_file());
        assert!(upgraded.join("runtime/node/node.exe").is_file());
        assert_eq!(d.app.store.value("module-ui-sentinel").as_deref(), Some("keep"));
        assert_eq!(d.app.chart.symbol.id, symbol);
        assert!(!d.app.module_updates.available("world-monitor"));
        assert_eq!(d.app.panics, 0);
    }
    #[test]
    fn research_navigation_is_origin_bound_and_only_opens_public_chart_views() {
        let queue = Mutex::new(None);
        let message = r#"{"action":"open-market-chart","symbol":"NASDAQ:AAPL","interval":"15m","view":"backtest"}"#;
        assert!(!queue_market_navigation(
            &queue,
            message,
            "https://example.test/",
            "http://127.0.0.1:1234"
        ));
        assert!(!queue_market_navigation(
            &queue,
            message,
            "http://127.0.0.1:1234.evil.test/",
            "http://127.0.0.1:1234"
        ));
        assert!(!queue_market_navigation(
            &queue,
            r#"{"action":"trade","symbol":"NASDAQ:AAPL","interval":"15m","view":"chart"}"#,
            "http://127.0.0.1:1234/",
            "http://127.0.0.1:1234"
        ));
        assert!(queue_market_navigation(
            &queue,
            message,
            "http://127.0.0.1:1234/global-research",
            "http://127.0.0.1:1234"
        ));
        let navigation = queue.into_inner().unwrap().unwrap();
        assert!(
            parse_market_navigation(
                r#"{"action":"open-market-chart","symbol":"600519.SH","interval":"1D","view":"backtest"}"#
            )
            .is_none()
        );
        assert_eq!(navigation.symbol.id, "NASDAQ:AAPL");
        assert!(navigation.backtest);
        assert_eq!(navigation.interval, opentern_core::Timeframe::parse("15m").unwrap());
    }
    #[test]
    fn research_chart_handoff_changes_the_chart_and_lab_without_changing_alerts() {
        let mut d = crate::drive::Driver::new("research-chart-handoff");
        let alerts = d.app.alerts.list.len();
        d.app.layout.widget = Some(Widget::TickStock);
        let message = r#"{"action":"open-market-chart","symbol":"NASDAQ:AAPL","interval":"15m","view":"backtest"}"#;
        assert!(queue_market_navigation(
            &d.app.tick_stock.navigation,
            message,
            "http://127.0.0.1:1234/global-research",
            "http://127.0.0.1:1234"
        ));
        d.frame(vec![]);
        assert_eq!(d.app.chart.symbol.id, "NASDAQ:AAPL");
        assert_eq!(d.app.chart.tf, opentern_core::Timeframe::parse("15m").unwrap());
        assert_eq!(d.app.layout.tab, Some(crate::shell::Tab::Lab));
        assert_eq!(d.app.layout.widget, Some(Widget::Watchlist));
        assert_eq!(d.app.alerts.list.len(), alerts);
        assert!(d.app.tick_stock.take_navigation().is_none());
        assert_eq!(d.app.panics, 0);
    }
    #[test]
    fn last_stock_workspace_stays_clickable_in_a_short_window() {
        let mut d = crate::drive::Driver::new("short-stock-rail");
        d.screen = egui::vec2(900.0, 600.0);
        let (_, rect, clip) = d
            .labelled_rects()
            .into_iter()
            .find(|(text, rect, _)| {
                text == crate::icons::ph::GRID_FOUR && rect.center().x > d.screen.x - crate::shell::RAIL_W
            })
            .expect("market heatmap icon must be painted");
        assert!(
            clip.contains(rect.center()),
            "navigation icon must stay inside the visible rail"
        );
        assert!(rect.max.y < d.screen.y - 65.0, "footer controls need their own space");
        d.click(rect.center());
        assert_eq!(d.app.layout.widget, Some(Widget::OpenStock));
        assert_eq!(d.app.panics, 0);
    }
    #[test]
    fn independent_dashboard_panels_keep_their_own_state_and_chart_workspace() {
        let mut d = crate::drive::Driver::new("independent-dashboard-layout");
        let symbol = d.app.chart.symbol.id.clone();
        let alerts = d.app.alerts.list.len();
        let kinds = [
            Dashboard::WorldMonitor,
            Dashboard::Osiris,
            Dashboard::TickStock,
            Dashboard::OpenStock,
        ];
        let mut folders = std::collections::HashSet::new();
        for kind in kinds {
            d.app.layout.widget = Some(kind.widget());
            d.texts();
            for other in kinds {
                assert_eq!(d.app.dashboard(other).rect.is_some(), kind.key() == other.key());
            }
            assert!(folders.insert(d.app.dashboard_folder(kind)));
        }
        assert_eq!(d.app.chart.symbol.id, symbol);
        assert_eq!(d.app.alerts.list.len(), alerts);
        assert_ne!(Dashboard::Osiris.key(), Dashboard::WorldMonitor.key());
        assert_ne!(
            d.app.dashboard_folder(Dashboard::Osiris),
            d.app.dashboard_folder(Dashboard::WorldMonitor)
        );
    }
    #[test]
    fn loopback_ready_record_rejects_remote_hosts_and_malformed_tokens() {
        let ready = |url: &str, token: String| Ready { url: url.into(), token };
        assert!(ready("http://127.0.0.1:12345", "a".repeat(64)).valid());
        for url in [
            "http://127.0.0.1:0",
            "http://127.0.0.1:12345/evil",
            "https://example.test",
            "http://127.0.0.1:12345@evil.test",
        ] {
            assert!(!ready(url, "a".repeat(64)).valid());
        }
        assert!(!ready("http://127.0.0.1:12345", "x".repeat(64)).valid());
    }
    #[test]
    fn dashboard_switch_keeps_chart_and_alerts_and_reserves_full_workspace() {
        let mut d = crate::drive::Driver::new("world-monitor-layout");
        let symbol = d.app.chart.symbol.id.clone();
        let tf = d.app.chart.tf;
        let alerts = d.app.alerts.list.len();
        d.app.layout.widget = Some(Widget::WorldMonitor);
        let texts = d.texts();
        assert!(!texts.iter().any(|t| t == "World Monitor" || t == "Source code"));
        let rect = d.app.world_monitor.rect.unwrap();
        assert!(rect.width() > d.screen.x - 80.0, "{rect:?}");
        assert!(rect.min.y < 2.0, "the dashboard must reclaim the top toolbar: {rect:?}");
        assert_eq!(d.app.chart.symbol.id, symbol);
        assert_eq!(d.app.chart.tf, tf);
        assert_eq!(d.app.alerts.list.len(), alerts);
        assert!(
            d.app.world_monitor.runtime.is_none(),
            "headless layout must not start a server"
        );
        d.click(egui::pos2(d.screen.x - crate::shell::RAIL_W * 0.5, 23.0));
        assert_eq!(d.app.layout.widget, Some(Widget::Watchlist));
        d.frame(vec![]);
        assert!(d.app.world_monitor.rect.is_none());
        assert_eq!(d.app.panics, 0);
    }
    #[test]
    fn switching_away_preserves_the_dashboard_session() {
        let mut monitor = Monitor {
            ready: Some(Ready {
                url: "http://127.0.0.1:12345".into(),
                token: "a".repeat(64),
            }),
            shown: true,
            ..Default::default()
        };
        monitor.hide();
        assert!(monitor.ready.is_some());
        assert!(monitor.shown);
        monitor.reset();
        assert!(monitor.ready.is_none());
        assert!(!monitor.shown);
    }
}

//! UI-side lifecycle of explicit local module installation.
use opentern_core::addons::{self, Catalog, Progress};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) fn supported() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}
#[cfg(windows)]
static WEBVIEW_PRESENT: AtomicBool = AtomicBool::new(false);
pub(crate) fn needs_webview() -> bool {
    #[cfg(windows)]
    {
        if WEBVIEW_PRESENT.load(Ordering::Relaxed) {
            return false;
        }
        static LAST: OnceLock<Mutex<Option<std::time::Instant>>> = OnceLock::new();
        let mut last = LAST
            .get_or_init(|| Mutex::new(None))
            .lock()
            .expect("web component probe");
        if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(5)) {
            return true;
        }
        *last = Some(std::time::Instant::now());
        let present = wry::webview_version().is_ok();
        WEBVIEW_PRESENT.store(present, Ordering::Relaxed);
        !present
    }
    #[cfg(not(windows))]
    {
        false
    }
}
struct Qa {
    catalog: Catalog,
    cache: PathBuf,
    base: String,
    update: Option<Catalog>,
    update_base: Option<String>,
}
static QA: OnceLock<Qa> = OnceLock::new();
static CACHE_ROOT: OnceLock<PathBuf> = OnceLock::new();
pub(crate) fn set_cache_root(workspace: &std::path::Path) {
    let _ = CACHE_ROOT.set(workspace.join("optional-modules"));
}
pub(crate) fn configure_qa(path: &std::path::Path) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        catalog: PathBuf,
        cache: PathBuf,
        base: String,
        #[serde(default)]
        update_catalog: Option<PathBuf>,
        #[serde(default)]
        update_base: Option<String>,
    }
    let input: Input = serde_json::from_slice(&std::fs::read(path).map_err(|_| "Missing QA configuration")?)
        .map_err(|_| "Invalid QA configuration")?;
    if !input
        .base
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|s| s.parse::<u16>().is_ok_and(|n| n > 0))
    {
        return Err("QA downloads require a loopback origin".into());
    }
    let catalog: Catalog = serde_json::from_slice(&std::fs::read(input.catalog).map_err(|_| "Missing QA catalog")?)
        .map_err(|_| "Invalid QA catalog")?;
    catalog.validate()?;
    let update = input
        .update_catalog
        .map(|path| {
            std::fs::read(path)
                .map_err(|_| "Missing update fixture")
                .and_then(|bytes| serde_json::from_slice::<Catalog>(&bytes).map_err(|_| "Invalid update fixture"))
        })
        .transpose()?;
    if let Some(c) = &update {
        c.validate()?;
    }
    if input.update_base.as_ref().is_some_and(|s| {
        !s.strip_prefix("http://127.0.0.1:")
            .is_some_and(|s| s.parse::<u16>().is_ok_and(|n| n > 0))
    }) {
        return Err("QA updates require a loopback origin".into());
    }
    QA.set(Qa {
        catalog,
        cache: input.cache,
        base: input.base,
        update,
        update_base: input.update_base,
    })
    .map_err(|_| "QA configuration is already set".into())
}
fn catalog() -> &'static Catalog {
    if let Some(qa) = QA.get() {
        return &qa.catalog;
    }
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let c: Catalog =
            serde_json::from_str(include_str!("../assets/modules/windows-x64.json")).expect("embedded module catalog");
        c.validate().expect("validated module catalog");
        c
    })
}
fn active() -> &'static Mutex<std::collections::BTreeMap<String, Catalog>> {
    static ACTIVE: OnceLock<Mutex<std::collections::BTreeMap<String, Catalog>>> = OnceLock::new();
    ACTIVE.get_or_init(|| {
        let values = cache()
            .and_then(|p| std::fs::read(p.join("active-catalogs.json")).ok())
            .filter(|b| b.len() < 1024 * 1024)
            .and_then(|b| serde_json::from_slice::<std::collections::BTreeMap<String, Catalog>>(&b).ok())
            .unwrap_or_default();
        Mutex::new(
            values
                .into_iter()
                .filter(|(id, c)| c.validate().is_ok() && c.modules.contains_key(id))
                .collect(),
        )
    })
}
pub(crate) fn selected_catalog(module: &str) -> Catalog {
    active()
        .lock()
        .ok()
        .and_then(|m| m.get(module).cloned())
        .unwrap_or_else(|| catalog().clone())
}
fn activate(module: &str, c: &Catalog) -> Result<(), String> {
    let root = cache().ok_or("Module storage is unavailable")?;
    let mut selected = active().lock().map_err(|_| "Module storage is unavailable")?;
    let mut next = selected.clone();
    next.insert(module.to_owned(), c.clone());
    let file = root.join("active-catalogs.json");
    let pending = root.join("active-catalogs.next.json");
    if [file.as_path(), pending.as_path()].iter().any(|p| p.is_symlink()) {
        return Err("Module storage is unavailable".into());
    }
    std::fs::write(
        &pending,
        serde_json::to_vec_pretty(&next).map_err(|_| "Module storage is unavailable")?,
    )
    .and_then(|_| std::fs::rename(&pending, &file))
    .map_err(|_| "Module storage is unavailable")?;
    *selected = next;
    Ok(())
}
fn cache() -> Option<PathBuf> {
    if let Some(qa) = QA.get() {
        return Some(qa.cache.clone());
    }
    if let Some(cache) = CACHE_ROOT.get() {
        return Some(cache.clone());
    }
    opentern_core::config_dir().map(|dir| dir.join("optional-modules"))
}
pub(crate) fn payload_root(module: &str) -> Option<PathBuf> {
    if !supported() {
        return None;
    }
    let cache = cache()?;
    let c = selected_catalog(module);
    c.ready(&cache, module).then(|| c.root(&cache))
}
pub(crate) fn remaining(module: &str) -> u64 {
    let c = selected_catalog(module);
    cache().map_or_else(
        || c.modules[module].packages.iter().map(|id| c.packages[id].bytes).sum(),
        |cache| c.remaining(&cache, module),
    )
}
pub(crate) fn disk_bytes(module: &str) -> u64 {
    let c = selected_catalog(module);
    let cache = cache();
    c.modules[module]
        .packages
        .iter()
        .filter(|id| cache.as_ref().is_none_or(|cache| !c.installed(cache, id)))
        .map(|id| c.packages[id].unpacked + c.packages[id].bytes)
        .sum()
}
#[derive(Default)]
struct Status {
    progress: Option<Progress>,
    result: Option<Result<(), String>>,
}
pub(crate) struct Job {
    status: Arc<Mutex<Status>>,
    cancel: Arc<AtomicBool>,
}
impl Job {
    pub(crate) fn start(module: &'static str, ctx: egui::Context) -> Self {
        Self::start_catalog(module, selected_catalog(module), ctx)
    }
    pub(crate) fn start_catalog(module: &'static str, catalog: Catalog, ctx: egui::Context) -> Self {
        let status = Arc::new(Mutex::new(Status::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        let update = status.clone();
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let result = cache()
                .ok_or_else(|| "Module storage is unavailable".to_string())
                .and_then(|cache| {
                    addons::install(
                        &catalog,
                        &cache,
                        module,
                        QA.get().and_then(|q| {
                            if catalog.version == q.catalog.version {
                                Some(q.base.as_str())
                            } else {
                                q.update_base.as_deref()
                            }
                        }),
                        &stop,
                        &|p| {
                            if let Ok(mut s) = update.lock() {
                                s.progress = Some(p);
                            }
                            ctx.request_repaint_after(std::time::Duration::from_millis(100));
                        },
                    )
                })
                .and_then(|root| {
                    if let Ok(mut s) = update.lock() {
                        s.progress = Some(Progress {
                            phase: addons::Phase::Installing,
                            done: 0,
                            total: 0,
                        });
                    }
                    ctx.request_repaint();
                    ensure_webview(&root)
                })
                .and_then(|_| activate(module, &catalog));
            if let Ok(mut s) = update.lock() {
                s.result = Some(result);
            }
            ctx.request_repaint();
        });
        Self { status, cancel }
    }
    pub(crate) fn progress(&self) -> Option<Progress> {
        self.status.lock().ok().and_then(|s| s.progress.clone())
    }
    pub(crate) fn finish(&self) -> Option<Result<(), String>> {
        self.status.lock().ok().and_then(|mut s| s.result.take())
    }
    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub(crate) fn ensure_webview(root: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        if wry::webview_version().is_ok() {
            WEBVIEW_PRESENT.store(true, Ordering::Relaxed);
            return Ok(());
        }
        use std::{
            os::windows::process::CommandExt,
            process::{Command, Stdio},
            time::{Duration, Instant},
        };
        let mut child = Command::new(root.join("runtime/webview/MicrosoftEdgeWebview2Setup.exe"))
            .args(["/silent", "/install"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|_| "WebView2 installation failed")?;
        let begin = Instant::now();
        loop {
            if let Some(status) = child.try_wait().map_err(|_| "WebView2 installation failed")? {
                return if status.success() && wry::webview_version().is_ok() {
                    WEBVIEW_PRESENT.store(true, Ordering::Relaxed);
                    Ok(())
                } else {
                    Err("WebView2 installation failed".into())
                };
            }
            if begin.elapsed() > Duration::from_secs(480) {
                return Err("WebView2 installation is still running".into());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = root;
        Err("Automatic module installation requires Windows x64".into())
    }
}

pub(crate) fn error_message(error: &str) -> String {
    use crate::i18n::nt;
    match error {
        "Cancelled" => nt!("Module installation cancelled. Download progress is saved.").into(),
        "Module download has not been published" => {
            nt!("This module download is not published yet. Please try again later.").into()
        }
        "Module storage is unavailable" => nt!("Couldn't save the module. Check free disk space and try again.").into(),
        "WebView2 installation failed" | "WebView2 installation is still running" => {
            nt!("The system web component could not finish installing. Connect to the internet and try again.").into()
        }
        _ => nt!("Couldn't install this module. Check your network and try again.").into(),
    }
}

/// A QA-only command accepts an explicit isolated cache and loopback source.
/// It does not set a server address or change normal desktop configuration.
#[cfg(windows)]
pub(crate) fn verify(args: &[String]) -> Result<(), String> {
    if args.len() != 7 {
        return Err("Expected catalog, loopback URL, private cache, module and report".into());
    }
    let c: Catalog = serde_json::from_slice(&std::fs::read(&args[2]).map_err(|_| "Missing QA catalog")?)
        .map_err(|_| "Invalid QA catalog")?;
    let cache = PathBuf::from(&args[4]);
    let root = addons::install(&c, &cache, &args[5], Some(&args[3]), &AtomicBool::new(false), &|_| {})?;
    ensure_webview(&root)?;
    let data = serde_json::json!({"ok":true,"module":args[5],"root":root,"remaining":c.remaining(&cache,&args[5])});
    std::fs::write(
        &args[6],
        serde_json::to_vec_pretty(&data).map_err(|_| "Invalid QA report")?,
    )
    .map_err(|_| "Could not save QA report".into())
}

pub(crate) struct Updates {
    pub latest: Catalog,
    pub error: bool,
    rx: Option<std::sync::mpsc::Receiver<Result<Option<Catalog>, String>>>,
    checked: Option<std::time::Instant>,
    notified: Option<String>,
    scanned: Option<std::time::Instant>,
    installed: bool,
    available: std::collections::BTreeSet<String>,
}
impl Default for Updates {
    fn default() -> Self {
        Self {
            latest: catalog().clone(),
            error: false,
            rx: None,
            checked: None,
            notified: None,
            scanned: None,
            installed: false,
            available: Default::default(),
        }
    }
}
impl Updates {
    pub(crate) fn checking(&self) -> bool {
        self.rx.is_some()
    }
    pub(crate) fn available(&self, module: &str) -> bool {
        self.available.contains(module)
    }
    pub(crate) fn invalidate(&mut self) {
        self.scanned = None;
        self.available.clear();
    }
    fn scan(&mut self) {
        self.scanned = Some(std::time::Instant::now());
        self.installed = false;
        self.available.clear();
        if let Some(cache) = cache() {
            for id in catalog().modules.keys() {
                let c = selected_catalog(id);
                if c.ready(&cache, id) {
                    self.installed = true;
                    if self.latest.modules.contains_key(id) && self.latest.newer_than(&c) {
                        self.available.insert(id.clone());
                    }
                }
            }
        }
    }
    pub(crate) fn check(&mut self, ctx: &egui::Context) {
        if self.rx.is_some() || !supported() {
            return;
        }
        self.error = false;
        self.checked = Some(std::time::Instant::now());
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(qa) = QA.get() {
            let _ = tx.send(Ok(qa.update.clone()));
            self.rx = Some(rx);
            return;
        }
        let current = self.latest.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(addons::check_latest(&current));
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }
    pub(crate) fn tick(&mut self, ctx: &egui::Context, enabled: bool) -> bool {
        if let Some(rx) = &self.rx
            && let Ok(result) = rx.try_recv()
        {
            self.rx = None;
            match result {
                Ok(Some(c)) => self.latest = c,
                Ok(None) => {}
                Err(_) => self.error = true,
            }
            self.invalidate();
        }
        if self
            .scanned
            .is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(30))
        {
            self.scan();
        }
        if enabled
            && self.installed
            && QA.get().is_none()
            && self
                .checked
                .is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(43200))
        {
            self.check(ctx);
        }
        let available = !self.available.is_empty();
        if available && self.notified.as_deref() != Some(&self.latest.version) {
            self.notified = Some(self.latest.version.clone());
            return true;
        }
        false
    }
}

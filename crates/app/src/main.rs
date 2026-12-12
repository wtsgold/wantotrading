#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// A shortcut label with the platform's command key: `shortcut!("K")` is
/// "Ctrl K" on Linux and Windows and "Cmd K" on macOS.
#[cfg(target_os = "macos")]
#[allow(unused_macros)]
macro_rules! shortcut {
    ($k:literal) => {
        concat!("Cmd ", $k)
    };
}
#[cfg(not(target_os = "macos"))]
#[allow(unused_macros)]
macro_rules! shortcut {
    ($k:literal) => {
        concat!("Ctrl ", $k)
    };
}

use crate::i18n::tr;
mod account;
mod alerts;
mod app;
mod browser_worker;
mod bundled;
mod chart;
mod claude;
mod daemon;
mod diag;
mod dialogs;
mod dom;
mod drawbar;
mod editor;
mod favbar;
mod feeds;
mod format;
mod i18n;
mod icons;
mod indices;
mod keys;
mod lab;
mod layouts;
mod logos;
mod logos_bundled;
mod market_scan;
mod module_install;
mod motion;
mod multi;
mod notes;
mod objects;
mod onboarding;
mod overview;
mod paper;
mod pine_host;
mod popups;
mod pywatch;
mod screener;
mod scripting;
mod seasonal;
mod settings;
mod shell;
mod side;
mod snapshot;
mod sources;
mod strategy;
mod theme;
mod timezones;
mod transfer;
mod updater;
mod watcher;
mod watchlists;
mod whatsnew;
mod widgets;
#[cfg(windows)]
mod windows_icon;
mod world_monitor;

use opentern_core::Store;
use std::path::PathBuf;

const HELP: &str = "\
wantotrading — a fast, local-first market analysis terminal

USAGE:
    wantotrading [OPTIONS]

OPTIONS:
    --data-dir <PATH>   Use a different workspace folder
    --demo              Made-up prices, no network: for trying things out
                        (in its own workspace unless --data-dir is given)
    --daemon            Watch alerts with no window (started by wantotrading
                        when it closes, or at login)
    --licenses          Print the licenses of the libraries, fonts and icons it includes
    -V, --version       Print version
    -h, --help          Print this help
";

/// Everything bundled and its license (scripts/third-party-licenses.py).
const LICENSES: &str = include_str!("../../../THIRD-PARTY-LICENSES.txt");

fn main() -> eframe::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--browser-worker") {
        let dir = std::env::args()
            .nth(2)
            .ok_or_else(|| "Missing browser account workspace".to_string());
        if let Err(error) = dir.and_then(|d| browser_worker::run(std::path::Path::new(&d))) {
            eprintln!("Browser worker: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--market-data-worker") {
        let result = std::env::args()
            .nth(2)
            .ok_or_else(|| "Missing market cache folder".to_string())
            .and_then(|dir| opentern_data::research::run_stdio(std::path::Path::new(&dir)).map_err(|e| e.to_string()));
        if let Err(error) = result {
            eprintln!("Market data worker: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    #[cfg(windows)]
    {
        // Set the shell identity before creating any windows or starting threads.
        windows_icon::initialize().unwrap_or_else(|e| {
            eprintln!("opentern: Windows startup: {e}");
            std::process::exit(1);
        });
        if std::env::args().nth(1).as_deref() == Some("--verify-package") {
            let result = std::env::args()
                .nth(2)
                .ok_or_else(|| "--verify-package needs a report path".to_string())
                .and_then(|path| windows_icon::verify_package(std::path::Path::new(&path)));
            if let Err(e) = result {
                eprintln!("opentern: package verification: {e}");
                std::process::exit(1);
            }
            return Ok(());
        }
        if std::env::args().nth(1).as_deref() == Some("--verify-module-install") {
            if let Err(error) = module_install::verify(&std::env::args().collect::<Vec<_>>()) {
                eprintln!("Module verification: {error}");
                std::process::exit(1);
            }
            return Ok(());
        }
        if std::env::args().nth(1).as_deref() == Some("--verify-world-monitor") {
            let folder = std::env::args().nth(2).expect("World Monitor installation folder");
            let report = std::env::args().nth(3).expect("report path");
            if let Err(e) = world_monitor::verify_native(std::path::Path::new(&folder), std::path::Path::new(&report)) {
                eprintln!("opentern: World Monitor verification: {e}");
                std::process::exit(1);
            }
            return Ok(());
        }
        if std::env::args().nth(1).as_deref() == Some("--verify-bundled-dashboard") {
            let args: Vec<_> = std::env::args().collect();
            let result = (|| -> Result<(), String> {
                let folder = args
                    .get(2)
                    .filter(|s| {
                        matches!(
                            s.as_str(),
                            "world-monitor" | "osiris" | "tick-stock-panel" | "openstock"
                        )
                    })
                    .ok_or("Unknown bundled dashboard")?;
                let data = args.get(3).ok_or("Missing isolated verification workspace")?;
                let report = args.get(4).ok_or("Missing verification report")?;
                let folder = bundled::dashboard(std::path::Path::new(data), folder, None)
                    .ok_or("Incomplete integrated bundle")?;
                world_monitor::verify_native(&folder, std::path::Path::new(report))
            })();
            if let Err(error) = result {
                eprintln!("Bundle verification: {error}");
                std::process::exit(1);
            }
            return Ok(());
        }
    }
    #[cfg(windows)]
    if std::env::args().len() > 1 {
        attach_console();
    }
    // Windows Firewall's rule, run as administrator by Settings → Export and
    // import. Nothing else happens in this run.
    if std::env::args().nth(1).as_deref() == Some("--allow-firewall") {
        let done = std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| opentern_core::handoff::firewall::allow(&exe));
        std::process::exit(if done.is_ok() { 0 } else { 1 });
    }
    let mut args = std::env::args().skip(1);
    let mut data_dir: Option<PathBuf> = None;
    let mut demo = std::env::var_os("OPENTERN_DEMO").is_some();
    let mut daemon = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                print_quietly(HELP);
                return Ok(());
            }
            "--licenses" => {
                print_quietly(LICENSES);
                return Ok(());
            }
            "-V" | "--version" => {
                println!("wantotrading {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--data-dir" => data_dir = args.next().map(PathBuf::from),
            "--module-qa" => {
                let result = args
                    .next()
                    .ok_or_else(|| "Missing module QA configuration".to_string())
                    .and_then(|p| module_install::configure_qa(std::path::Path::new(&p)));
                if let Err(error) = result {
                    eprintln!("Module QA: {error}");
                    std::process::exit(2);
                }
            }
            "--demo" => demo = true,
            "--daemon" => daemon = true,
            other => {
                eprintln!("opentern: unknown option {other} (try --help)");
                std::process::exit(2);
            }
        }
    }

    // A custom workspace keeps its window and UI state with it, so a test
    // instance never touches the real app's saved state.
    // Demo mode gets a workspace of its own, so made-up prices never mix
    // with the real one's cache.
    if demo && data_dir.is_none() {
        let real = opentern_core::data_dir();
        data_dir = Some(real.with_file_name(format!(
            "{}-demo",
            real.file_name().and_then(|n| n.to_str()).unwrap_or("opentern")
        )));
    }
    let separate = data_dir.is_some();
    let dir = data_dir.unwrap_or_else(opentern_core::data_dir);
    module_install::set_cache_root(&dir);
    let dir = if daemon { dir } else { account::startup_dir(&dir) };
    diag::init(&dir);
    if daemon {
        std::process::exit(daemon::run(dir, demo));
    }
    // An import waiting from the last run goes in before the workspace opens.
    if opentern_core::transfer::pending(&dir) {
        daemon::apply_pending_import(&dir);
    }
    let store = match Store::open(&dir) {
        Ok(s) => s,
        Err(e) => fatal(&format!(
            "Couldn't open your wantotrading workspace in {}:\n{e}\n\nNothing in it has been changed.{}",
            dir.display(),
            if dir.join("backups").is_dir() {
                format!(
                    "\n\nThe last week's backups are in {}. To start from one, move opentern.db out of the \
                     workspace folder, open wantotrading, then Settings → Export and import → From a file.",
                    dir.join("backups").display()
                )
            } else {
                String::new()
            }
        )),
    };
    // The day's backup of the workspace, off the UI thread (a database
    // that goes bad, or a change regretted, can be undone from it).
    if !demo && !app::headless() {
        let dir = dir.clone();
        std::thread::spawn(move || {
            if let Err(e) = opentern_core::transfer::daily_backup(&dir) {
                diag::note("Daily backup failed", &e.to_string());
            }
        });
    }
    // If a renderer fails to start and we retry with another, the first
    // attempt may already have taken the store; reopen it from disk then.
    let slot = std::rc::Rc::new(std::cell::RefCell::new(Some(store)));

    // The window icon (made by scripts/make-icons.py).
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-512.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_title("wantotrading")
            .with_app_id("opentern")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1000.0, 640.0]),
        multisampling: 0,
        // Don't block in eglSwapBuffers waiting for vblank: on Wayland a hidden
        // window (another workspace) never gets frame callbacks, so a vsync'd
        // swap can hang the UI thread until the compositor says "not
        // responding". The app paces its own frames instead (see App::ui).
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: false,
            ..Default::default()
        },
        centered: true,
        persist_window: true,
        persistence_path: separate.then(|| dir.clone()),
        ..Default::default()
    };
    let run = |options: eframe::NativeOptions| {
        let slot = slot.clone();
        let dir = dir.clone();
        eframe::run_native(
            "opentern",
            options,
            Box::new(move |cc| {
                #[cfg(windows)]
                if let Some(window) = cc.winit_window()
                    && let Err(error) = windows_icon::install(window)
                {
                    diag::note("WINDOW ICON", &error.to_string());
                }
                let store = match slot.borrow_mut().take() {
                    Some(s) => s,
                    None => Store::open(&dir)?,
                };
                Ok(Box::new(app::App::new(cc, store, demo)))
            }),
        )
    };
    let result = run_with_fallback(options, run);
    if let Err(e) = &result {
        fatal(&format!(
            "wantotrading couldn't open its window:\n{e}\n\nThis usually means the graphics driver is missing or out of date."
        ));
    }
    result
}

/// Starts the UI. On Windows, OpenGL comes first (lightest), and if it can't
/// start (no usable driver: VMs, remote desktop, some older machines) we
/// retry with Direct3D 12, which always has a software fallback.
/// `OPENTERN_RENDERER=glow|wgpu` forces one.
#[cfg(windows)]
fn run_with_fallback(
    options: eframe::NativeOptions,
    run: impl Fn(eframe::NativeOptions) -> eframe::Result<()>,
) -> eframe::Result<()> {
    use eframe::Renderer;
    let wgpu_options = |mut o: eframe::NativeOptions| {
        o.renderer = Renderer::Wgpu;
        o.wgpu_options.surface.present_mode = eframe::wgpu::PresentMode::AutoNoVsync;
        o
    };
    match std::env::var("OPENTERN_RENDERER").ok().as_deref() {
        Some("wgpu") => return run(wgpu_options(options)),
        Some("glow") => {
            let mut o = options;
            o.renderer = Renderer::Glow;
            return run(o);
        }
        _ => {}
    }
    let mut glow = options.clone();
    glow.renderer = Renderer::Glow;
    match run(glow) {
        Ok(()) => Ok(()),
        Err(e) => {
            diag::note(
                "RENDERER",
                &format!("OpenGL failed to start ({e}); retrying with Direct3D"),
            );
            run(wgpu_options(options))
        }
    }
}

#[cfg(not(windows))]
fn run_with_fallback(
    options: eframe::NativeOptions,
    run: impl Fn(eframe::NativeOptions) -> eframe::Result<()>,
) -> eframe::Result<()> {
    run(options)
}

/// Prints to stdout, ignoring a closed pipe (`opentern --help | head`).
fn print_quietly(text: &str) {
    use std::io::Write;
    let _ = std::io::stdout().lock().write_all(text.as_bytes());
}

/// Reports an error that stops wantotrading from starting, in a dialog as well
/// as on stderr (a Windows app has no console to print to), then exits.
fn fatal(msg: &str) -> ! {
    diag::note("COULDN'T START", msg);
    if !app::headless() {
        let log = diag::log_path()
            .map(|p| format!("\n\nDetails are in {}", p.display()))
            .unwrap_or_default();
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(tr("wantotrading couldn't start"))
            .set_description(format!("{msg}{log}"))
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }
    std::process::exit(1);
}

/// A Windows GUI app has no console, so `opentern --version` from a terminal
/// would print nothing. Attach to the terminal it was started from, if any.
#[cfg(windows)]
fn attach_console() {
    // SAFETY: plain Win32 call with no pointers; failing (no parent console)
    // is harmless.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}

#[cfg(test)]
mod drive;

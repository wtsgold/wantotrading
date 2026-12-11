#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn server_url(value: &str) -> Result<String, String> {
    if value.len() > 2048 {
        return Err("网站地址过长".into());
    }
    let mut url = url::Url::parse(value.trim()).map_err(|_| "请输入完整的站点网址".to_string())?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !(url.scheme() == "https" || url.scheme() == "http" && local)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err("请输入 HTTPS 站点首页地址；本机预览可使用 localhost".into());
    }
    url.set_fragment(Some("charts"));
    Ok(url.into())
}

#[cfg(windows)]
mod desktop {
    use std::{
        path::PathBuf,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };
    use winit::{
        application::ApplicationHandler,
        event::{ElementState, WindowEvent},
        event_loop::{ActiveEventLoop, EventLoop},
        keyboard::{Key, NamedKey},
        platform::windows::{IconExtWindows, WindowExtWindows},
        window::{Icon, Window, WindowId},
    };

    const SETUP: &str = include_str!("setup.html");
    #[derive(Debug)]
    enum Event {
        Connect(String),
        Report(serde_json::Value),
    }
    struct Client {
        window: Option<Window>,
        view: Option<wry::WebView>,
        context: wry::WebContext,
        proxy: winit::event_loop::EventLoopProxy<Event>,
        setup: Arc<AtomicBool>,
        folder: PathBuf,
        url: Option<String>,
        report: Option<PathBuf>,
        nonce: String,
    }
    impl Client {
        fn settings(&mut self) {
            self.setup.store(true, Ordering::Relaxed);
            if let Some(view) = &self.view {
                let _ = view.load_html(&SETUP.replace("__WANTO_NONCE__", &self.nonce));
            }
        }
    }
    impl ApplicationHandler<Event> for Client {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            let small = Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(32, 32))).expect("small icon");
            let window = event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("wantotrading")
                        .with_visible(self.report.is_none())
                        .with_inner_size(winit::dpi::LogicalSize::new(1380.0, 900.0))
                        .with_window_icon(Some(small)),
                )
                .expect("online window");
            window.set_taskbar_icon(Some(
                Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(256, 256))).expect("taskbar icon"),
            ));
            let setup = self.setup.clone();
            let proxy = self.proxy.clone();
            let qa = self.report.is_some();
            let nonce = self.nonce.clone();
            let mut builder = wry::WebViewBuilder::new_with_web_context(&mut self.context)
                .with_background_color((9, 13, 18, 255))
                .with_ipc_handler(move |request| {
                    if request.body().len() > 4096 {
                        return;
                    }
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(request.body()) {
                        if setup.load(Ordering::Relaxed)
                            && request.uri() == "about:blank"
                            && value["nonce"].as_str() == Some(nonce.as_str())
                            && value["kind"] == "connect"
                        {
                            if let Some(url) = value["url"].as_str() {
                                let _ = proxy.send_event(Event::Connect(url.into()));
                            }
                        } else if qa && value["kind"] == "qa" {
                            let _ = proxy.send_event(Event::Report(value));
                        }
                    }
                });
            if qa {
                let target = serde_json::to_string(&self.url).unwrap();
                builder = builder.with_initialization_script(format!("if(location.href==='about:blank')addEventListener('DOMContentLoaded',()=>{{document.querySelector('input').value=new URL({target}).origin;document.querySelector('form').requestSubmit();}});const q=setInterval(()=>{{if(document.querySelector('.terminal-canvas')&&document.querySelectorAll('.pc-rail-target').length>0){{clearInterval(q);window.ipc.postMessage(JSON.stringify({{kind:'qa',title:document.title,chart:true,desktopShell:true,optionalFrames:document.querySelectorAll('iframe').length}}));}}}},200);"));
            }
            if let Some(url) = &self.url
                && !qa
            {
                self.setup.store(false, Ordering::Relaxed);
                builder = builder.with_url(url);
            } else {
                builder = builder.with_html(SETUP.replace("__WANTO_NONCE__", &self.nonce));
            }
            match builder.build(&window) {
                Ok(view) => {
                    self.view = Some(view);
                    self.window = Some(window);
                }
                Err(error) => {
                    eprintln!("WebView2 is required: {error}");
                    event_loop.exit();
                }
            }
        }
        fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
            match event {
                Event::Connect(input) => match super::server_url(&input) {
                    Ok(url) => {
                        if let Some(view) = &self.view {
                            let mut stored = url::Url::parse(&url).unwrap();
                            stored.set_fragment(None);
                            if let Err(error) = std::fs::write(
                                self.folder.join("server.json"),
                                serde_json::to_vec_pretty(&serde_json::json!({"url":stored.as_str()})).unwrap(),
                            ) {
                                eprintln!("Cannot save server setting: {error}");
                                return;
                            }
                            self.setup.store(false, Ordering::Relaxed);
                            self.url = Some(url.clone());
                            let _ = view.load_url(&url);
                        }
                    }
                    Err(message) => {
                        if let Some(view) = &self.view {
                            let _ = view.evaluate_script(&format!(
                                "document.querySelector('#error').textContent={}",
                                serde_json::to_string(&message).unwrap()
                            ));
                        }
                    }
                },
                Event::Report(mut value) => {
                    if let Some(path) = &self.report {
                        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                        if let Some(window) = &self.window
                            && let Ok(handle) = window.window_handle()
                            && let RawWindowHandle::Win32(handle) = handle.as_raw()
                        {
                            use windows_sys::Win32::UI::WindowsAndMessaging::{
                                ICON_BIG, ICON_SMALL, SendMessageW, WM_GETICON,
                            };
                            let hwnd = handle.hwnd.get() as *mut std::ffi::c_void;
                            // SAFETY: only query this process's live QA window.
                            let icons = unsafe {
                                SendMessageW(hwnd, WM_GETICON, ICON_BIG as usize, 0) != 0
                                    && SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) != 0
                            };
                            value["native_icons"] = icons.into();
                        }
                        value["native_window"] = true.into();
                        value["uses_system_webview"] = true.into();
                        value["connected_via_setup"] = self.folder.join("server.json").is_file().into();
                        let _ = std::fs::write(path, serde_json::to_vec_pretty(&value).unwrap());
                    }
                    event_loop.exit();
                }
            }
        }
        fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            match event {
                WindowEvent::CloseRequested => event_loop.exit(),
                WindowEvent::Resized(size) => {
                    if let Some(view) = &self.view {
                        let _ = view.set_bounds(wry::Rect {
                            position: wry::dpi::PhysicalPosition::new(0, 0).into(),
                            size: wry::dpi::PhysicalSize::new(size.width, size.height).into(),
                        });
                    }
                }
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed && event.logical_key == Key::Named(NamedKey::F10) =>
                {
                    self.settings()
                }
                _ => {}
            }
        }
    }
    pub fn run() -> Result<(), String> {
        let args: Vec<String> = std::env::args().collect();
        let qa = args.get(1).is_some_and(|s| s == "--verify-client");
        let folder = if qa {
            PathBuf::from(args.get(2).ok_or("QA folder required")?)
        } else {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Windows profile unavailable")?)
                .join("wantotrading-online")
        };
        if qa && folder.exists() {
            return Err("Use a fresh, isolated QA profile".into());
        }
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let report = if qa {
            Some(PathBuf::from(args.get(3).ok_or("QA report required")?))
        } else {
            None
        };
        let url = if qa {
            Some(super::server_url(args.get(4).ok_or("QA server required")?)?)
        } else {
            std::fs::read(folder.join("server.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| v["url"].as_str().and_then(|s| super::server_url(s).ok()))
        };
        let id: Vec<u16> = "Wantotrading.Online".encode_utf16().chain(Some(0)).collect();
        // SAFETY: valid NUL-terminated UTF-16 buffer remains live for the call.
        unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
        let event_loop = EventLoop::<Event>::with_user_event()
            .build()
            .map_err(|e| e.to_string())?;
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(|e| e.to_string())?;
        let nonce = random.iter().map(|v| format!("{v:02x}")).collect();
        let mut client = Client {
            nonce,
            window: None,
            view: None,
            context: wry::WebContext::new(Some(folder.join("browser"))),
            proxy: event_loop.create_proxy(),
            setup: Arc::new(AtomicBool::new(true)),
            folder,
            url,
            report,
        };
        event_loop.run_app(&mut client).map_err(|e| e.to_string())
    }
}

fn main() {
    #[cfg(windows)]
    if let Err(error) = desktop::run() {
        eprintln!("wantotrading: {error}");
        std::process::exit(1);
    }
    #[cfg(not(windows))]
    {
        let _ = server_url("https://example.com/");
        println!("Use the wantotrading website in your browser.");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_explicit_secure_site_roots_and_loopback_previews_are_accepted() {
        assert_eq!(
            super::server_url("https://example.com/").unwrap(),
            "https://example.com/#charts"
        );
        assert!(super::server_url("http://127.0.0.1:8787").is_ok());
        for value in [
            "javascript:alert(1)",
            "file:///C:/private",
            "http://example.com",
            "https://user:secret@example.com",
            "https://example.com/?token=secret",
            "https://example.com/path",
            "https://example.com/#login",
        ] {
            assert!(super::server_url(value).is_err(), "{value}");
        }
    }
}

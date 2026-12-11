//! Windows keeps the title-bar (ICON_SMALL) and taskbar (ICON_BIG) icons separate.
//! egui's viewport icon only sets the former; keep the latter alive in winit too.

use winit::{
    platform::windows::{IconExtWindows, WindowExtWindows},
    window::{BadIcon, Icon, Window},
};

pub const APP_ID: &str = include_str!("../../../packaging/windows/app-id.txt");

pub fn initialize() -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    let id: Vec<u16> = APP_ID.trim().encode_utf16().chain(Some(0)).collect();
    // SAFETY: a valid, NUL-terminated UTF-16 string lives through this call.
    let result = unsafe { SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
    if result < 0 {
        return Err(format!("setting application identity failed ({result:#x})"));
    }
    // Optional machine-local launch settings replace an intermediary cmd.exe
    // shortcut. They are never included in distributable packages.
    let path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("opentern-runtime.json");
    match std::fs::read(&path) {
        Ok(bytes) => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Runtime {
                python: Option<std::path::PathBuf>,
                temp_dir: Option<std::path::PathBuf>,
            }
            let config: Runtime = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            if let Some(python) = config.python {
                if !python.is_absolute() || !python.is_file() {
                    return Err("configured Python executable is missing".into());
                }
                // SAFETY: main calls initialize before creating threads or UI.
                unsafe { std::env::set_var("OPENTERN_PYTHON", python) };
            }
            if let Some(temp) = config.temp_dir {
                if !temp.is_absolute() {
                    return Err("temporary directory must be absolute".into());
                }
                std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
                // SAFETY: main calls initialize before creating threads or UI.
                unsafe {
                    std::env::set_var("TEMP", &temp);
                    std::env::set_var("TMP", &temp);
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    if std::env::var_os("OPENTERN_PYTHON").is_none()
        && let Some(python) = crate::bundled::python()
    {
        // Called before threads start; the path is resolved relative to the
        // extracted public bundle, not to the machine that built it.
        unsafe { std::env::set_var("OPENTERN_PYTHON", python) };
    }
    if std::env::var_os("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER").is_none()
        && let Some(folder) = crate::bundled::webview()
    {
        unsafe { std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", folder) };
    }
    Ok(())
}

/// Exercise the packaged executable without opening a workspace or any network.
#[allow(deprecated)] // A hidden window needs no application event-loop runner.
pub fn verify_package(report: &std::path::Path) -> Result<(), String> {
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::{
            Shell::GetCurrentProcessExplicitAppUserModelID,
            WindowsAndMessaging::{ICON_BIG, ICON_SMALL, SendMessageW, WM_GETICON},
        },
    };
    use winit::{
        event_loop::EventLoop,
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
    };
    let mut current_id = std::ptr::null_mut();
    // SAFETY: Windows initializes the output pointer; it is freed below.
    let hr = unsafe { GetCurrentProcessExplicitAppUserModelID(&mut current_id) };
    if hr < 0 || current_id.is_null() {
        return Err("application identity is missing".into());
    }
    let expected: Vec<u16> = APP_ID.trim().encode_utf16().chain(Some(0)).collect();
    // SAFETY: the successful API result is a NUL-terminated allocated string.
    let matches = unsafe {
        let mut length = 0;
        while *current_id.add(length) != 0 {
            length += 1;
        }
        let matches = std::slice::from_raw_parts(current_id, length + 1) == expected;
        CoTaskMemFree(current_id.cast());
        matches
    };
    if !matches {
        return Err("application identity differs from the package".into());
    }
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let small = Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(32, 32))).map_err(|e| e.to_string())?;
    let window = event_loop
        .create_window(
            Window::default_attributes()
                .with_visible(false)
                .with_window_icon(Some(small)),
        )
        .map_err(|e| e.to_string())?;
    install(&window).map_err(|e| e.to_string())?;
    let RawWindowHandle::Win32(handle) = window.window_handle().map_err(|e| e.to_string())?.as_raw() else {
        return Err("expected a Windows window".into());
    };
    let hwnd = handle.hwnd.get() as *mut std::ffi::c_void;
    // SAFETY: query only this process's live hidden window.
    let icons = unsafe {
        SendMessageW(hwnd, WM_GETICON, ICON_BIG as usize, 0) != 0
            && SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) != 0
    };
    if !icons {
        return Err("title-bar or taskbar icon is missing".into());
    }
    let result = serde_json::json!({
        "app_id": APP_ID.trim(), "version": env!("CARGO_PKG_VERSION"),
        "titlebar_icon": true, "taskbar_icon": true,
    });
    std::fs::write(report, serde_json::to_vec_pretty(&result).unwrap()).map_err(|e| e.to_string())
}

pub fn install(window: &Window) -> Result<(), BadIcon> {
    // Resource 1 is assets/opentern.ico, embedded by build.rs. Use its large
    // image rather than scaling the title-bar icon for the taskbar / Alt+Tab.
    let icon = Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(256, 256)))?;
    window.set_taskbar_icon(Some(icon));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ICON_BIG, ICON_SMALL, SendMessageW, WM_GETICON};
    use winit::{
        event_loop::EventLoop,
        platform::windows::EventLoopBuilderExtWindows,
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
    };

    #[test]
    #[allow(deprecated)] // A hidden window suffices; no event-loop runner or user workspace.
    fn taskbar_icon_is_set_without_replacing_titlebar_icon() {
        let event_loop = EventLoop::builder().with_any_thread(true).build().unwrap();
        let small = Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(32, 32))).unwrap();
        let window = event_loop
            .create_window(
                Window::default_attributes()
                    .with_visible(false)
                    .with_window_icon(Some(small)),
            )
            .unwrap();
        let RawWindowHandle::Win32(handle) = window.window_handle().unwrap().as_raw() else {
            panic!("expected a Windows window");
        };
        let hwnd = handle.hwnd.get() as *mut std::ffi::c_void;
        // Query only this test's own hidden window. Reading both slots catches
        // the original bug: a valid title-bar icon with an empty taskbar slot.
        let before = unsafe { SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) };
        assert_ne!(before, 0);
        assert_eq!(unsafe { SendMessageW(hwnd, WM_GETICON, ICON_BIG as usize, 0) }, 0);
        install(&window).unwrap();
        assert_ne!(unsafe { SendMessageW(hwnd, WM_GETICON, ICON_BIG as usize, 0) }, 0);
        assert_eq!(
            unsafe { SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) },
            before
        );
    }
}

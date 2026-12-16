//! Windows integration: start with Windows (HKCU Run key), one running instance, the
//! system accent colour. Everything here is per-user and needs no admin rights.

use eframe::egui::Color32;

/// Command-line flag used by the log-on entry: start hidden in the tray.
pub const BACKGROUND_FLAG: &str = "--background";

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE};
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_VALUE: &str = "Cosmos 7.1";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn command_line() -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        Some(format!("\"{}\" {}", exe.display(), BACKGROUND_FLAG))
    }

    /// True if the log-on entry exists and points at this executable.
    pub fn start_with_windows_enabled() -> bool {
        let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY) else { return false };
        match (key.get_value::<String, _>(RUN_VALUE), command_line()) {
            (Ok(v), Some(want)) => v.eq_ignore_ascii_case(&want),
            _ => false,
        }
    }

    /// Add or remove the per-user log-on entry. The entry starts Cosmos hidden in the tray.
    pub fn set_start_with_windows(on: bool) -> Result<(), String> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
        if on {
            let cmd = command_line().ok_or("cannot find Cosmos's own path")?;
            key.set_value(RUN_VALUE, &cmd).map_err(|e| e.to_string())
        } else {
            match key.delete_value(RUN_VALUE) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
    }

    /// Windows accent colour in the shade Windows 11 uses on dark backgrounds
    /// (AccentPalette entry "Light 2"), if available.
    pub fn accent_color() -> Option<Color32> {
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent").ok()?;
        let v = key.get_raw_value("AccentPalette").ok()?;
        let b = v.bytes;
        (b.len() >= 8).then(|| Color32::from_rgb(b[4], b[5], b[6]))
    }

    /// Owns the single-instance mutex for the life of the process.
    pub struct Instance {
        _mutex: HANDLE,
        show_event: HANDLE,
    }
    // The handles are only used through thread-safe Win32 calls.
    unsafe impl Send for Instance {}
    unsafe impl Sync for Instance {}

    const MUTEX: &str = "Local\\CosmosAudio.SingleInstance";
    const SHOW_EVENT: &str = "Local\\CosmosAudio.Show";

    /// Become the only running Cosmos. If one is already running, ask it to show its
    /// window and return None (the caller should exit).
    pub fn claim() -> Option<Instance> {
        unsafe {
            let mutex = CreateMutexW(std::ptr::null(), 0, wide(MUTEX).as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let ev = OpenEventW(EVENT_MODIFY_STATE, 0, wide(SHOW_EVENT).as_ptr());
                if !ev.is_null() {
                    SetEvent(ev);
                }
                return None;
            }
            let show_event = CreateEventW(std::ptr::null(), 0, 0, wide(SHOW_EVENT).as_ptr());
            Some(Instance { _mutex: mutex, show_event })
        }
    }

    impl Instance {
        /// Call `on_show` whenever another launch asks this instance to show itself.
        pub fn watch(self: Arc<Self>, flag: Arc<AtomicBool>, on_show: impl Fn() + Send + 'static) {
            if self.show_event.is_null() {
                return;
            }
            std::thread::spawn(move || loop {
                let r = unsafe { WaitForSingleObject(self.show_event, INFINITE) };
                if r != WAIT_OBJECT_0 {
                    break;
                }
                flag.store(true, Ordering::SeqCst);
                on_show();
            });
        }
    }
}

/// Give the window the multi-size icon embedded in the exe (build.rs), so Windows picks the
/// right image for the title bar, Alt+Tab and the taskbar.
#[cfg(windows)]
pub fn set_window_icons(hwnd: isize) {
    #[cfg(cosmos_icon_res)]
    unsafe {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON, SM_CXSMICON, WM_SETICON};
        let module = GetModuleHandleW(std::ptr::null());
        for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let n = GetSystemMetrics(metric);
            let icon = LoadImageW(module, 1usize as *const u16, IMAGE_ICON, n, n, LR_DEFAULTCOLOR);
            if !icon.is_null() {
                SendMessageW(hwnd as _, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
    #[cfg(not(cosmos_icon_res))]
    let _ = hwnd;
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    pub fn start_with_windows_enabled() -> bool {
        false
    }
    pub fn set_start_with_windows(_on: bool) -> Result<(), String> {
        Err("only available on Windows".into())
    }
    pub fn accent_color() -> Option<Color32> {
        None
    }
    pub struct Instance;
    pub fn claim() -> Option<Instance> {
        Some(Instance)
    }
    impl Instance {
        pub fn watch(self: Arc<Self>, _flag: Arc<AtomicBool>, _on_show: impl Fn() + Send + 'static) {}
    }
}

pub use imp::*;

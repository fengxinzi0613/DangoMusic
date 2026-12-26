//! Windows session-local single instance and one-way, parameter-free window activation.
//! The mutex is held on the main thread through the whole UI lifetime, even in the tray.
use crate::{tray::Action, Msg};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    io,
    ptr::{null, null_mut},
    sync::mpsc::Sender,
    time::{Duration, Instant},
};
use windows_sys::core::BOOL;
use windows_sys::Win32::{
    Foundation::*,
    System::Threading::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

const SUBCLASS_ID: usize = 332;
const ACTIVATE: &str = "DangoMusicRust.Activate.9cfac297-33ee-46c5-9693-3a135c0304af";
struct Scope {
    mutex: &'static str,
    marker: &'static str,
}
const NORMAL: Scope = Scope {
    mutex: "Local\\DangoMusicRust.Instance.9cfac297-33ee-46c5-9693-3a135c0304af",
    marker: "DangoMusicRust.Main.9cfac297-33ee-46c5-9693-3a135c0304af",
};
#[cfg(debug_assertions)]
const TEST: Scope = Scope {
    mutex: "Local\\DangoMusicRust.UiTest.9cfac297-33ee-46c5-9693-3a135c0304af",
    marker: "DangoMusicRust.TestMain.9cfac297-33ee-46c5-9693-3a135c0304af",
};

fn scope() -> &'static Scope {
    // The offline fixture is isolated from any real, installed player.
    #[cfg(debug_assertions)]
    if std::env::args().any(|a| a == "--ui-test") {
        return &TEST;
    }
    &NORMAL
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Owned on the calling thread (the UI main thread); no persisted lock file.
pub struct Guard(HANDLE);

impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

enum Lock {
    Acquired(Guard),
    Occupied,
}

fn try_acquire(name: &[u16]) -> io::Result<Lock> {
    unsafe {
        SetLastError(0);
        let handle = CreateMutexExW(
            null(),
            name.as_ptr(),
            CREATE_MUTEX_INITIAL_OWNER,
            SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE,
        );
        let error = GetLastError();
        if handle.is_null() {
            // An elevated incumbent may deny MUTEX_MODIFY_STATE to a lower IL.
            // Never launch a competing player on access denial. Retry and activate
            // its marked window if available instead.
            if error == ERROR_ACCESS_DENIED {
                return Ok(Lock::Occupied);
            }
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        if error != ERROR_ALREADY_EXISTS {
            return Ok(Lock::Acquired(Guard(handle)));
        }

        // A previous process may have exited while we were starting. If the
        // kernel grants ownership now, continue as the new primary atomically.
        match WaitForSingleObject(handle, 0) {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Lock::Acquired(Guard(handle))),
            WAIT_TIMEOUT => {
                CloseHandle(handle);
                Ok(Lock::Occupied)
            }
            _ => {
                let error = io::Error::last_os_error();
                CloseHandle(handle);
                Err(error)
            }
        }
    }
}

struct Search {
    marker: *const u16,
    found: HWND,
}
unsafe extern "system" fn find_main(hwnd: HWND, state: LPARAM) -> BOOL {
    let search = &mut *(state as *mut Search);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != 0 && GetPropW(hwnd, search.marker) as usize == pid as usize {
        search.found = hwnd;
        return 0;
    }
    1
}

fn notify_existing(marker: &[u16], message: u32) -> bool {
    if message == 0 {
        return false;
    }
    unsafe {
        let mut search = Search {
            marker: marker.as_ptr(),
            found: null_mut(),
        };
        EnumWindows(Some(find_main), (&mut search as *mut Search) as LPARAM);
        if search.found.is_null() || GetPropW(search.found, marker.as_ptr()).is_null() {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(search.found, &mut pid);
        if pid == 0 || pid == std::process::id() || GetPropW(search.found, marker.as_ptr()) as usize != pid as usize {
            return false;
        }
        // Explorer may grant a freshly launched process foreground permission;
        // pass that permission to the active player before exiting, if possible.
        AllowSetForegroundWindow(pid);
        PostMessageW(search.found, message, 0, 0) != 0
    }
}

/// Some(guard) starts a primary; None means an incumbent was notified.
/// Retry while the primary is still creating its main window.
pub fn enter() -> io::Result<Option<Guard>> {
    let name = wide(scope().mutex);
    let marker = wide(scope().marker);
    let message = unsafe { RegisterWindowMessageW(wide(ACTIVATE).as_ptr()) };
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match try_acquire(&name)? {
            Lock::Acquired(guard) => return Ok(Some(guard)),
            Lock::Occupied => {
                if notify_existing(&marker, message) {
                    return Ok(None);
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "Dango Music is already running, but its window did not accept activation",
                    ));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// Only shown when no primary could be started or activated, not for normal
/// repeat launches. Do not risk a second player if single-instance IPC fails.
pub fn report_error(error: &io::Error) {
    eprintln!("single instance: {error}");
    unsafe {
        let text = wide(&format!(
            "无法打开播放器或唤起现有窗口。请从任务栏/系统托盘打开 Dango Music，或关闭旧实例后再试。\n\n{error}"
        ));
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            wide("Dango Music").as_ptr(),
            MB_OK | MB_ICONWARNING,
        );
    }
}

struct Listener {
    marker: Vec<u16>,
    message: u32,
    tx: Sender<Msg>,
    ctx: eframe::egui::Context,
}

/// Independent of Shell_NotifyIconW and its success/failure.
pub struct WindowActivation {
    hwnd: HWND,
    listener: Box<Listener>,
}

impl WindowActivation {
    pub fn attach(
        window: &impl HasWindowHandle,
        ctx: &eframe::egui::Context,
        tx: Sender<Msg>,
    ) -> io::Result<Self> {
        let handle = window
            .window_handle()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return Err(io::Error::other("not a Win32 window"));
        };
        unsafe {
            let hwnd = handle.hwnd.get() as HWND;
            let message = RegisterWindowMessageW(wide(ACTIVATE).as_ptr());
            if message == 0 {
                return Err(io::Error::last_os_error());
            }
            let listener = Box::new(Listener {
                marker: wide(scope().marker),
                message,
                tx,
                ctx: ctx.clone(),
            });
            let data = (&*listener as *const Listener) as usize;
            if SetWindowSubclass(hwnd, Some(activate), SUBCLASS_ID, data) == 0 {
                return Err(io::Error::last_os_error());
            }
            // Permit only this harmless, parameter-free custom message through
            // UIPI so a normal double-click can wake an elevated player.
            // All other messages are left under the normal integrity policy.
            if ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, null_mut()) == 0 {
                log::warn!("single-instance message filter unavailable: {}", io::Error::last_os_error());
            }
            if SetPropW(hwnd, listener.marker.as_ptr(), std::process::id() as usize as HANDLE) == 0 {
                let error = io::Error::last_os_error();
                RemoveWindowSubclass(hwnd, Some(activate), SUBCLASS_ID);
                return Err(error);
            }
            Ok(Self { hwnd, listener })
        }
    }
}

impl Drop for WindowActivation {
    fn drop(&mut self) {
        unsafe {
            if GetPropW(self.hwnd, self.listener.marker.as_ptr()) as usize == std::process::id() as usize {
                RemovePropW(self.hwnd, self.listener.marker.as_ptr());
                RemoveWindowSubclass(self.hwnd, Some(activate), SUBCLASS_ID);
            }
        }
    }
}

unsafe extern "system" fn activate(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let listener = &*(data as *const Listener);
    if msg == listener.message && w == 0 && l == 0 {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else if IsWindowVisible(hwnd) == 0 {
            ShowWindow(hwnd, SW_SHOW);
        }
        if SetForegroundWindow(hwnd) == 0 {
            FlashWindowEx(&FLASHWINFO {
                cbSize: size_of::<FLASHWINFO>() as u32,
                hwnd,
                dwFlags: FLASHW_TRAY,
                uCount: 3,
                dwTimeout: 0,
            });
        }
        // Same UI-level restore path as tray icon click (also leaves mini mode).
        let _ = listener.tx.send(Msg::Tray(Action::Show));
        listener.ctx.request_repaint();
        return 0;
    }
    if msg == WM_NCDESTROY {
        RemovePropW(hwnd, listener.marker.as_ptr());
        RemoveWindowSubclass(hwnd, Some(activate), SUBCLASS_ID);
    }
    DefSubclassProc(hwnd, msg, w, l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutex_contends_and_can_be_reacquired() {
        let name = wide(&format!(
            "Local\\DangoMusicRust.MutexTest.{}.9cfac297",
            std::process::id()
        ));
        let Lock::Acquired(guard) = try_acquire(&name).unwrap() else {
            panic!("first holder must acquire");
        };
        // Mutex ownership is per thread, so use a distinct thread.
        let other = name.clone();
        assert!(std::thread::spawn(move || matches!(try_acquire(&other).unwrap(), Lock::Occupied))
            .join().unwrap());
        drop(guard);
        assert!(std::thread::spawn(move || matches!(try_acquire(&name).unwrap(), Lock::Acquired(_)))
            .join().unwrap());
    }
}

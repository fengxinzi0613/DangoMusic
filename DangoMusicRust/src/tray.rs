//! 在 eframe 的窗口线程处理托盘通知。音频和 UI 状态只由 App 修改。
use crate::Msg;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::rc::Rc;
use std::sync::mpsc::Sender;
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

const CALLBACK: u32 = WM_APP + 235;
const ID: usize = 331;
#[derive(Clone, Copy)]
pub enum Action {
    Show,
    Toggle,
    Previous,
    Next,
    Desktop,
    Exit,
}

pub struct Tray {
    icon: NOTIFYICONDATAW,
    tx: Sender<Msg>,
    ctx: eframe::egui::Context,
    created: u32,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

impl Tray {
    pub fn new(cc: &eframe::Frame, ctx: &eframe::egui::Context, tx: Sender<Msg>) -> Option<Rc<Self>> {
        let handle = cc
            .window_handle()
            .map_err(|e| crate::log_line(&format!("window handle: {e}")))
            .ok()?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return None;
        };
        unsafe {
            let hwnd = handle.hwnd.get() as HWND;
            let mut icon = NOTIFYICONDATAW::default();
            icon.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            icon.hWnd = hwnd;
            icon.uID = ID as u32;
            icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            icon.uCallbackMessage = CALLBACK;
            icon.hIcon = LoadIconW(
                handle.hinstance.map_or(std::ptr::null_mut(), |h| h.get() as _),
                1 as *const u16,
            );
            if icon.hIcon.is_null() {
                icon.hIcon = SendMessageW(hwnd, WM_GETICON, ICON_BIG as usize, 0) as HICON;
            }
            if icon.hIcon.is_null() {
                icon.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
            }
            let tip = wide("Dango Music");
            icon.szTip[..tip.len()].copy_from_slice(&tip);
            let tray = Rc::new(Self {
                icon,
                tx,
                ctx: ctx.clone(),
                created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            });
            if SetWindowSubclass(hwnd, Some(callback), ID, Rc::as_ptr(&tray) as usize) == 0 {
                crate::log_line(&format!("tray subclass: {}", std::io::Error::last_os_error()));
                return None;
            }
            SetLastError(0);
            if Shell_NotifyIconW(NIM_ADD, &tray.icon) == 0 {
                let code = GetLastError();
                crate::log_line(&format!("tray add returned FALSE, last_error={code}"));
                return None;
            }
            tray.set_version();
            Some(tray)
        }
    }

    // 使用版本 3 的鼠标消息格式，在 Explorer 重启后同样设置。
    unsafe fn set_version(&self) {
        let mut data = self.icon;
        data.Anonymous.uVersion = NOTIFYICON_VERSION;
        Shell_NotifyIconW(NIM_SETVERSION, &data);
    }

    #[cfg(debug_assertions)]
    pub fn test_restore(&self) {
        let handle = self.icon.hWnd as usize;
        std::thread::spawn(move || unsafe {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let hwnd = handle as HWND;
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != std::process::id() {
                return;
            }
            let hidden = IsWindowVisible(hwnd) == 0;
            let mut id = NOTIFYICONIDENTIFIER::default();
            id.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
            id.hWnd = hwnd;
            id.uID = ID as u32;
            let rect = Shell_NotifyIconGetRect(&id, &mut RECT::default());
            // 只向测试播放器自己的窗口投递托盘单击回调。
            let posted = PostMessageW(hwnd, CALLBACK, ID, WM_LBUTTONUP as isize);
            std::thread::sleep(std::time::Duration::from_millis(600));
            let shown = IsWindowVisible(hwnd) != 0;
            eprintln!("tray check hidden={hidden} icon_rect={rect:x} callback={posted} restored={shown}");
        });
    }
    pub fn available(&self) -> bool {
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &self.icon) != 0 }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            RemoveWindowSubclass(self.icon.hWnd, Some(callback), ID);
            Shell_NotifyIconW(NIM_DELETE, &self.icon);
        }
    }
}

unsafe fn menu(hwnd: HWND) -> Option<Action> {
    let h = CreatePopupMenu();
    if h.is_null() {
        return None;
    }
    for (i, text) in [
        "打开 Dango Music",
        "播放 / 暂停",
        "上一首",
        "下一首",
        "开关桌面歌词",
        "退出",
    ]
    .iter()
    .enumerate()
    {
        if i == 1 || i == 5 {
            AppendMenuW(h, MF_SEPARATOR, 0, std::ptr::null());
        }
        AppendMenuW(h, MF_STRING, i + 1, wide(text).as_ptr());
    }
    let mut point = POINT::default();
    GetCursorPos(&mut point);
    SetForegroundWindow(hwnd);
    let choice = TrackPopupMenu(
        h,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        point.x,
        point.y,
        0,
        hwnd,
        std::ptr::null(),
    );
    DestroyMenu(h);
    PostMessageW(hwnd, WM_NULL, 0, 0);
    match choice {
        1 => Some(Action::Show),
        2 => Some(Action::Toggle),
        3 => Some(Action::Previous),
        4 => Some(Action::Next),
        5 => Some(Action::Desktop),
        6 => Some(Action::Exit),
        _ => None,
    }
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // 指针指向同一窗口线程上的 Rc，Drop 在释放内存之前解除子类。
    let tray = &*(data as *const Tray);
    if msg != 0 && msg == tray.created {
        if Shell_NotifyIconW(NIM_ADD, &tray.icon) == 0 {
            ShowWindow(hwnd, SW_SHOW);
        } else {
            tray.set_version();
        }
    }
    if msg == CALLBACK {
        let action = match l as u32 {
            WM_LBUTTONUP => Some(Action::Show),
            WM_RBUTTONUP => menu(hwnd),
            _ => None,
        };
        if let Some(action) = action {
            if matches!(action, Action::Show | Action::Exit) {
                ShowWindow(hwnd, SW_SHOW);
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
            }
            let _ = tray.tx.send(Msg::Tray(action));
            tray.ctx.request_repaint();
        }
        return 0;
    }
    DefSubclassProc(hwnd, msg, w, l)
}

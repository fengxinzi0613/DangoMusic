//! 独立的 Win32 分层窗口。不接收鼠标事件，不激活，也不占用任务栏。
use super::raster::{Bounds, Frame};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
        WindowsAndMessaging::*,
    },
};

fn win_error(action: &str) -> String {
    format!("{action} ({})", std::io::Error::last_os_error())
}

pub fn monitor(point: POINT) -> Option<Bounds> {
    unsafe {
        let handle = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO::default();
        info.cbSize = size_of::<MONITORINFO>() as _;
        if GetMonitorInfoW(handle, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        let b = Bounds {
            x: r.left,
            y: r.top,
            right: r.right,
            bottom: r.bottom,
        };
        (!b.empty()).then_some(b)
    }
}

pub fn pump() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

// 仅处理 Windows 桌面上的按下边沿，不安装全局钩子、不拦截鼠标、不保存坐标。
pub fn desktop_press(down: &mut bool) -> Option<POINT> {
    unsafe {
        let pressed = GetAsyncKeyState(VK_LBUTTON as i32) < 0;
        let edge = pressed && !*down;
        *down = pressed;
        if !edge {
            return None;
        }
        let mut p = POINT::default();
        if GetCursorPos(&mut p) == 0 {
            return None;
        }
        let hit = WindowFromPoint(p);
        if hit.is_null() {
            return None;
        }
        let root = GetAncestor(hit, GA_ROOT);
        let mut name = [0u16; 64];
        let n = GetClassNameW(root, name.as_mut_ptr(), name.len() as i32);
        let class = String::from_utf16_lossy(&name[..n.max(0) as usize]);
        (hit == GetDesktopWindow() || matches!(class.as_str(), "WorkerW" | "Progman")).then_some(p)
    }
}

pub fn controls(work: Bounds) -> Option<Bounds> {
    unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid != std::process::id() {
            return None;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r) == 0 || IsIconic(fg) != 0 {
            return None;
        }
        let margin = if r.bottom - r.top < 300 {
            300
        } else {
            ((r.bottom - r.top) as f32 * 0.19) as i32
        };
        Some(Bounds {
            x: r.left - work.x,
            y: r.top.max(r.bottom - margin) - work.y,
            right: r.right - work.x,
            bottom: r.bottom - work.y,
        })
    }
}

pub struct Layer {
    hwnd: HWND,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    pixels: *mut u8,
    width: i32,
    height: i32,
}

impl Layer {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let title: Vec<_> = "Dango Music · 3D 歌词".encode_utf16().chain([0]).collect();
            let style =
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            let hwnd = CreateWindowExW(
                style,
                windows_sys::core::w!("STATIC"),
                title.as_ptr(),
                WS_POPUP | WS_DISABLED,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            if hwnd.is_null() {
                return Err(win_error("创建歌词窗口失败"));
            }
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                let e = win_error("创建歌词画布失败");
                DestroyWindow(hwnd);
                return Err(e);
            }
            Ok(Self {
                hwnd,
                dc,
                bitmap: null_mut(),
                old: null_mut(),
                pixels: null_mut(),
                width: 0,
                height: 0,
            })
        }
    }
    unsafe fn reserve(&mut self, w: i32, h: i32) -> Result<(), String> {
        if self.width >= w && self.height >= h {
            return Ok(());
        }
        let (cw, ch) = ((w + 63) & !63, (h + 63) & !63);
        let mut info = BITMAPINFO::default();
        let b = &mut info.bmiHeader;
        b.biSize = size_of::<BITMAPINFOHEADER>() as _;
        b.biWidth = cw;
        b.biHeight = -ch; // 自上而下，和光栅化缓冲区的行序一致。
        b.biPlanes = 1;
        b.biBitCount = 32;
        b.biCompression = BI_RGB;
        let mut bits = null_mut();
        let bmp = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            return Err(win_error("创建透明位图失败"));
        }
        let prev = SelectObject(self.dc, bmp);
        if prev.is_null() {
            let e = win_error("绑定透明位图失败");
            DeleteObject(bmp);
            return Err(e);
        }
        if self.old.is_null() {
            self.old = prev;
        } else {
            DeleteObject(self.bitmap);
        }
        self.pixels = bits.cast();
        self.bitmap = bmp;
        self.width = cw;
        self.height = ch;
        Ok(())
    }
    pub fn hide(&self) {
        unsafe {
            if IsWindowVisible(self.hwnd) != 0 {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
    pub fn present(&mut self, work: Bounds, frame: &Frame) -> Result<(), String> {
        let b = frame.bounds;
        if b.empty() {
            self.hide();
            return Ok(());
        }
        let (w, h) = (b.w(), b.h());
        if frame.data.len() != w as usize * h as usize {
            return Err("歌词缓冲区尺寸不匹配".into());
        }
        unsafe {
            self.reserve(w, h)?;
            for (i, row) in frame.data.chunks_exact(w as usize).enumerate() {
                std::ptr::copy_nonoverlapping(
                    row.as_ptr().cast::<u8>(),
                    self.pixels.add(i * self.width as usize * 4),
                    w as usize * 4,
                );
            }
            let p = POINT {
                x: work.x + b.x,
                y: work.y + b.y,
            };
            let size = SIZE { cx: w, cy: h };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            if UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                &p,
                &size,
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) == 0
            {
                return Err(win_error("提交 3D 歌词失败"));
            }
            if IsWindowVisible(self.hwnd) == 0 {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            #[cfg(debug_assertions)]
            if std::env::args().any(|a| a == "--capture-ui") {
                let style = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
                for flag in [WS_EX_NOACTIVATE, WS_EX_TRANSPARENT, WS_EX_LAYERED, WS_EX_TOPMOST] {
                    assert_ne!(style & flag, 0);
                }
                assert_ne!(IsWindowVisible(self.hwnd), 0);
                assert_ne!(GetForegroundWindow(), self.hwnd);
            }
        }
        Ok(())
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            DeleteDC(self.dc);
            DestroyWindow(self.hwnd);
        }
    }
}

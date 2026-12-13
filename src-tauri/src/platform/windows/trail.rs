//! The pointer's live tail: a click-through layered window on a thread of its own,
//! moved and sized to each frame, so only what is drawn is composited.

use super::super::TrailLayer;
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, PeekMessageW, RegisterClassW, SetWindowPos, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

enum Cmd {
    Draw(TrailLayer),
    Hide,
}

static TX: OnceLock<Mutex<mpsc::Sender<Cmd>>> = OnceLock::new();

fn send(cmd: Cmd) {
    let tx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || run(rx));
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap().send(cmd);
}

pub fn show(layer: TrailLayer) {
    send(Cmd::Draw(layer));
}

pub fn hide() {
    if TX.get().is_some() {
        send(Cmd::Hide);
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn run(rx: mpsc::Receiver<Cmd>) {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide("NeatSayPointerTrail");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: hinst,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let mut visible = false;
        loop {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let first = match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(c) => c,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            // Only the newest frame matters.
            let mut cmd = first;
            while let Ok(next) = rx.try_recv() {
                cmd = next;
            }
            match cmd {
                Cmd::Draw(layer) => {
                    if draw(hwnd, &layer) && !visible {
                        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        visible = true;
                    }
                    if visible {
                        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    }
                }
                Cmd::Hide => {
                    if visible {
                        ShowWindow(hwnd, SW_HIDE);
                        visible = false;
                    }
                }
            }
        }
    }
}

unsafe fn draw(hwnd: HWND, l: &TrailLayer) -> bool {
    let (w, h) = (l.w as i32, l.h as i32);
    if w <= 0 || h <= 0 || l.bgra.len() != (w * h * 4) as usize {
        return false;
    }
    let screen = GetDC(std::ptr::null_mut());
    let mem = CreateCompatibleDC(screen);
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..std::mem::zeroed()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    let mut ok = false;
    if !bmp.is_null() && !bits.is_null() {
        std::ptr::copy_nonoverlapping(l.bgra.as_ptr(), bits as *mut u8, l.bgra.len());
        let old = SelectObject(mem, bmp);
        let pos = POINT { x: l.left, y: l.top };
        let size = SIZE { cx: w, cy: h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        ok = UpdateLayeredWindow(hwnd, screen, &pos, &size, mem, &src, 0, &blend, ULW_ALPHA) != 0;
        SelectObject(mem, old);
        DeleteObject(bmp);
    }
    DeleteDC(mem);
    ReleaseDC(std::ptr::null_mut(), screen);
    ok
}

#[cfg(test)]
mod tests {
    /// Real window: `cargo test -- --ignored plays_a_tail` while recording the screen.
    #[test]
    #[ignore]
    fn plays_a_tail() {
        use crate::agents::attention::{glow, render_layer, tail, Sample};
        let mut samples = Vec::new();
        for i in 0..90u32 {
            let a = i as f64 / 45.0 * std::f64::consts::TAU;
            samples.push(Sample { t_ms: i * 16, x: 1100 + (160.0 * a.cos()) as i32, y: 600 + (90.0 * a.sin()) as i32 });
            if let Some(l) = render_layer(&tail(&samples, i * 16), None, 2.5) {
                super::show(l);
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        let released = 89 * 16;
        for k in 0..40u32 {
            let t = released + k * 16;
            match render_layer(&tail(&samples, t), glow(&samples, t - released), 2.5) {
                Some(l) => super::show(l),
                None => break,
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        super::hide();
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

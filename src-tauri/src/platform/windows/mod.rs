use super::{HotkeyControl, HotkeyEvent};
use crate::models::{HotkeyBinding, TriggerMode};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::WebviewWindow;
use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageW,
    GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW,
    ShowWindow, SystemParametersInfoW, TranslateMessage, UnhookWindowsHookEx, GWL_EXSTYLE,
    HC_ACTION, HWND_TOPMOST, KBDLLHOOKSTRUCT, MSG, SPI_GETWORKAREA, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, SW_SHOWNOACTIVATE,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

const HOOK_REFRESH_MS: u32 = 3000;
const PAUSE_MAX: Duration = Duration::from_secs(20);
/// Covers Windows' max 1000 ms repeat delay while recovering quickly from missed key-ups.
const SWALLOWED_REPEAT_WINDOW_MS: u32 = 1200;
const NEATSAY_EXTRA_INFO: usize = 0x4E53_5631; // "NSV1"

struct KeyBitset([AtomicU64; 4]);

impl KeyBitset {
    fn new() -> Self {
        Self([
            AtomicU64::new(0),
            AtomicU64::new(0),
            AtomicU64::new(0),
            AtomicU64::new(0),
        ])
    }

    fn set(&self, vk: u32) {
        if vk < 256 {
            let word = (vk / 64) as usize;
            let bit = 1_u64 << (vk % 64);
            self.0[word].fetch_or(bit, Ordering::SeqCst);
        }
    }

    fn clear(&self, vk: u32) {
        if vk < 256 {
            let word = (vk / 64) as usize;
            let bit = 1_u64 << (vk % 64);
            self.0[word].fetch_and(!bit, Ordering::SeqCst);
        }
    }

    fn clear_and_was_set(&self, vk: u32) -> bool {
        if vk >= 256 {
            return false;
        }
        let word = (vk / 64) as usize;
        let bit = 1_u64 << (vk % 64);
        let prev = self.0[word].fetch_and(!bit, Ordering::SeqCst);
        (prev & bit) != 0
    }

    fn is_down(&self, vk: u32) -> bool {
        if vk >= 256 {
            return false;
        }
        let word = (vk / 64) as usize;
        let bit = 1_u64 << (vk % 64);
        (self.0[word].load(Ordering::SeqCst) & bit) != 0
    }

    fn clear_all(&self) {
        for word in &self.0 {
            word.store(0, Ordering::SeqCst);
        }
    }
}

struct HookRuntime {
    keys: Mutex<Vec<u32>>,
    mode: Mutex<TriggerMode>,
    paused: AtomicBool,
    active: AtomicBool,
    pause_gen: AtomicU64,
    chord_active: AtomicBool,
    pressed_keys: KeyBitset,
    swallowed_keys: KeyBitset,
    swallowed_down_ms: [AtomicU32; 256],
    /// Setting: keys 1-4 switch the polish style while listening.
    style_keys_enabled: AtomicBool,
    /// A recording is in progress (not polishing), so style keys apply.
    listening: AtomicBool,
    tx: mpsc::Sender<HotkeyEvent>,
}

static HOOK_RUNTIME: OnceLock<Arc<HookRuntime>> = OnceLock::new();

pub struct HotkeyController {
    runtime: Arc<HookRuntime>,
}

impl HotkeyControl for HotkeyController {
    fn update_binding(&self, binding: HotkeyBinding, mode: TriggerMode) {
        if let Ok(mut k) = self.runtime.keys.lock() {
            *k = binding.effective_keys();
        }
        if let Ok(mut m) = self.runtime.mode.lock() {
            *m = mode;
        }
        self.set_paused(false);
        self.reset_state();
    }

    /// Pauses the hotkey while the UI records a new binding. The pause expires on
    /// its own, so an interrupted capture can never leave the hotkey dead.
    fn set_paused(&self, paused: bool) {
        let gen = self.runtime.pause_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.runtime.paused.store(paused, Ordering::SeqCst);
        if paused {
            self.reset_state();
            let runtime = self.runtime.clone();
            std::thread::spawn(move || {
                std::thread::sleep(PAUSE_MAX);
                if runtime.pause_gen.load(Ordering::SeqCst) == gen {
                    runtime.paused.store(false, Ordering::SeqCst);
                }
            });
        }
    }

    fn is_paused(&self) -> bool {
        self.runtime.paused.load(Ordering::SeqCst)
    }

    fn set_active(&self, active: bool) {
        self.runtime.active.store(active, Ordering::SeqCst);
    }

    fn set_style_keys_enabled(&self, enabled: bool) {
        self.runtime.style_keys_enabled.store(enabled, Ordering::SeqCst);
    }

    fn set_listening(&self, listening: bool) {
        self.runtime.listening.store(listening, Ordering::SeqCst);
    }

}

impl HotkeyController {
    fn reset_state(&self) {
        self.runtime.chord_active.store(false, Ordering::SeqCst);
        self.runtime.pressed_keys.clear_all();
        self.runtime.swallowed_keys.clear_all();
    }
}

pub fn start_hotkey_listener(
    binding: HotkeyBinding,
    mode: TriggerMode,
) -> Result<(HotkeyController, mpsc::Receiver<HotkeyEvent>), String> {
    let (tx, rx) = mpsc::channel();
    let runtime = Arc::new(HookRuntime {
        keys: Mutex::new(binding.effective_keys()),
        mode: Mutex::new(mode),
        paused: AtomicBool::new(false),
        active: AtomicBool::new(false),
        pause_gen: AtomicU64::new(0),
        chord_active: AtomicBool::new(false),
        pressed_keys: KeyBitset::new(),
        swallowed_keys: KeyBitset::new(),
        swallowed_down_ms: std::array::from_fn(|_| AtomicU32::new(0)),
        style_keys_enabled: AtomicBool::new(false),
        listening: AtomicBool::new(false),
        tx,
    });
    let _ = HOOK_RUNTIME.set(runtime.clone());
    let diag_tx = runtime.tx.clone();
    let init_keys = binding.effective_keys();

    std::thread::spawn(move || unsafe {
        let hmod = GetModuleHandleW(std::ptr::null());
        let mut hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod, 0);
        if hook.is_null() {
            let err = GetLastError();
            let _ = diag_tx.send(HotkeyEvent::Diag(format!("hook install FAILED err={err}")));
            eprintln!("Failed to install WH_KEYBOARD_LL hook (err={err})");
            return;
        }
        let _ = diag_tx.send(HotkeyEvent::Diag(format!(
            "hook installed keys={init_keys:?} mode={mode:?}"
        )));
        // Windows silently removes a low-level hook if it is ever slow to answer
        // (LowLevelHooksTimeout, e.g. under heavy CPU load), after which the hotkey
        // is dead with no error. Re-install it periodically so that can't stick.
        // The new hook goes in before the old one comes out, so no key is missed;
        // chord_active guards against an event being counted twice in between.
        SetTimer(std::ptr::null_mut(), 0, HOOK_REFRESH_MS, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER {
                let fresh = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod, 0);
                if !fresh.is_null() {
                    UnhookWindowsHookEx(hook);
                    hook = fresh;
                } else {
                    let _ = diag_tx.send(HotkeyEvent::Diag(format!(
                        "hook refresh FAILED err={}",
                        GetLastError()
                    )));
                }
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        UnhookWindowsHookEx(hook);
    });

    Ok((HotkeyController { runtime }, rx))
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        if let Some(rt) = HOOK_RUNTIME.get() {
            let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
            if kb.dwExtraInfo != NEATSAY_EXTRA_INFO {
                let msg = wparam as u32;
                let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                let swallow = handle_key_event(rt, kb.vkCode, is_down, is_up, kb.time, |k| {
                    (GetAsyncKeyState(k as i32) as u16 & 0x8000) != 0
                });
                // With a NeatSay window in front, the hook still acts on the key but
                // lets it through, so the window's own listener (App.tsx →
                // trigger_webview_hotkey) sees it too; the backend drops whichever of
                // the two triggers comes second. This keeps the hotkey working in our
                // own window even if security software hides those keys from the hook,
                // or if focus sits on the overlay rather than the main window.
                // Esc stays swallowed: it is only acted on while recording.
                if swallow
                    && (kb.vkCode == VK_ESCAPE as u32 || !foreground_is_own_process())
                {
                    return 1;
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

unsafe fn foreground_is_own_process() -> bool {
    let fg = GetForegroundWindow();
    if fg.is_null() {
        return false;
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(fg, &mut pid);
    pid != 0 && pid == std::process::id()
}

/// Lowercase exe file name from a full image path; `None` unless it ends in `.exe`.
pub fn exe_name_from_path(path: &str) -> Option<String> {
    let name = path.rsplit(['\\', '/']).next()?.trim().to_lowercase();
    (name.len() > 4 && name.ends_with(".exe")).then_some(name)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn process_image_path(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
    CloseHandle(handle);
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

/// The exe's FileDescription (e.g. "微信"), if it has version info.
unsafe fn file_description(path: &str) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let wpath = wide(path);
    let size = GetFileVersionInfoSizeW(wpath.as_ptr(), std::ptr::null_mut());
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    if GetFileVersionInfoW(wpath.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
        return None;
    }
    let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut len: u32 = 0;
    let trans = wide(r"\VarFileInfo\Translation");
    if VerQueryValueW(data.as_ptr().cast(), trans.as_ptr(), &mut ptr, &mut len) == 0 || len < 4 {
        return None;
    }
    let lang = *(ptr as *const u16);
    let codepage = *(ptr as *const u16).add(1);
    let key = wide(&format!(r"\StringFileInfo\{lang:04x}{codepage:04x}\FileDescription"));
    if VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut ptr, &mut len) == 0 || len == 0 {
        return None;
    }
    let chars = std::slice::from_raw_parts(ptr as *const u16, len as usize);
    let text = String::from_utf16_lossy(chars).trim_end_matches('\0').trim().to_string();
    (!text.is_empty()).then_some(text)
}

unsafe extern "system" fn find_other_pid_child(hwnd: HWND, lparam: LPARAM) -> i32 {
    let state = &mut *(lparam as *mut (u32, u32));
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != 0 && pid != state.0 {
        state.1 = pid;
        return 0; // stop
    }
    1
}

/// The exe's main icon, 32×32, as PNG. `None` if it has no icon.
pub fn extract_exe_icon_png(path: &str) -> Option<Vec<u8>> {
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO,
    };
    const SIZE: i32 = 32;
    unsafe {
        let wpath = wide(path);
        let mut icon: HICON = std::ptr::null_mut();
        let mut id = 0u32;
        let n = PrivateExtractIconsW(wpath.as_ptr(), 0, SIZE, SIZE, &mut icon, &mut id, 1, 0);
        if n == 0 || n == u32::MAX || icon.is_null() {
            return None;
        }
        let mut info: ICONINFO = std::mem::zeroed();
        let ok = GetIconInfo(icon, &mut info) != 0;
        let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
        let mut got = false;
        if ok && !info.hbmColor.is_null() {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE,
                biHeight: -SIZE, // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            got = GetDIBits(
                dc,
                info.hbmColor,
                0,
                SIZE as u32,
                pixels.as_mut_ptr().cast(),
                &mut bmi,
                DIB_RGB_COLORS,
            ) == SIZE;
            DeleteDC(dc);
        }
        if ok {
            if !info.hbmColor.is_null() {
                DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask);
            }
        }
        DestroyIcon(icon);
        if !got {
            return None;
        }
        crate::app_icons::bgra_to_rgba(&mut pixels);
        crate::app_icons::encode_png(SIZE as u32, SIZE as u32, &pixels).ok()
    }
}

/// The app in front right now with its exe path, or `None` when unknown or NeatSay itself.
pub fn foreground_app() -> Option<(crate::style_select::AppIdentity, String)> {
    use windows_sys::Win32::UI::WindowsAndMessaging::EnumChildWindows;
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let mut path = process_image_path(pid)?;
        // UWP apps are hosted by ApplicationFrameHost; the real app owns a child window.
        if exe_name_from_path(&path).as_deref() == Some("applicationframehost.exe") {
            let mut state: (u32, u32) = (pid, 0);
            EnumChildWindows(fg, Some(find_other_pid_child), &mut state as *mut _ as LPARAM);
            if state.1 == 0 {
                return None;
            }
            path = process_image_path(state.1)?;
        }
        let exe = exe_name_from_path(&path)?;
        let display_name = file_description(&path)
            .unwrap_or_else(|| exe.trim_end_matches(".exe").to_string());
        Some((crate::style_select::AppIdentity { exe, display_name }, path))
    }
}

fn is_within_repeat_window(last_ms: u32, now_ms: u32) -> bool {
    now_ms.wrapping_sub(last_ms) <= SWALLOWED_REPEAT_WINDOW_MS
}

/// Processes one low-level keyboard event and returns `true` if it should be swallowed.
fn handle_key_event<F>(
    rt: &HookRuntime,
    vk: u32,
    is_down: bool,
    is_up: bool,
    time_ms: u32,
    async_is_down: F,
) -> bool
where
    F: Fn(u32) -> bool,
{
    if rt.paused.load(Ordering::Relaxed) || (!is_down && !is_up) {
        return false;
    }

    let keys = rt.keys.lock().map(|g| g.clone()).unwrap_or_default();
    let mode = rt.mode.lock().map(|g| *g).unwrap_or(TriggerMode::Hold);

    if is_down {
        if vk == VK_ESCAPE as u32 && rt.active.load(Ordering::Relaxed) {
            if !rt.swallowed_keys.is_down(vk) {
                let _ = rt.tx.send(HotkeyEvent::Cancel);
            }
            if (vk as usize) < 256 {
                rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
            }
            rt.swallowed_keys.set(vk);
            return true;
        }

        // Keys 1-4 pick the polish style while listening. Swallowed (press and
        // release) so the app in front never sees them, e.g. no Alt+1 / Ctrl+1.
        if rt.style_keys_enabled.load(Ordering::Relaxed)
            && rt.listening.load(Ordering::Relaxed)
            && !key_belongs_to_chord(&keys, vk)
        {
            if let Some(style) = crate::style_select::digit_vk_to_slot(vk) {
                // A press we swallowed but whose release we missed goes stale
                // after the repeat window; treat it as a fresh press then.
                let repeat = rt.swallowed_keys.is_down(vk)
                    && (vk as usize) < 256
                    && is_within_repeat_window(
                        rt.swallowed_down_ms[vk as usize].load(Ordering::Relaxed),
                        time_ms,
                    );
                if !repeat {
                    let _ = rt.tx.send(HotkeyEvent::SelectSlot(style));
                }
                if (vk as usize) < 256 {
                    rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
                }
                rt.swallowed_keys.set(vk);
                return true;
            }
        }

        // Swallowed keys never update GetAsyncKeyState, so ignore OS auto-repeats
        // within the repeat window instead of treating them as a fresh press.
        if rt.swallowed_keys.is_down(vk) {
            if (vk as usize) < 256
                && is_within_repeat_window(
                    rt.swallowed_down_ms[vk as usize].load(Ordering::Relaxed),
                    time_ms,
                )
            {
                rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
                return true;
            }
            rt.swallowed_keys.clear(vk);
        }

        // The async key state is updated after the hook runs, so "up"
        // here means a fresh press rather than auto-repeat.
        let fresh = !async_is_down(vk);
        if fresh && key_belongs_to_chord(&keys, vk) {
            resync_chord_state(rt, &keys, vk, time_ms, &async_is_down);
        }
        rt.pressed_keys.set(vk);
        if key_belongs_to_chord(&keys, vk)
            && is_chord_satisfied(&keys, |k| rt.pressed_keys.is_down(k))
        {
            if !rt.chord_active.swap(true, Ordering::SeqCst) {
                match mode {
                    TriggerMode::Hold => {
                        let _ = rt.tx.send(HotkeyEvent::Start);
                    }
                    TriggerMode::Toggle => {
                        let _ = rt.tx.send(HotkeyEvent::Toggle);
                    }
                }
                if (vk as usize) < 256 {
                    rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
                }
                rt.swallowed_keys.set(vk);
                return true;
            } else if rt.swallowed_keys.is_down(vk) {
                return true;
            } else {
                let _ = rt.tx.send(HotkeyEvent::Diag(format!(
                    "drop vk=0x{vk:X} chord_already_active async_down={}",
                    async_is_down(vk)
                )));
            }
        }
    }

    if is_up {
        rt.pressed_keys.clear(vk);
        if rt.chord_active.load(Ordering::SeqCst)
            && key_belongs_to_chord(&keys, vk)
            && !is_chord_satisfied(&keys, |k| rt.pressed_keys.is_down(k))
        {
            rt.chord_active.store(false, Ordering::SeqCst);
            if mode == TriggerMode::Hold {
                let _ = rt.tx.send(HotkeyEvent::Stop);
            }
        }
        // Only swallow the release if the system never saw the press. If any
        // key-down slipped through (hook timed out under load, was mid re-install,
        // or a NeatSay window was in front at press time), the system thinks the
        // key is held: eating the release would leave it stuck down system-wide,
        // e.g. a stuck Alt that turns every later keystroke into Alt+key.
        if rt.swallowed_keys.clear_and_was_set(vk) && !async_is_down(vk) {
            return true;
        }
    }

    false
}

/// The hook only knows what it saw. A key-up it missed (focus changes, another
/// app's hook eating it, a pause in between) would leave a key "held" forever
/// and the next real press ignored. On every fresh press of a chord key, take
/// the other chord keys' state from the keyboard itself instead.
fn resync_chord_state<F>(
    rt: &HookRuntime,
    keys: &[u32],
    vk: u32,
    now_ms: u32,
    async_is_down: &F,
) where
    F: Fn(u32) -> bool,
{
    let mut others_held = false;
    for &target in keys {
        let concrete: &[u32] = match target {
            0x11 => &[0xA2, 0xA3],
            0x10 => &[0xA0, 0xA1],
            0x12 => &[0xA4, 0xA5],
            _ => std::slice::from_ref(&target),
        };
        for &k in concrete {
            if k == vk {
                continue;
            }
            // A key we swallowed never reaches the async state; trust our record
            // while it is still fresh, otherwise clear the stale swallow.
            if rt.swallowed_keys.is_down(k) {
                if (k as usize) < 256
                    && is_within_repeat_window(
                        rt.swallowed_down_ms[k as usize].load(Ordering::Relaxed),
                        now_ms,
                    )
                {
                    others_held = true;
                    continue;
                }
                rt.swallowed_keys.clear(k);
                rt.pressed_keys.clear(k);
                continue;
            }
            if async_is_down(k) {
                rt.pressed_keys.set(k);
                others_held = true;
            } else {
                rt.pressed_keys.clear(k);
            }
        }
    }
    if !others_held {
        rt.chord_active.store(false, Ordering::SeqCst);
    }
}

pub fn is_vk_satisfied<F>(vk_target: u32, is_down: F) -> bool
where
    F: Fn(u32) -> bool,
{
    match vk_target {
        0x11 => is_down(0x11) || is_down(0xA2) || is_down(0xA3), // Generic Ctrl
        0x10 => is_down(0x10) || is_down(0xA0) || is_down(0xA1), // Generic Shift
        0x12 => is_down(0x12) || is_down(0xA4) || is_down(0xA5), // Generic Alt
        exact => is_down(exact),
    }
}

pub fn is_chord_satisfied<F>(keys: &[u32], is_down: F) -> bool
where
    F: Fn(u32) -> bool,
{
    !keys.is_empty() && keys.iter().all(|&target| is_vk_satisfied(target, &is_down))
}

pub fn key_belongs_to_chord(keys: &[u32], vk: u32) -> bool {
    keys.iter().any(|&target| match target {
        0x11 => vk == 0x11 || vk == 0xA2 || vk == 0xA3,
        0x10 => vk == 0x10 || vk == 0xA0 || vk == 0xA1,
        0x12 => vk == 0x12 || vk == 0xA4 || vk == 0xA5,
        exact => vk == exact,
    })
}

pub fn compute_overlay_rect(
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
    desired_w: i32,
    desired_h: i32,
) -> (i32, i32, i32, i32) {
    let avail_w = (work_right - work_left).max(1);
    let avail_h = (work_bottom - work_top).max(1);
    let w = desired_w.clamp(1, avail_w);
    let h = desired_h.clamp(1, avail_h);
    let x = work_left + (avail_w - w) / 2;
    let y = work_bottom - h;
    (x, y, w, h)
}

unsafe fn active_monitor_work_area() -> Option<RECT> {
    let fg = GetForegroundWindow();
    let monitor = if !fg.is_null() {
        MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST)
    } else {
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) != 0 {
            MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
        } else {
            std::ptr::null_mut()
        }
    };

    if !monitor.is_null() {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: std::mem::zeroed(),
            rcWork: std::mem::zeroed(),
            dwFlags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            return Some(info.rcWork);
        }
    }

    let mut work_area: RECT = std::mem::zeroed();
    if SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        &mut work_area as *mut RECT as *mut std::ffi::c_void,
        0,
    ) != 0
    {
        Some(work_area)
    } else {
        None
    }
}

pub fn apply_overlay_style_and_position(
    window: &WebviewWindow,
    width_logical: f64,
    _clickable: bool,
) {
    // Call show() first so tao's WindowFlags::VISIBLE stays true and uses SW_SHOWNOACTIVATE
    // (overlay has `"focus": false`). Without this, tao may later hide or re-strip styles.
    let _ = window.show();
    let Ok(raw_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = raw_hwnd.0 as HWND;
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        // Never set WS_EX_LAYERED without SetLayeredWindowAttributes: doing so on Windows
        // turns a WebView2/DWM window completely invisible. Also clear WS_EX_TRANSPARENT
        // so the capsule stays clickable and properly composited.
        let desired = (ex_style
            | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize)
            & !((WS_EX_TRANSPARENT | WS_EX_LAYERED) as isize);
        let style_changed = desired != ex_style;
        if style_changed {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
        }

        let scale = window.scale_factor().unwrap_or(1.0);
        let desired_w = (width_logical * scale).round() as i32;
        let desired_h = (100.0 * scale).round() as i32;

        let work_area = active_monitor_work_area();
        let (x, y, w, h, have_work_area) = if let Some(wa) = work_area {
            let (rx, ry, rw, rh) =
                compute_overlay_rect(wa.left, wa.top, wa.right, wa.bottom, desired_w, desired_h);
            (rx, ry, rw, rh, true)
        } else {
            (0, 0, desired_w, desired_h, false)
        };

        let need_resize = match window.outer_size() {
            Ok(size) if size.width > 0 && size.height > 0 => {
                size.width as i32 != w || size.height as i32 != h
            }
            _ => true,
        };

        let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        if !need_resize {
            flags |= SWP_NOSIZE;
        }
        if !have_work_area {
            flags |= SWP_NOMOVE;
        }
        if style_changed {
            flags |= SWP_FRAMECHANGED;
        }

        // Do NOT pass SWP_NOZORDER so HWND_TOPMOST always promotes the overlay on top.
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            if need_resize { w } else { 0 },
            if need_resize { h } else { 0 },
            flags,
        );
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

pub fn ensure_overlay_topmost(window: &WebviewWindow) {
    let Ok(raw_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = raw_hwnd.0 as HWND;
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

pub fn hide_overlay_window(window: &WebviewWindow) {
    let _ = window.hide();
    if let Ok(raw_hwnd) = window.hwnd() {
        let hwnd = raw_hwnd.0 as HWND;
        unsafe {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

/// Pastes `text` into the focused app via a temporary clipboard swap, then puts the
/// user's original clipboard back — every format (images, files, rich text), not
/// just plain text. The temporary text is flagged so Windows clipboard history
/// (Win+V) and cloud clipboard never record it.
/// On success returns a one-line diagnostic (modifier state, released keys,
/// how many injected events Windows accepted) for hotkey.log.
pub fn paste_text_preserving_clipboard(text: &str) -> Result<String, String> {
    let previous = clipboard_raw::snapshot();
    clipboard_raw::write_text_private(text)?;
    let our_seq = unsafe { GetClipboardSequenceNumber() };

    // Wait briefly for user's trigger modifiers (e.g. Right Ctrl + Right Shift) to be released
    // so Ctrl+V is never accidentally sent as Ctrl+Shift+V.
    let held_before = held_modifier_names(async_key_down);
    wait_modifiers_released(Duration::from_millis(220));
    std::thread::sleep(Duration::from_millis(25));
    // Anything still down now is either held on purpose or stuck (e.g. a key-up
    // lost to another hook). Release it inside the Ctrl+V so the target gets a
    // clean Ctrl+V instead of Ctrl+Alt+V, and a stuck key doesn't stay stuck.
    let stray = stray_modifiers(async_key_down);
    let caps = unsafe { GetKeyState(VK_CAPS_LOCK as i32) } & 1 != 0;
    let inputs: Vec<INPUT> = paste_key_sequence(&stray)
        .into_iter()
        .map(|(vk, flags)| key_input(vk, flags))
        .collect();
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    let report = format!(
        "paste held_before=[{}] released=[{}] caps={} sent={}/{}{}",
        held_before.join(","),
        stray.iter().map(|&vk| modifier_name(vk)).collect::<Vec<_>>().join(","),
        if caps { "on" } else { "off" },
        sent,
        inputs.len(),
        if (sent as usize) < inputs.len() {
            format!(" err={}", unsafe { GetLastError() })
        } else {
            String::new()
        }
    );

    std::thread::spawn(move || {
        // Give slower targets (Office, Electron, terminals) time to read the clipboard.
        std::thread::sleep(Duration::from_millis(600));
        // If anything else wrote to the clipboard since our write (e.g. the user copied
        // something), leave it alone.
        if unsafe { GetClipboardSequenceNumber() } == our_seq {
            clipboard_raw::restore(&previous);
        }
    });
    Ok(report)
}

mod clipboard_raw {
    use std::ptr::null_mut;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, OpenClipboard,
        RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };

    const CF_UNICODETEXT: u32 = 13;
    // Formats whose handles are GDI objects rather than HGLOBAL memory; Windows
    // synthesizes them from CF_DIB / CF_TEXT etc. so skipping them loses nothing.
    const NON_HGLOBAL_FORMATS: [u32; 8] = [2, 3, 9, 14, 0x80, 0x82, 0x83, 0x8E];

    pub struct Snapshot(Vec<(u32, Vec<u8>)>);

    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }

    fn open() -> Option<Guard> {
        // Another process may hold the clipboard briefly; retry for ~300ms.
        for _ in 0..20 {
            if unsafe { OpenClipboard(null_mut()) } != 0 {
                return Some(Guard);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        None
    }

    fn register(name: &str) -> u32 {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
    }

    unsafe fn set_bytes(format: u32, bytes: &[u8]) -> bool {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
        if hmem.is_null() {
            return false;
        }
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            GlobalFree(hmem);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        GlobalUnlock(hmem);
        if SetClipboardData(format, hmem).is_null() {
            GlobalFree(hmem);
            return false;
        }
        true
    }

    /// Marks the current clipboard content as transient so it stays out of
    /// Win+V history, cloud clipboard and clipboard-monitoring tools.
    unsafe fn mark_private() {
        let zero = 0u32.to_ne_bytes();
        set_bytes(
            register("ExcludeClipboardContentFromMonitorProcessing"),
            &zero,
        );
        set_bytes(register("CanIncludeInClipboardHistory"), &zero);
        set_bytes(register("CanUploadToCloudClipboard"), &zero);
    }

    pub fn snapshot() -> Snapshot {
        let mut out = Vec::new();
        let Some(_guard) = open() else {
            return Snapshot(out);
        };
        unsafe {
            let mut format = EnumClipboardFormats(0);
            while format != 0 {
                if !NON_HGLOBAL_FORMATS.contains(&format) {
                    let handle = GetClipboardData(format);
                    if !handle.is_null() {
                        let size = GlobalSize(handle);
                        let ptr = GlobalLock(handle) as *const u8;
                        if !ptr.is_null() {
                            out.push((format, std::slice::from_raw_parts(ptr, size).to_vec()));
                            GlobalUnlock(handle);
                        }
                    }
                }
                format = EnumClipboardFormats(format);
            }
        }
        Snapshot(out)
    }

    pub fn write_text_private(text: &str) -> Result<(), String> {
        let _guard = open().ok_or_else(|| "剪贴板被其他程序占用".to_string())?;
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
        unsafe {
            EmptyClipboard();
            if !set_bytes(CF_UNICODETEXT, bytes) {
                return Err("写入剪贴板失败".to_string());
            }
            mark_private();
        }
        Ok(())
    }

    pub fn restore(snapshot: &Snapshot) {
        let Some(_guard) = open() else {
            return;
        };
        unsafe {
            EmptyClipboard();
            for (format, bytes) in &snapshot.0 {
                set_bytes(*format, bytes);
            }
            // Restoring the user's own content must not create a duplicate history entry.
            mark_private();
        }
    }
}

fn wait_modifiers_released(max_wait: Duration) {
    let start = Instant::now();
    let mods: [VIRTUAL_KEY; 9] = [
        VK_CONTROL,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_SHIFT,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_MENU,
        VK_LMENU,
        VK_RMENU,
    ];
    while start.elapsed() < max_wait {
        let any_down = unsafe {
            mods.iter()
                .any(|&vk| (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0)
        };
        if !any_down {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

const VK_V: VIRTUAL_KEY = 0x56;
const VK_LEFT_WIN: VIRTUAL_KEY = 0x5B;
const VK_RIGHT_WIN: VIRTUAL_KEY = 0x5C;
const VK_CAPS_LOCK: VIRTUAL_KEY = 0x14;
const KEYEVENTF_EXTENDED: u32 = 0x0001;

/// Modifiers that would turn Ctrl+V into something else. Ctrl itself is not
/// listed: a held Ctrl still yields Ctrl+V.
const STRAY_MODIFIERS: [VIRTUAL_KEY; 6] = [
    VK_LMENU,
    VK_RMENU,
    VK_LSHIFT,
    VK_RSHIFT,
    VK_LEFT_WIN,
    VK_RIGHT_WIN,
];

fn async_key_down(vk: VIRTUAL_KEY) -> bool {
    (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
}

fn modifier_name(vk: VIRTUAL_KEY) -> &'static str {
    match vk {
        VK_LCONTROL => "LCtrl",
        VK_RCONTROL => "RCtrl",
        VK_LSHIFT => "LShift",
        VK_RSHIFT => "RShift",
        VK_LMENU => "LAlt",
        VK_RMENU => "RAlt",
        VK_LEFT_WIN => "LWin",
        VK_RIGHT_WIN => "RWin",
        _ => "?",
    }
}

fn held_modifier_names<F: Fn(VIRTUAL_KEY) -> bool>(is_down: F) -> Vec<&'static str> {
    [VK_LCONTROL, VK_RCONTROL]
        .into_iter()
        .chain(STRAY_MODIFIERS)
        .filter(|&vk| is_down(vk))
        .map(modifier_name)
        .collect()
}

fn stray_modifiers<F: Fn(VIRTUAL_KEY) -> bool>(is_down: F) -> Vec<VIRTUAL_KEY> {
    STRAY_MODIFIERS.into_iter().filter(|&vk| is_down(vk)).collect()
}

/// Ctrl down, then the stray modifiers' releases, then V, then Ctrl up.
/// Releasing Alt/Win while Ctrl is down keeps Windows from treating it as a
/// lone Alt or Win tap (menu bar / Start menu).
fn paste_key_sequence(stray: &[VIRTUAL_KEY]) -> Vec<(VIRTUAL_KEY, u32)> {
    let mut seq = vec![(VK_CONTROL, 0)];
    for &vk in stray {
        let ext = if matches!(vk, VK_RMENU | VK_LEFT_WIN | VK_RIGHT_WIN) {
            KEYEVENTF_EXTENDED
        } else {
            0
        };
        seq.push((vk, KEYEVENTF_KEYUP | ext));
    }
    seq.push((VK_V, 0));
    seq.push((VK_V, KEYEVENTF_KEYUP));
    seq.push((VK_CONTROL, KEYEVENTF_KEYUP));
    seq
}

fn key_input(vk: VIRTUAL_KEY, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: NEATSAY_EXTRA_INFO,
            },
        },
    }
}

#[cfg_attr(debug_assertions, allow(dead_code))]
pub fn is_autostart_enabled() -> bool {
    crate::install_ops::is_autostart_enabled()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("读取程序路径失败: {e}"))?;
        crate::install_ops::set_autostart_for_exe(&exe, true)
    } else {
        crate::install_ops::set_autostart_for_exe(std::path::Path::new(""), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_name_from_path_lowercases_and_strips_dir() {
        assert_eq!(
            exe_name_from_path(r"C:\Program Files\Tencent\WeChat\WeChat.exe"),
            Some("wechat.exe".to_string())
        );
        assert_eq!(exe_name_from_path(""), None);
        assert_eq!(exe_name_from_path(r"C:\x\notes"), None);
    }

    #[test]
    fn multi_key_chord_supports_right_ctrl_plus_right_shift() {
        let chord = vec![0xA3_u32, 0xA1_u32]; // Right Ctrl + Right Shift
        let pressed = KeyBitset::new();

        // Only Right Ctrl -> not satisfied
        pressed.set(0xA3);
        assert!(!is_chord_satisfied(&chord, |k| pressed.is_down(k)));

        // Left Shift + Right Ctrl -> still not satisfied (side-specific!)
        pressed.set(0xA0);
        assert!(!is_chord_satisfied(&chord, |k| pressed.is_down(k)));

        // Add Right Shift -> satisfied
        pressed.set(0xA1);
        assert!(is_chord_satisfied(&chord, |k| pressed.is_down(k)));
        assert!(key_belongs_to_chord(&chord, 0xA3));
        assert!(key_belongs_to_chord(&chord, 0xA1));
        assert!(!key_belongs_to_chord(&chord, 0xA0));

        // Release Right Ctrl -> no longer satisfied
        pressed.clear(0xA3);
        assert!(!is_chord_satisfied(&chord, |k| pressed.is_down(k)));
    }

    #[test]
    fn generic_alt_plus_space_matches_either_alt() {
        let chord = vec![0x12_u32, 0x20_u32]; // Generic Alt + Space
        let pressed = KeyBitset::new();
        pressed.set(0xA4); // Left Alt
        pressed.set(0x20); // Space
        assert!(is_chord_satisfied(&chord, |k| pressed.is_down(k)));
        assert!(key_belongs_to_chord(&chord, 0xA5));
    }

    #[test]
    fn autostart_command_quotes_exe_and_appends_flag() {
        let cmd = crate::install_ops::autostart_command(std::path::Path::new(r"C:\Program Files\NeatSay\neatsay.exe"));
        assert_eq!(cmd, "\"C:\\Program Files\\NeatSay\\neatsay.exe\" --autostart");
    }

    #[test]
    fn compute_overlay_rect_handles_primary_negative_monitor_and_clamping() {
        // Primary 1920x1040 work area
        assert_eq!(
            compute_overlay_rect(0, 0, 1920, 1040, 360, 100),
            (780, 940, 360, 100)
        );
        // Secondary monitor to the left with negative X coordinates
        assert_eq!(
            compute_overlay_rect(-1920, 0, 0, 1080, 640, 100),
            (-1280, 980, 640, 100)
        );
        // Narrow display clamps width/height cleanly
        assert_eq!(
            compute_overlay_rect(0, 0, 480, 80, 640, 100),
            (0, 0, 480, 80)
        );
    }

    fn test_runtime(
        keys: Vec<u32>,
        mode: TriggerMode,
    ) -> (HotkeyController, mpsc::Receiver<HotkeyEvent>) {
        let (tx, rx) = mpsc::channel();
        let runtime = Arc::new(HookRuntime {
            keys: Mutex::new(keys),
            mode: Mutex::new(mode),
            paused: AtomicBool::new(false),
            active: AtomicBool::new(false),
            pause_gen: AtomicU64::new(0),
            chord_active: AtomicBool::new(false),
            pressed_keys: KeyBitset::new(),
            swallowed_keys: KeyBitset::new(),
            swallowed_down_ms: std::array::from_fn(|_| AtomicU32::new(0)),
            style_keys_enabled: AtomicBool::new(false),
            listening: AtomicBool::new(false),
            tx,
        });
        (HotkeyController { runtime }, rx)
    }

    fn style_events(rx: &mpsc::Receiver<HotkeyEvent>) -> Vec<HotkeyEvent> {
        rx.try_iter()
            .filter(|e| matches!(e, HotkeyEvent::SelectSlot(_)))
            .collect()
    }

    #[test]
    fn digit_selects_style_while_listening() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_style_keys_enabled(true);
        ctrl.set_listening(true);
        let rt = &ctrl.runtime;
        assert!(handle_key_event(rt, 0x33, true, false, 1000, |_| false));
        assert!(handle_key_event(rt, 0x33, false, true, 1050, |_| false));
        assert_eq!(style_events(&rx), vec![HotkeyEvent::SelectSlot(2)]);
    }

    #[test]
    fn digits_pass_through_when_not_listening() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_style_keys_enabled(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0x31, true, false, 1000, |_| false));
        assert!(!handle_key_event(rt, 0x31, false, true, 1050, |_| false));
        assert!(style_events(&rx).is_empty());
    }

    #[test]
    fn digits_pass_through_when_disabled() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0x31, true, false, 1000, |_| false));
        assert!(!handle_key_event(rt, 0x31, false, true, 1050, |_| false));
        assert!(style_events(&rx).is_empty());
    }

    #[test]
    fn digit_in_chord_is_not_a_style_key() {
        let (ctrl, rx) = test_runtime(vec![0xA2, 0x31], TriggerMode::Hold);
        ctrl.set_style_keys_enabled(true);
        ctrl.set_listening(true);
        let rt = &ctrl.runtime;
        handle_key_event(rt, 0x31, true, false, 1000, |_| false);
        assert!(style_events(&rx).is_empty());
    }

    #[test]
    fn held_digit_autorepeat_selects_once() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_style_keys_enabled(true);
        ctrl.set_listening(true);
        let rt = &ctrl.runtime;
        for t in [1000, 1500, 1530, 1560] {
            assert!(handle_key_event(rt, 0x32, true, false, t, |_| false));
        }
        assert!(handle_key_event(rt, 0x32, false, true, 1600, |_| false));
        assert_eq!(style_events(&rx), vec![HotkeyEvent::SelectSlot(1)]);
    }

    #[test]
    fn swallowed_right_ctrl_autorepeat_does_not_double_toggle() {
        let (ctrl, rx) = test_runtime(vec![0xA3], TriggerMode::Toggle);
        let rt = &ctrl.runtime;

        // Initial press at t=1000 is swallowed, so async state stays false.
        assert!(handle_key_event(rt, 0xA3, true, false, 1000, |_| false));
        // OS auto-repeats while held: must be swallowed without re-triggering Toggle.
        for t in [1500, 1530, 1560] {
            assert!(handle_key_event(rt, 0xA3, true, false, t, |_| false));
        }
        // Release is also swallowed.
        assert!(handle_key_event(rt, 0xA3, false, true, 1600, |_| false));
        // Second real press toggles again.
        assert!(handle_key_event(rt, 0xA3, true, false, 1700, |_| false));

        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Toggle, HotkeyEvent::Toggle]);
    }

    #[test]
    fn swallowed_right_ctrl_recovers_after_missed_keyup() {
        let (ctrl, rx) = test_runtime(vec![0xA3], TriggerMode::Toggle);
        let rt = &ctrl.runtime;

        assert!(handle_key_event(rt, 0xA3, true, false, 1000, |_| false));
        // Key-up missed; next press arrives past SWALLOWED_REPEAT_WINDOW_MS.
        assert!(handle_key_event(rt, 0xA3, true, false, 3000, |_| false));

        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Toggle, HotkeyEvent::Toggle]);
    }

    #[test]
    fn keyup_passes_through_when_system_already_saw_the_key_down() {
        // Holding Right Alt (hold-to-talk). Our first press is swallowed.
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        let rt = &ctrl.runtime;
        assert!(handle_key_event(rt, 0xA5, true, false, 1000, |_| false));
        // One auto-repeat slips past the hook (LowLevelHooksTimeout under load, or
        // the hook was being re-installed): the system now believes Right Alt is down.
        let system_sees_down = |k: u32| k == 0xA5;
        // The hook is back and keeps swallowing repeats inside the repeat window.
        assert!(handle_key_event(rt, 0xA5, true, false, 1400, system_sees_down));
        // The release must reach the system, otherwise Alt stays stuck down
        // system-wide and every later keystroke turns into Alt+key.
        assert!(!handle_key_event(rt, 0xA5, false, true, 1450, system_sees_down));

        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Start, HotkeyEvent::Stop]);
    }

    #[test]
    fn paste_releases_stuck_alt_inside_a_clean_ctrl_v() {
        // System believes Right Alt and Right Ctrl are down (stuck or held).
        let stray = stray_modifiers(|vk| vk == VK_RMENU || vk == VK_RCONTROL);
        // Ctrl is not stray: a held Ctrl still yields Ctrl+V.
        assert_eq!(stray, vec![VK_RMENU]);

        let seq = paste_key_sequence(&stray);
        assert_eq!(
            seq,
            vec![
                (VK_CONTROL, 0),
                (VK_RMENU, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDED),
                (VK_V, 0),
                (VK_V, KEYEVENTF_KEYUP),
                (VK_CONTROL, KEYEVENTF_KEYUP),
            ]
        );
        // Nothing stuck: plain Ctrl+V, unchanged from before.
        assert_eq!(paste_key_sequence(&stray_modifiers(|_| false)).len(), 4);
        assert_eq!(
            held_modifier_names(|vk| vk == VK_RMENU || vk == VK_RCONTROL),
            vec!["RCtrl", "RAlt"]
        );
    }

    #[test]
    fn update_binding_unpauses_hotkey_immediately() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Toggle);
        ctrl.set_paused(true);
        assert!(ctrl.is_paused());
        assert!(!handle_key_event(&ctrl.runtime, 0xA3, true, false, 1000, |_| false));
        assert!(rx.try_iter().next().is_none());

        ctrl.update_binding(
            HotkeyBinding {
                keys: vec![0xA3],
                vk_code: 0xA3,
                ctrl: false,
                alt: false,
                shift: false,
                label: "右 Ctrl".to_string(),
            },
            TriggerMode::Toggle,
        );
        assert!(!ctrl.is_paused());

        assert!(handle_key_event(&ctrl.runtime, 0xA3, true, false, 1100, |_| false));
        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Toggle]);
    }
}

/// Milliseconds since the last keyboard or mouse input anywhere in the session.
pub fn system_idle_ms() -> u64 {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: `info` is a properly sized LASTINPUTINFO.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return 0;
    }
    // Both tick counts wrap every ~49.7 days; wrapping_sub stays correct across it.
    unsafe { GetTickCount() }.wrapping_sub(info.dwTime) as u64
}

/// Blocks until process `pid` exits or `timeout_ms` passes.
pub fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    // SAFETY: plain Win32 calls; the handle is closed before returning.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return; // already gone
        }
        WaitForSingleObject(handle, timeout_ms);
        CloseHandle(handle);
    }
}

// ---- capability impls -----------------------------------------------------

use super::{Autostart, Foreground, Hotkeys, Secrets, SelfUpdate, System, TextInput, Windowing};
use crate::style_select::AppIdentity;
use std::path::Path;

impl Hotkeys for super::Windows {
    type Controller = HotkeyController;
    fn start_listener(
        binding: HotkeyBinding,
        mode: TriggerMode,
    ) -> Result<(HotkeyController, mpsc::Receiver<HotkeyEvent>), String> {
        start_hotkey_listener(binding, mode)
    }
}

impl TextInput for super::Windows {
    fn paste_text_preserving_clipboard(text: &str) -> Result<String, String> {
        paste_text_preserving_clipboard(text)
    }
}

impl Foreground for super::Windows {
    fn foreground_app() -> Option<(AppIdentity, String)> {
        foreground_app()
    }
    fn app_icon_png(path: &str) -> Option<Vec<u8>> {
        extract_exe_icon_png(path)
    }
}

impl Windowing for super::Windows {
    fn prepare_webview_window(window: &WebviewWindow) {
        crate::install_ops::disable_default_context_menu(window)
    }
    fn apply_overlay_style_and_position(window: &WebviewWindow, width_logical: f64, clickable: bool) {
        apply_overlay_style_and_position(window, width_logical, clickable)
    }
    fn ensure_overlay_topmost(window: &WebviewWindow) {
        ensure_overlay_topmost(window)
    }
    fn hide_overlay_window(window: &WebviewWindow) {
        hide_overlay_window(window)
    }
}

impl Autostart for super::Windows {
    fn is_enabled() -> bool {
        is_autostart_enabled()
    }
    fn set_enabled(enabled: bool) -> Result<(), String> {
        set_autostart(enabled)
    }
}

impl Secrets for super::Windows {
    fn protect(plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        crate::storage::dpapi_protect(plain, entropy)
    }
    fn unprotect(cipher: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        crate::storage::dpapi_unprotect(cipher, entropy)
    }
}

impl System for super::Windows {
    fn system_idle_ms() -> u64 {
        system_idle_ms()
    }
    fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
        wait_for_pid_exit(pid, timeout_ms)
    }
    fn open_url(url: &str) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(0x0800_0000)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法打开浏览器: {e}"))
    }
}

impl SelfUpdate for super::Windows {
    fn swap_in(current_exe: &Path, new_exe: &Path) -> Result<(), String> {
        crate::updater::apply::swap_exe(current_exe, new_exe)
    }
    fn undo_swap(current_exe: &Path) -> Result<(), String> {
        crate::updater::apply::undo_swap(current_exe)
    }
    fn discard_backup(current_exe: &Path) {
        let _ = std::fs::remove_file(crate::updater::apply::old_exe_path(current_exe));
    }
    fn record_installed_version(version: &str, current_exe: &Path) {
        let size = std::fs::metadata(current_exe).map(|m| m.len()).unwrap_or(0);
        let _ = crate::install_ops::update_registry_version(version, size);
    }
}

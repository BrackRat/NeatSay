//! Global hotkey: a low-level keyboard hook on its own thread.

use crate::platform::{HotkeyControl, HotkeyEvent};
use crate::models::{HotkeyBinding, TriggerMode};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::{GetLastError, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, SetTimer, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
    HC_ACTION, KBDLLHOOKSTRUCT, MSG,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
};
use super::NEATSAY_EXTRA_INFO;
use crate::platform::hotkey_logic::*;

const HOOK_REFRESH_MS: u32 = 3000;
const PAUSE_MAX: Duration = Duration::from_secs(20);
/// Covers Windows' max 1000 ms repeat delay while recovering quickly from missed key-ups.
const SWALLOWED_REPEAT_WINDOW_MS: u32 = 1200;
/// Hold duration at or above which `TriggerMode::Auto` treats a press as hold-to-talk.
const AUTO_HOLD_THRESHOLD_MS: u32 = 350;


struct HookRuntime {
    keys: Mutex<Vec<u32>>,
    mode: Mutex<TriggerMode>,
    paused: AtomicBool,
    active: AtomicBool,
    pause_gen: AtomicU64,
    chord_active: AtomicBool,
    chord_down_ms: AtomicU32,
    auto_stop_on_up: AtomicBool,
    pressed_keys: KeyBitset,
    swallowed_keys: KeyBitset,
    swallowed_down_ms: [AtomicU32; 256],
    /// Setting: keys 1-4 switch the polish style while listening.
    style_keys_enabled: AtomicBool,
    /// A recording is in progress (not polishing), so style keys apply.
    listening: AtomicBool,
    /// Right Shift went down while listening and no other key has since.
    flip_armed: AtomicBool,
    /// An agent is ready: without one, right Shift is left alone.
    flip_enabled: AtomicBool,
    tx: mpsc::Sender<HotkeyEvent>,
}

/// Right Shift: tapped while listening, it flips dictation and agent.
const VK_RSHIFT: u32 = 0xA1;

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

    fn set_flip_enabled(&self, enabled: bool) {
        self.runtime.flip_enabled.store(enabled, Ordering::SeqCst);
    }

}

impl HotkeyController {
    fn reset_state(&self) {
        self.runtime.chord_active.store(false, Ordering::SeqCst);
        self.runtime.auto_stop_on_up.store(false, Ordering::SeqCst);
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
        chord_down_ms: AtomicU32::new(0),
        auto_stop_on_up: AtomicBool::new(false),
        pressed_keys: KeyBitset::new(),
        swallowed_keys: KeyBitset::new(),
        swallowed_down_ms: std::array::from_fn(|_| AtomicU32::new(0)),
        style_keys_enabled: AtomicBool::new(false),
        listening: AtomicBool::new(false),
        flip_armed: AtomicBool::new(false),
        flip_enabled: AtomicBool::new(false),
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

        // A right-Shift tap while listening flips dictation and agent. Both its down and
        // up are swallowed, so the app in front (and its IME's 中/英 toggle) never sees
        // it. Any other key in between, except the held hotkey's auto-repeat, cancels it.
        // A key the system saw go down (held from before listening) reads as down during
        // its repeats; it's left alone. Our own swallowed press never reads as down.
        if vk == VK_RSHIFT
            && rt.listening.load(Ordering::Relaxed)
            && rt.flip_enabled.load(Ordering::Relaxed)
            && !key_belongs_to_chord(&keys, vk)
            && !async_is_down(vk)
        {
            let repeat = rt.swallowed_keys.is_down(vk)
                && is_within_repeat_window(rt.swallowed_down_ms[vk as usize].load(Ordering::Relaxed), time_ms);
            if !repeat {
                rt.flip_armed.store(true, Ordering::Relaxed);
            }
            rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
            rt.swallowed_keys.set(vk);
            return true;
        }
        if vk != VK_RSHIFT && !key_belongs_to_chord(&keys, vk) {
            rt.flip_armed.store(false, Ordering::Relaxed);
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
                    TriggerMode::Auto => {
                        rt.chord_down_ms.store(time_ms, Ordering::Relaxed);
                        rt.auto_stop_on_up
                            .store(!rt.listening.load(Ordering::Relaxed), Ordering::Relaxed);
                        let _ = rt.tx.send(HotkeyEvent::Toggle);
                    }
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
        if vk == VK_RSHIFT && rt.flip_armed.swap(false, Ordering::Relaxed) {
            let _ = rt.tx.send(HotkeyEvent::FlipMode);
        }
        rt.pressed_keys.clear(vk);
        if rt.chord_active.load(Ordering::SeqCst)
            && key_belongs_to_chord(&keys, vk)
            && !is_chord_satisfied(&keys, |k| rt.pressed_keys.is_down(k))
        {
            rt.chord_active.store(false, Ordering::SeqCst);
            match mode {
                TriggerMode::Hold => {
                    let _ = rt.tx.send(HotkeyEvent::Stop);
                }
                TriggerMode::Auto => {
                    let should_stop = rt.auto_stop_on_up.swap(false, Ordering::Relaxed)
                        && time_ms.wrapping_sub(rt.chord_down_ms.load(Ordering::Relaxed))
                            >= AUTO_HOLD_THRESHOLD_MS;
                    if should_stop {
                        let _ = rt.tx.send(HotkeyEvent::Stop);
                    }
                }
                TriggerMode::Toggle => {}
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

#[cfg(test)]
mod tests {
    use super::*;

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
            chord_down_ms: AtomicU32::new(0),
            auto_stop_on_up: AtomicBool::new(false),
            pressed_keys: KeyBitset::new(),
            swallowed_keys: KeyBitset::new(),
            swallowed_down_ms: std::array::from_fn(|_| AtomicU32::new(0)),
            style_keys_enabled: AtomicBool::new(false),
            listening: AtomicBool::new(false),
            flip_armed: AtomicBool::new(false),
            flip_enabled: AtomicBool::new(false),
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

    fn flips(rx: &mpsc::Receiver<HotkeyEvent>) -> usize {
        rx.try_iter().filter(|e| matches!(e, HotkeyEvent::FlipMode)).count()
    }

    #[test]
    fn right_shift_held_before_listening_ignores_its_autorepeat() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0xA1, true, false, 1000, |_| false));
        ctrl.set_listening(true);
        // The system saw the press, so the key reads as down during its repeats.
        for t in [1500, 1530, 1560] {
            assert!(!handle_key_event(rt, 0xA1, true, false, t, |_| true));
        }
        assert!(!handle_key_event(rt, 0xA1, false, true, 1600, |_| true));
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn right_shift_passes_through_when_no_agent_is_ready() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0xA1, true, false, 1000, |_| false));
        assert!(!handle_key_event(rt, 0xA1, false, true, 1080, |_| false));
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn right_shift_tap_flips_while_listening() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(handle_key_event(rt, 0xA1, true, false, 1000, |_| false));
        assert!(handle_key_event(rt, 0xA1, false, true, 1080, |_| false));
        assert_eq!(flips(&rx), 1);
    }

    #[test]
    fn right_shift_passes_through_when_not_listening() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0xA1, true, false, 1000, |_| false));
        assert!(!handle_key_event(rt, 0xA1, false, true, 1080, |_| false));
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn right_shift_with_another_key_between_is_not_a_flip() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(handle_key_event(rt, 0xA1, true, false, 1000, |_| false));
        assert!(!handle_key_event(rt, 0x41, true, false, 1040, |_| false));
        assert!(!handle_key_event(rt, 0x41, false, true, 1070, |_| false));
        assert!(handle_key_event(rt, 0xA1, false, true, 1100, |_| false));
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn right_shift_held_before_listening_is_left_alone() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0xA1, true, false, 1000, |_| false));
        ctrl.set_listening(true);
        assert!(!handle_key_event(rt, 0xA1, false, true, 1500, |_| true));
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn right_shift_autorepeat_flips_once() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        for t in [1000, 1500, 1530] {
            assert!(handle_key_event(rt, 0xA1, true, false, t, |_| false));
        }
        assert!(handle_key_event(rt, 0xA1, false, true, 1600, |_| false));
        assert_eq!(flips(&rx), 1);
    }

    #[test]
    fn held_hotkey_autorepeat_does_not_cancel_the_tap() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(handle_key_event(rt, 0xA1, true, false, 1000, |_| false));
        handle_key_event(rt, 0xA5, true, false, 1030, |_| false);
        assert!(handle_key_event(rt, 0xA1, false, true, 1080, |_| false));
        assert_eq!(flips(&rx), 1);
    }

    #[test]
    fn right_shift_in_chord_is_not_a_flip_key() {
        let (ctrl, rx) = test_runtime(vec![0xA1, 0x41], TriggerMode::Hold);
        ctrl.set_listening(true);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        handle_key_event(rt, 0xA1, true, false, 1000, |_| false);
        handle_key_event(rt, 0xA1, false, true, 1080, |_| false);
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn auto_short_press_toggles_and_second_press_does_not_double_stop() {
        let (ctrl, rx) = test_runtime(vec![0xA3], TriggerMode::Auto);
        let rt = &ctrl.runtime;

        // Short press (< AUTO_HOLD_THRESHOLD_MS): Toggle on down, nothing on up.
        assert!(handle_key_event(rt, 0xA3, true, false, 1000, |_| false));
        ctrl.set_listening(true);
        assert!(handle_key_event(rt, 0xA3, false, true, 1200, |_| false));

        // Second press while already listening (even if held past threshold):
        // Toggle stops recording on down; release must not emit a duplicate Stop.
        assert!(handle_key_event(rt, 0xA3, true, false, 2000, |_| false));
        assert!(handle_key_event(rt, 0xA3, true, false, 2500, |_| false));
        assert!(handle_key_event(rt, 0xA3, false, true, 2600, |_| false));

        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Toggle, HotkeyEvent::Toggle]);
    }

    #[test]
    fn auto_long_press_stops_on_release_even_across_autorepeat_and_wraparound() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Auto);
        let rt = &ctrl.runtime;

        // Start near u32::MAX to verify wraparound arithmetic.
        let down = u32::MAX - 100;
        assert!(handle_key_event(rt, 0xA5, true, false, down, |_| false));
        ctrl.set_listening(true);
        // OS auto-repeat must not reset chord_down_ms.
        assert!(handle_key_event(
            rt,
            0xA5,
            true,
            false,
            down.wrapping_add(300),
            |_| false
        ));
        // Release after 400 ms (>= 350 ms) emits Stop.
        assert!(handle_key_event(
            rt,
            0xA5,
            false,
            true,
            down.wrapping_add(400),
            |_| false
        ));

        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Toggle, HotkeyEvent::Stop]);
    }
}

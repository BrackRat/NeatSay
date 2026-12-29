//! Global hotkey: a low-level keyboard hook on its own thread.

use crate::platform::{HotkeyControl, HotkeyEvent};
use crate::models::{HotkeyBinding, TriggerMode};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::{GetLastError, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    KillTimer, SetTimer, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HC_ACTION,
    KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_TIMER,
};
use super::NEATSAY_EXTRA_INFO;
use crate::platform::hotkey_logic::*;

const HOOK_REFRESH_MS: u32 = 3000;
const PAUSE_MAX: Duration = Duration::from_secs(20);
/// Covers Windows' max 1000 ms repeat delay while recovering quickly from missed key-ups.
const SWALLOWED_REPEAT_WINDOW_MS: u32 = 1200;
/// Hold duration at or above which `TriggerMode::Auto` treats a press as hold-to-talk.
const AUTO_HOLD_THRESHOLD_MS: u32 = 350;
/// Grace window before a pure-modifier hotkey starts recording in Hold/Auto mode,
/// giving system combos like Alt+Tab / Alt+F4 / Alt+Ctrl+A time to press their next key.
const PURE_MODIFIER_HOLD_GRACE_MS: u32 = 160;
/// Unassigned VK injected with `NEATSAY_EXTRA_INFO` to cancel Windows' solo-Alt menu bar focus.
const VK_ALT_MENU_MASK: u16 = 0xE8;


struct HookRuntime {
    keys: Mutex<Vec<u32>>,
    mode: Mutex<TriggerMode>,
    paused: AtomicBool,
    active: AtomicBool,
    pause_gen: AtomicU64,
    chord_active: AtomicBool,
    chord_down_ms: AtomicU32,
    auto_stop_on_up: AtomicBool,
    /// A pure-modifier chord went down cleanly (no extra modifiers) and was passed through;
    /// waiting for clean release (Toggle/Auto tap) or the grace timer (Hold/Auto hold).
    pending_modifier_chord: AtomicBool,
    pending_down_ms: AtomicU32,
    /// Active one-shot Win32 timer ID on the hook thread (0 = none).
    grace_timer_id: AtomicUsize,
    /// True while Windows' synthetic LCtrl (scanCode 0x21D) for AltGr is held.
    altgr_ctrl_down: AtomicBool,
    pressed_keys: KeyBitset,
    swallowed_keys: KeyBitset,
    swallowed_down_ms: [AtomicU32; 256],
    /// Setting: keys 1-4 switch the polish style while listening.
    style_keys_enabled: AtomicBool,
    /// A recording is in progress (not polishing), so style keys apply.
    listening: AtomicBool,
    /// Flip key went down while listening and no other key has since.
    flip_armed: AtomicBool,
    /// An agent is ready: without one, the flip key is left alone.
    flip_enabled: AtomicBool,
    /// Virtual-key code that flips dictation and agent while listening (default: Right Shift).
    flip_vk: AtomicU32,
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

    fn set_flip_vk(&self, vk: u32) {
        self.runtime.flip_vk.store(vk, Ordering::SeqCst);
        self.runtime.flip_armed.store(false, Ordering::SeqCst);
    }

}

impl HotkeyController {
    fn reset_state(&self) {
        self.runtime.chord_active.store(false, Ordering::SeqCst);
        self.runtime.auto_stop_on_up.store(false, Ordering::SeqCst);
        self.runtime.pending_modifier_chord.store(false, Ordering::SeqCst);
        self.runtime.flip_armed.store(false, Ordering::SeqCst);
        self.runtime.altgr_ctrl_down.store(false, Ordering::SeqCst);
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
        pending_modifier_chord: AtomicBool::new(false),
        pending_down_ms: AtomicU32::new(0),
        grace_timer_id: AtomicUsize::new(0),
        altgr_ctrl_down: AtomicBool::new(false),
        pressed_keys: KeyBitset::new(),
        swallowed_keys: KeyBitset::new(),
        swallowed_down_ms: std::array::from_fn(|_| AtomicU32::new(0)),
        style_keys_enabled: AtomicBool::new(false),
        listening: AtomicBool::new(false),
        flip_armed: AtomicBool::new(false),
        flip_enabled: AtomicBool::new(false),
        flip_vk: AtomicU32::new(VK_RSHIFT),
        tx,
    });
    let _ = HOOK_RUNTIME.set(runtime.clone());
    let diag_tx = runtime.tx.clone();
    let loop_rt = runtime.clone();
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
        let refresh_timer_id = SetTimer(std::ptr::null_mut(), 0, HOOK_REFRESH_MS, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER {
                if msg.wParam == refresh_timer_id {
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
                let grace_id = loop_rt.grace_timer_id.load(Ordering::SeqCst);
                if grace_id != 0 && msg.wParam == grace_id {
                    cancel_grace_timer(&loop_rt);
                    if handle_grace_timeout(&loop_rt, |k| {
                        (GetAsyncKeyState(k as i32) as u16 & 0x8000) != 0
                    }) {
                        send_alt_menu_mask();
                    }
                    continue;
                }
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        cancel_grace_timer(&loop_rt);
        UnhookWindowsHookEx(hook);
    });

    Ok((HotkeyController { runtime }, rx))
}

unsafe fn cancel_grace_timer(rt: &HookRuntime) {
    let id = rt.grace_timer_id.swap(0, Ordering::SeqCst);
    if id != 0 {
        KillTimer(std::ptr::null_mut(), id);
    }
}

unsafe fn start_grace_timer(rt: &HookRuntime) {
    cancel_grace_timer(rt);
    let id = SetTimer(std::ptr::null_mut(), 0, PURE_MODIFIER_HOLD_GRACE_MS, None);
    if id != 0 {
        rt.grace_timer_id.store(id, Ordering::SeqCst);
    }
}

unsafe fn send_alt_menu_mask() {
    let make = |w_vk: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: w_vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: NEATSAY_EXTRA_INFO,
            },
        },
    };
    let inputs = [make(VK_ALT_MENU_MASK, 0), make(VK_ALT_MENU_MASK, KEYEVENTF_KEYUP)];
    SendInput(
        inputs.len() as u32,
        inputs.as_ptr(),
        std::mem::size_of::<INPUT>() as i32,
    );
}

/// Atomically injects `[0xE8 down, 0xE8 up, vk up]` so the foreground app sees
/// the mask key *before* Alt is released (suppressing Windows' menu-bar focus).
unsafe fn send_alt_menu_mask_and_release(vk: u32) {
    let make = |w_vk: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: w_vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: NEATSAY_EXTRA_INFO,
            },
        },
    };
    let up_flags = if vk == 0xA5 {
        KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY
    } else {
        KEYEVENTF_KEYUP
    };
    let inputs = [
        make(VK_ALT_MENU_MASK, 0),
        make(VK_ALT_MENU_MASK, KEYEVENTF_KEYUP),
        make(vk as u16, up_flags),
    ];
    SendInput(
        inputs.len() as u32,
        inputs.as_ptr(),
        std::mem::size_of::<INPUT>() as i32,
    );
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        if let Some(rt) = HOOK_RUNTIME.get() {
            let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
            if kb.dwExtraInfo != NEATSAY_EXTRA_INFO {
                let msg = wparam as u32;
                let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                if kb.vkCode == 0xA2 {
                    if is_down {
                        // On AltGr layouts Windows injects a synthetic LCtrl (scanCode 0x21D)
                        // right before Right Alt; remember it so Right Alt isn't rejected.
                        rt.altgr_ctrl_down.store(kb.scanCode == 0x21D, Ordering::Relaxed);
                    } else if is_up {
                        rt.altgr_ctrl_down.store(false, Ordering::Relaxed);
                    }
                }
                let outcome = handle_key_event(rt, kb.vkCode, is_down, is_up, kb.time, |k| {
                    (GetAsyncKeyState(k as i32) as u16 & 0x8000) != 0
                });
                if outcome.cancel_grace_timer {
                    cancel_grace_timer(rt);
                }
                if outcome.start_grace_timer {
                    start_grace_timer(rt);
                }
                if outcome.mask_alt_menu {
                    if is_up {
                        // Swallow physical Alt UP and re-emit it after 0xE8 so the
                        // foreground app receives 0xE8 before WM_SYSKEYUP(Alt).
                        send_alt_menu_mask_and_release(kb.vkCode);
                        return 1;
                    }
                    send_alt_menu_mask();
                }
                // With a NeatSay window in front, the hook still acts on the key but
                // lets it through, so the window's own listener (App.tsx →
                // trigger_webview_hotkey) sees it too; the backend drops whichever of
                // the two triggers comes second. This keeps the hotkey working in our
                // own window even if security software hides those keys from the hook,
                // or if focus sits on the overlay rather than the main window.
                // Esc stays swallowed: it is only acted on while recording.
                if outcome.swallow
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

#[derive(Debug, Default, PartialEq, Eq)]
struct KeyOutcome {
    swallow: bool,
    start_grace_timer: bool,
    cancel_grace_timer: bool,
    mask_alt_menu: bool,
}

fn cancel_pending(rt: &HookRuntime, outcome: &mut KeyOutcome) {
    if rt.pending_modifier_chord.swap(false, Ordering::SeqCst) {
        outcome.cancel_grace_timer = true;
    }
}

fn extra_modifier_down<F>(rt: &HookRuntime, keys: &[u32], async_is_down: &F) -> bool
where
    F: Fn(u32) -> bool,
{
    let ignore_altgr_ctrl =
        chord_contains_alt(keys) && rt.altgr_ctrl_down.load(Ordering::Relaxed);
    has_extra_modifiers(keys, |k| {
        if k == 0xA2 && ignore_altgr_ctrl {
            return false;
        }
        async_is_down(k)
    })
}

/// Called when the pure-modifier hold grace timer expires on the hook thread.
/// Returns `true` if an Alt menu-mask key should be injected.
fn handle_grace_timeout<F>(rt: &HookRuntime, async_is_down: F) -> bool
where
    F: Fn(u32) -> bool,
{
    if rt.paused.load(Ordering::Relaxed) || !rt.pending_modifier_chord.load(Ordering::SeqCst) {
        return false;
    }
    let keys = rt.keys.lock().map(|g| g.clone()).unwrap_or_default();
    let mode = rt.mode.lock().map(|g| *g).unwrap_or(TriggerMode::Hold);
    if !is_modifier_only_chord(&keys)
        || !is_chord_satisfied(&keys, |k| rt.pressed_keys.is_down(k) && async_is_down(k))
        || extra_modifier_down(rt, &keys, &async_is_down)
    {
        rt.pending_modifier_chord.store(false, Ordering::SeqCst);
        return false;
    }
    if !rt.pending_modifier_chord.swap(false, Ordering::SeqCst) {
        return false;
    }
    if !rt.chord_active.swap(true, Ordering::SeqCst) {
        match mode {
            TriggerMode::Auto => {
                rt.chord_down_ms
                    .store(rt.pending_down_ms.load(Ordering::Relaxed), Ordering::Relaxed);
                rt.auto_stop_on_up
                    .store(!rt.listening.load(Ordering::Relaxed), Ordering::Relaxed);
                let _ = rt.tx.send(HotkeyEvent::Toggle);
            }
            TriggerMode::Hold => {
                let _ = rt.tx.send(HotkeyEvent::Start);
            }
            TriggerMode::Toggle => {
                rt.chord_active.store(false, Ordering::SeqCst);
                return false;
            }
        }
        return chord_contains_alt(&keys);
    }
    false
}

/// Processes one low-level keyboard event and returns the hook side effects to apply.
fn handle_key_event<F>(
    rt: &HookRuntime,
    vk: u32,
    is_down: bool,
    is_up: bool,
    time_ms: u32,
    async_is_down: F,
) -> KeyOutcome
where
    F: Fn(u32) -> bool,
{
    let mut outcome = KeyOutcome::default();
    if rt.paused.load(Ordering::Relaxed) || (!is_down && !is_up) {
        return outcome;
    }

    let keys = rt.keys.lock().map(|g| g.clone()).unwrap_or_default();
    let mode = rt.mode.lock().map(|g| *g).unwrap_or(TriggerMode::Hold);

    if is_down {
        if vk == VK_ESCAPE as u32 && rt.active.load(Ordering::Relaxed) {
            cancel_pending(rt, &mut outcome);
            let repeat = rt.swallowed_keys.is_down(vk)
                && (vk as usize) < 256
                && is_within_repeat_window(
                    rt.swallowed_down_ms[vk as usize].load(Ordering::Relaxed),
                    time_ms,
                );
            if !repeat {
                let _ = rt.tx.send(HotkeyEvent::Cancel);
            }
            if (vk as usize) < 256 {
                rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
            }
            rt.swallowed_keys.set(vk);
            outcome.swallow = true;
            return outcome;
        }

        // A right-Shift tap while listening flips dictation and agent. Both its down and
        // up are swallowed, so the app in front (and its IME's 中/英 toggle) never sees
        // it. Any other key in between, except the held hotkey's auto-repeat, cancels it.
        // A key the system saw go down (held from before listening) reads as down during
        // its repeats; it's left alone. Our own swallowed press never reads as down.
        let flip_vk = rt.flip_vk.load(Ordering::Relaxed);
        if flip_vk != 0
            && vk == flip_vk
            && rt.listening.load(Ordering::Relaxed)
            && rt.flip_enabled.load(Ordering::Relaxed)
            && !key_belongs_to_chord(&keys, vk)
            && !async_is_down(vk)
        {
            cancel_pending(rt, &mut outcome);
            let repeat = rt.swallowed_keys.is_down(vk)
                && (vk as usize) < 256
                && is_within_repeat_window(rt.swallowed_down_ms[vk as usize].load(Ordering::Relaxed), time_ms);
            if !repeat {
                rt.flip_armed.store(true, Ordering::Relaxed);
            }
            if (vk as usize) < 256 {
                rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
            }
            rt.swallowed_keys.set(vk);
            outcome.swallow = true;
            return outcome;
        }
        if vk != flip_vk && !key_belongs_to_chord(&keys, vk) {
            rt.flip_armed.store(false, Ordering::Relaxed);
        }

        // Keys 1-4 pick the polish style while listening. Swallowed (press and
        // release) so the app in front never sees them, e.g. no Alt+1 / Ctrl+1.
        if rt.style_keys_enabled.load(Ordering::Relaxed)
            && rt.listening.load(Ordering::Relaxed)
            && !key_belongs_to_chord(&keys, vk)
        {
            if let Some(style) = crate::style_select::digit_vk_to_slot(vk) {
                cancel_pending(rt, &mut outcome);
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
                outcome.swallow = true;
                return outcome;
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
                outcome.swallow = true;
                return outcome;
            }
            rt.swallowed_keys.clear(vk);
        }

        // The async key state is updated after the hook runs, so "up"
        // here means a fresh press rather than auto-repeat.
        let fresh = !async_is_down(vk);
        // Any fresh key outside the chord cancels a pending pure-modifier press
        // (e.g. Alt+Tab, Alt+F4, Alt+Ctrl+A) before it can trigger.
        if fresh && !key_belongs_to_chord(&keys, vk) {
            cancel_pending(rt, &mut outcome);
            // Slow Alt+Tab / Alt+F4: if a pure-Alt hotkey already fired after the grace
            // window and the user presses Tab (0x09) or F4 (0x73) while still holding Alt,
            // cancel the accidental recording and let the system shortcut proceed.
            if (vk == 0x09 || vk == 0x73)
                && is_modifier_only_chord(&keys)
                && chord_contains_alt(&keys)
                && rt.chord_active.swap(false, Ordering::SeqCst)
            {
                rt.auto_stop_on_up.store(false, Ordering::Relaxed);
                let _ = rt.tx.send(HotkeyEvent::Cancel);
            }
        }
        if fresh && key_belongs_to_chord(&keys, vk) {
            resync_chord_state(rt, &keys, vk, time_ms, &async_is_down, &mut outcome);
        }
        rt.pressed_keys.set(vk);
        if key_belongs_to_chord(&keys, vk)
            && is_chord_satisfied(&keys, |k| rt.pressed_keys.is_down(k))
        {
            // Strict modifier match: check live OS key state (not pressed_keys) so a missed
            // key-up on an extra modifier (e.g. Ctrl eaten by a screenshot tool) never sticks.
            if extra_modifier_down(rt, &keys, &async_is_down) {
                cancel_pending(rt, &mut outcome);
                return outcome;
            }
            if is_modifier_only_chord(&keys) {
                // Pure modifier hotkey (e.g. Left Alt, Right Ctrl, Right Ctrl + Right Shift):
                // let the key through to Windows so combos like Alt+Tab / Alt+F4 keep working,
                // and only fire on clean release (Toggle / Auto tap) or after the hold grace window.
                if fresh
                    && !rt.chord_active.load(Ordering::SeqCst)
                    && !rt.pending_modifier_chord.swap(true, Ordering::SeqCst)
                {
                    rt.pending_down_ms.store(time_ms, Ordering::Relaxed);
                    if matches!(mode, TriggerMode::Hold | TriggerMode::Auto) {
                        outcome.start_grace_timer = true;
                    }
                }
                return outcome;
            }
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
                outcome.swallow = true;
                return outcome;
            } else if rt.swallowed_keys.is_down(vk) {
                outcome.swallow = true;
                return outcome;
            } else {
                let _ = rt.tx.send(HotkeyEvent::Diag(format!(
                    "drop vk=0x{vk:X} chord_already_active async_down={}",
                    async_is_down(vk)
                )));
            }
        }
    }

    if is_up {
        let flip_vk = rt.flip_vk.load(Ordering::Relaxed);
        if flip_vk != 0 && vk == flip_vk && rt.flip_armed.swap(false, Ordering::Relaxed) {
            let _ = rt.tx.send(HotkeyEvent::FlipMode);
        }
        rt.pressed_keys.clear(vk);
        if key_belongs_to_chord(&keys, vk)
            && !is_chord_satisfied(&keys, |k| rt.pressed_keys.is_down(k))
            && rt.pending_modifier_chord.swap(false, Ordering::SeqCst)
        {
            outcome.cancel_grace_timer = true;
            if matches!(mode, TriggerMode::Toggle | TriggerMode::Auto) {
                let _ = rt.tx.send(HotkeyEvent::Toggle);
                outcome.mask_alt_menu = chord_contains_alt(&keys);
            }
        }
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
            outcome.swallow = true;
        }
    }

    outcome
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
    outcome: &mut KeyOutcome,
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
        cancel_pending(rt, outcome);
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
            pending_modifier_chord: AtomicBool::new(false),
            pending_down_ms: AtomicU32::new(0),
            grace_timer_id: AtomicUsize::new(0),
            altgr_ctrl_down: AtomicBool::new(false),
            pressed_keys: KeyBitset::new(),
            swallowed_keys: KeyBitset::new(),
            swallowed_down_ms: std::array::from_fn(|_| AtomicU32::new(0)),
            style_keys_enabled: AtomicBool::new(false),
            listening: AtomicBool::new(false),
            flip_armed: AtomicBool::new(false),
            flip_enabled: AtomicBool::new(false),
            flip_vk: AtomicU32::new(VK_RSHIFT),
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
        assert!(handle_key_event(rt, 0x33, true, false, 1000, |_| false).swallow);
        assert!(handle_key_event(rt, 0x33, false, true, 1050, |_| false).swallow);
        assert_eq!(style_events(&rx), vec![HotkeyEvent::SelectSlot(2)]);
    }

    #[test]
    fn digits_pass_through_when_not_listening() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_style_keys_enabled(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0x31, true, false, 1000, |_| false).swallow);
        assert!(!handle_key_event(rt, 0x31, false, true, 1050, |_| false).swallow);
        assert!(style_events(&rx).is_empty());
    }

    #[test]
    fn digits_pass_through_when_disabled() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0x31, true, false, 1000, |_| false).swallow);
        assert!(!handle_key_event(rt, 0x31, false, true, 1050, |_| false).swallow);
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
            assert!(handle_key_event(rt, 0x32, true, false, t, |_| false).swallow);
        }
        assert!(handle_key_event(rt, 0x32, false, true, 1600, |_| false).swallow);
        assert_eq!(style_events(&rx), vec![HotkeyEvent::SelectSlot(1)]);
    }

    #[test]
    fn swallowed_non_modifier_autorepeat_does_not_double_toggle() {
        // Non-modifier hotkey (F2 = 0x71) is swallowed on down and triggers immediately.
        let (ctrl, rx) = test_runtime(vec![0x71], TriggerMode::Toggle);
        let rt = &ctrl.runtime;

        assert!(handle_key_event(rt, 0x71, true, false, 1000, |_| false).swallow);
        for t in [1500, 1530, 1560] {
            assert!(handle_key_event(rt, 0x71, true, false, t, |_| false).swallow);
        }
        assert!(handle_key_event(rt, 0x71, false, true, 1600, |_| false).swallow);
        assert!(handle_key_event(rt, 0x71, true, false, 1700, |_| false).swallow);

        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Toggle, HotkeyEvent::Toggle]);
    }

    #[test]
    fn swallowed_non_modifier_recovers_after_missed_keyup() {
        let (ctrl, rx) = test_runtime(vec![0x71], TriggerMode::Toggle);
        let rt = &ctrl.runtime;

        assert!(handle_key_event(rt, 0x71, true, false, 1000, |_| false).swallow);
        // Key-up missed; next press arrives past SWALLOWED_REPEAT_WINDOW_MS.
        assert!(handle_key_event(rt, 0x71, true, false, 3000, |_| false).swallow);

        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Toggle, HotkeyEvent::Toggle]);
    }

    #[test]
    fn keyup_passes_through_when_system_already_saw_the_key_down() {
        // Holding F2 (hold-to-talk). Our first press is swallowed.
        let (ctrl, rx) = test_runtime(vec![0x71], TriggerMode::Hold);
        let rt = &ctrl.runtime;
        assert!(handle_key_event(rt, 0x71, true, false, 1000, |_| false).swallow);
        // One auto-repeat slips past the hook: the system now believes F2 is down.
        let system_sees_down = |k: u32| k == 0x71;
        assert!(handle_key_event(rt, 0x71, true, false, 1400, system_sees_down).swallow);
        // The release must reach the system so the key never stays stuck down.
        assert!(!handle_key_event(rt, 0x71, false, true, 1450, system_sees_down).swallow);

        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Start, HotkeyEvent::Stop]);
    }

    #[test]
    fn update_binding_unpauses_hotkey_immediately() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Toggle);
        ctrl.set_paused(true);
        assert!(ctrl.is_paused());
        assert!(!handle_key_event(&ctrl.runtime, 0xA3, true, false, 1000, |_| false).swallow);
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

        // Pure modifier in Toggle mode passes through and triggers on clean release.
        assert!(!handle_key_event(&ctrl.runtime, 0xA3, true, false, 1100, |_| false).swallow);
        assert!(!handle_key_event(&ctrl.runtime, 0xA3, false, true, 1160, |_| false).swallow);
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
        assert!(!handle_key_event(rt, 0xA1, true, false, 1000, |_| false).swallow);
        ctrl.set_listening(true);
        // The system saw the press, so the key reads as down during its repeats.
        for t in [1500, 1530, 1560] {
            assert!(!handle_key_event(rt, 0xA1, true, false, t, |_| true).swallow);
        }
        assert!(!handle_key_event(rt, 0xA1, false, true, 1600, |_| true).swallow);
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn right_shift_passes_through_when_no_agent_is_ready() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0xA1, true, false, 1000, |_| false).swallow);
        assert!(!handle_key_event(rt, 0xA1, false, true, 1080, |_| false).swallow);
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn right_shift_tap_flips_while_listening() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(handle_key_event(rt, 0xA1, true, false, 1000, |_| false).swallow);
        assert!(handle_key_event(rt, 0xA1, false, true, 1080, |_| false).swallow);
        assert_eq!(flips(&rx), 1);
    }

    #[test]
    fn right_shift_passes_through_when_not_listening() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0xA1, true, false, 1000, |_| false).swallow);
        assert!(!handle_key_event(rt, 0xA1, false, true, 1080, |_| false).swallow);
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn right_shift_with_another_key_between_is_not_a_flip() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(handle_key_event(rt, 0xA1, true, false, 1000, |_| false).swallow);
        assert!(!handle_key_event(rt, 0x41, true, false, 1040, |_| false).swallow);
        assert!(!handle_key_event(rt, 0x41, false, true, 1070, |_| false).swallow);
        assert!(handle_key_event(rt, 0xA1, false, true, 1100, |_| false).swallow);
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn right_shift_held_before_listening_is_left_alone() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(!handle_key_event(rt, 0xA1, true, false, 1000, |_| false).swallow);
        ctrl.set_listening(true);
        assert!(!handle_key_event(rt, 0xA1, false, true, 1500, |_| true).swallow);
        assert_eq!(flips(&rx), 0);
    }

    #[test]
    fn right_shift_autorepeat_flips_once() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        for t in [1000, 1500, 1530] {
            assert!(handle_key_event(rt, 0xA1, true, false, t, |_| false).swallow);
        }
        assert!(handle_key_event(rt, 0xA1, false, true, 1600, |_| false).swallow);
        assert_eq!(flips(&rx), 1);
    }

    #[test]
    fn held_hotkey_autorepeat_does_not_cancel_the_tap() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        ctrl.set_flip_enabled(true);
        let rt = &ctrl.runtime;
        assert!(handle_key_event(rt, 0xA1, true, false, 1000, |_| false).swallow);
        handle_key_event(rt, 0xA5, true, false, 1030, |_| false);
        assert!(handle_key_event(rt, 0xA1, false, true, 1080, |_| false).swallow);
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
    fn custom_flip_vk_flips_and_releases_right_shift() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        ctrl.set_listening(true);
        ctrl.set_flip_enabled(true);
        ctrl.set_flip_vk(0x09); // Tab
        let rt = &ctrl.runtime;
        // Right Shift is no longer swallowed or flipping.
        assert!(!handle_key_event(rt, 0xA1, true, false, 1000, |_| false).swallow);
        assert!(!handle_key_event(rt, 0xA1, false, true, 1080, |_| false).swallow);
        assert_eq!(flips(&rx), 0);
        // Tab flips instead.
        assert!(handle_key_event(rt, 0x09, true, false, 1100, |_| false).swallow);
        assert!(handle_key_event(rt, 0x09, false, true, 1180, |_| false).swallow);
        assert_eq!(flips(&rx), 1);
    }

    #[test]
    fn auto_short_press_toggles_and_second_press_does_not_double_stop() {
        let (ctrl, rx) = test_runtime(vec![0xA3], TriggerMode::Auto);
        let rt = &ctrl.runtime;

        // Short press (< grace window): starts pending on down, Toggle on clean up.
        let down1 = handle_key_event(rt, 0xA3, true, false, 1000, |_| false);
        assert!(!down1.swallow);
        assert!(down1.start_grace_timer);
        let up1 = handle_key_event(rt, 0xA3, false, true, 1100, |k| k == 0xA3);
        assert!(!up1.swallow);
        assert!(up1.cancel_grace_timer);
        assert!(!up1.mask_alt_menu); // Right Ctrl is not Alt
        ctrl.set_listening(true);

        // Second press while already listening, held past grace & threshold:
        // grace timer fires Toggle to stop; release must not emit a duplicate Stop.
        assert!(handle_key_event(rt, 0xA3, true, false, 2000, |_| false).start_grace_timer);
        assert!(!handle_grace_timeout(rt, |k| k == 0xA3));
        handle_key_event(rt, 0xA3, true, false, 2500, |k| k == 0xA3);
        handle_key_event(rt, 0xA3, false, true, 2600, |k| k == 0xA3);

        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Toggle, HotkeyEvent::Toggle]);
    }

    #[test]
    fn auto_long_press_stops_on_release_even_across_autorepeat_and_wraparound() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Auto);
        let rt = &ctrl.runtime;

        // Start near u32::MAX to verify wraparound arithmetic.
        let down = u32::MAX - 100;
        let o = handle_key_event(rt, 0xA5, true, false, down, |_| false);
        assert!(!o.swallow);
        assert!(o.start_grace_timer);
        // Grace timer fires while Right Alt is still held -> emits Toggle + Alt menu mask.
        assert!(handle_grace_timeout(rt, |k| k == 0xA5));
        ctrl.set_listening(true);
        // OS auto-repeat must not reset chord_down_ms.
        handle_key_event(rt, 0xA5, true, false, down.wrapping_add(300), |k| k == 0xA5);
        // Release after 400 ms (>= 350 ms) emits Stop.
        handle_key_event(rt, 0xA5, false, true, down.wrapping_add(400), |k| k == 0xA5);

        let events: Vec<HotkeyEvent> = rx.try_iter().collect();
        assert_eq!(events, vec![HotkeyEvent::Toggle, HotkeyEvent::Stop]);
    }

    #[test]
    fn ctrl_alt_a_does_not_trigger_left_alt_hotkey() {
        for mode in [TriggerMode::Auto, TriggerMode::Hold, TriggerMode::Toggle] {
            let (ctrl, rx) = test_runtime(vec![0xA4], mode);
            let rt = &ctrl.runtime;

            // Ctrl down, then Left Alt down, then A down -> none swallowed, none triggers.
            assert!(!handle_key_event(rt, 0xA2, true, false, 1000, |_| false).swallow);
            let alt_down = handle_key_event(rt, 0xA4, true, false, 1020, |k| k == 0xA2);
            assert!(!alt_down.swallow);
            assert!(!alt_down.start_grace_timer);
            assert!(!handle_key_event(rt, 0x41, true, false, 1040, |k| k == 0xA2 || k == 0xA4).swallow);

            // Release in any order (Ctrl first, then Alt, then A): still no trigger.
            handle_key_event(rt, 0xA2, false, true, 1080, |k| k == 0xA2 || k == 0xA4 || k == 0x41);
            // Alt auto-repeat while still held after Ctrl released must not re-arm.
            let alt_rep = handle_key_event(rt, 0xA4, true, false, 1090, |k| k == 0xA4 || k == 0x41);
            assert!(!alt_rep.start_grace_timer);
            handle_key_event(rt, 0xA4, false, true, 1100, |k| k == 0xA4 || k == 0x41);
            handle_key_event(rt, 0x41, false, true, 1120, |k| k == 0x41);

            assert!(rx.try_iter().next().is_none(), "mode={mode:?} should not trigger");
        }
    }

    #[test]
    fn alt_first_then_tab_or_ctrl_a_cancels_pending_and_passes_through() {
        for mode in [TriggerMode::Auto, TriggerMode::Hold, TriggerMode::Toggle] {
            let (ctrl, rx) = test_runtime(vec![0xA4], mode);
            let rt = &ctrl.runtime;

            // Left Alt pressed first -> passes through, enters pending.
            let alt_down = handle_key_event(rt, 0xA4, true, false, 1000, |_| false);
            assert!(!alt_down.swallow);
            assert_eq!(alt_down.start_grace_timer, !matches!(mode, TriggerMode::Toggle));

            // Tab pressed before grace timeout -> cancels pending, passes through!
            let tab_down = handle_key_event(rt, 0x09, true, false, 1050, |k| k == 0xA4);
            assert!(!tab_down.swallow);
            assert!(tab_down.cancel_grace_timer);

            // Even if a stale grace timer callback runs later, it does nothing.
            assert!(!handle_grace_timeout(rt, |k| k == 0xA4));

            // Releasing Tab and Left Alt emits nothing.
            handle_key_event(rt, 0x09, false, true, 1080, |k| k == 0xA4 || k == 0x09);
            let alt_up = handle_key_event(rt, 0xA4, false, true, 1120, |k| k == 0xA4);
            assert!(!alt_up.mask_alt_menu);
            assert!(rx.try_iter().next().is_none(), "mode={mode:?} should not trigger");
        }
    }

    #[test]
    fn left_alt_solo_tap_in_toggle_mode_triggers_with_menu_mask() {
        let (ctrl, rx) = test_runtime(vec![0xA4], TriggerMode::Toggle);
        let rt = &ctrl.runtime;

        let down = handle_key_event(rt, 0xA4, true, false, 1000, |_| false);
        assert!(!down.swallow);
        assert!(!down.start_grace_timer);
        assert!(rx.try_iter().next().is_none());

        // Auto-repeat while held does not trigger early.
        handle_key_event(rt, 0xA4, true, false, 1500, |k| k == 0xA4);
        assert!(rx.try_iter().next().is_none());

        // Clean release triggers Toggle and requests Alt menu mask.
        let up = handle_key_event(rt, 0xA4, false, true, 1600, |k| k == 0xA4);
        assert!(!up.swallow);
        assert!(up.mask_alt_menu);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![HotkeyEvent::Toggle]);
    }

    #[test]
    fn left_alt_hold_mode_ignores_short_tap_and_triggers_after_grace() {
        let (ctrl, rx) = test_runtime(vec![0xA4], TriggerMode::Hold);
        let rt = &ctrl.runtime;

        // Short tap (< grace): ignored, no menu mask needed.
        assert!(handle_key_event(rt, 0xA4, true, false, 1000, |_| false).start_grace_timer);
        let up = handle_key_event(rt, 0xA4, false, true, 1080, |k| k == 0xA4);
        assert!(up.cancel_grace_timer);
        assert!(!up.mask_alt_menu);
        assert!(rx.try_iter().next().is_none());

        // Proper hold past grace: Start on timeout (with menu mask), Stop on release.
        assert!(handle_key_event(rt, 0xA4, true, false, 2000, |_| false).start_grace_timer);
        assert!(handle_grace_timeout(rt, |k| k == 0xA4));
        handle_key_event(rt, 0xA4, false, true, 2800, |k| k == 0xA4);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![HotkeyEvent::Start, HotkeyEvent::Stop]
        );
    }

    #[test]
    fn non_modifier_chord_rejects_extra_modifiers_and_still_swallows_clean_match() {
        // Alt + Space binding
        let (ctrl, rx) = test_runtime(vec![0x12, 0x20], TriggerMode::Hold);
        let rt = &ctrl.runtime;

        // Ctrl + Alt + Space -> extra modifier Ctrl -> ignored, not swallowed.
        handle_key_event(rt, 0xA2, true, false, 1000, |_| false);
        handle_key_event(rt, 0xA4, true, false, 1020, |k| k == 0xA2);
        let sp = handle_key_event(rt, 0x20, true, false, 1040, |k| k == 0xA2 || k == 0xA4);
        assert!(!sp.swallow);
        assert!(rx.try_iter().next().is_none());
        handle_key_event(rt, 0x20, false, true, 1060, |k| k == 0xA2 || k == 0xA4 || k == 0x20);
        handle_key_event(rt, 0xA4, false, true, 1080, |k| k == 0xA2 || k == 0xA4);
        handle_key_event(rt, 0xA2, false, true, 1100, |k| k == 0xA2);

        // Clean Alt + Space -> triggers immediately and swallows Space.
        handle_key_event(rt, 0xA4, true, false, 2000, |_| false);
        let sp2 = handle_key_event(rt, 0x20, true, false, 2020, |k| k == 0xA4);
        assert!(sp2.swallow);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![HotkeyEvent::Start]);
    }

    #[test]
    fn missed_ctrl_keyup_after_ctrl_alt_a_does_not_poison_future_left_alt() {
        for mode in [TriggerMode::Toggle, TriggerMode::Auto, TriggerMode::Hold] {
            let (ctrl, rx) = test_runtime(vec![0xA4], mode);
            let rt = &ctrl.runtime;

            // Ctrl+Alt+A screenshot: Ctrl key-up is dropped/eaten by the screenshot tool,
            // leaving 0xA2 stuck in `pressed_keys` while the OS reports Ctrl is up.
            handle_key_event(rt, 0xA2, true, false, 1000, |_| false);
            handle_key_event(rt, 0xA4, true, false, 1020, |k| k == 0xA2);
            handle_key_event(rt, 0x41, true, false, 1040, |k| k == 0xA2 || k == 0xA4);
            handle_key_event(rt, 0x41, false, true, 1060, |k| k == 0xA4 || k == 0x41);
            handle_key_event(rt, 0xA4, false, true, 1080, |k| k == 0xA4);
            // Note: no 0xA2 key-up ever arrives!
            assert!(rx.try_iter().next().is_none());

            // Later, user presses Left Alt alone (OS async state has Ctrl up): must still work!
            let down = handle_key_event(rt, 0xA4, true, false, 2000, |_| false);
            match mode {
                TriggerMode::Toggle => {
                    assert!(!down.start_grace_timer);
                    let up = handle_key_event(rt, 0xA4, false, true, 2080, |k| k == 0xA4);
                    assert!(up.mask_alt_menu);
                    assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![HotkeyEvent::Toggle]);
                }
                TriggerMode::Auto => {
                    assert!(down.start_grace_timer);
                    let up = handle_key_event(rt, 0xA4, false, true, 2080, |k| k == 0xA4);
                    assert!(up.mask_alt_menu);
                    assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![HotkeyEvent::Toggle]);
                }
                TriggerMode::Hold => {
                    assert!(down.start_grace_timer);
                    assert!(handle_grace_timeout(rt, |k| k == 0xA4));
                    handle_key_event(rt, 0xA4, false, true, 2600, |k| k == 0xA4);
                    assert_eq!(
                        rx.try_iter().collect::<Vec<_>>(),
                        vec![HotkeyEvent::Start, HotkeyEvent::Stop]
                    );
                }
            }
        }
    }

    #[test]
    fn altgr_synthetic_lctrl_does_not_block_right_alt_hotkey() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        let rt = &ctrl.runtime;

        // AltGr layout injects synthetic LCtrl (scanCode 0x21D -> altgr_ctrl_down = true) before RAlt.
        rt.altgr_ctrl_down.store(true, Ordering::Relaxed);
        let down = handle_key_event(rt, 0xA5, true, false, 1000, |k| k == 0xA2);
        assert!(down.start_grace_timer);
        assert!(handle_grace_timeout(rt, |k| k == 0xA2 || k == 0xA5));
        handle_key_event(rt, 0xA5, false, true, 1600, |k| k == 0xA2 || k == 0xA5);
        rt.altgr_ctrl_down.store(false, Ordering::Relaxed);

        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![HotkeyEvent::Start, HotkeyEvent::Stop]
        );
    }

    #[test]
    fn slow_alt_tab_after_grace_cancels_recording_and_passes_through() {
        let (ctrl, rx) = test_runtime(vec![0xA4], TriggerMode::Auto);
        let rt = &ctrl.runtime;

        // Hold Left Alt past 160 ms grace -> Auto starts recording.
        assert!(handle_key_event(rt, 0xA4, true, false, 1000, |_| false).start_grace_timer);
        assert!(handle_grace_timeout(rt, |k| k == 0xA4));
        ctrl.set_listening(true);

        // User then presses Tab at 190 ms (slow Alt+Tab) -> passes through and cancels recording.
        let tab = handle_key_event(rt, 0x09, true, false, 1190, |k| k == 0xA4);
        assert!(!tab.swallow);
        handle_key_event(rt, 0x09, false, true, 1240, |k| k == 0xA4 || k == 0x09);
        handle_key_event(rt, 0xA4, false, true, 1300, |k| k == 0xA4);

        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![HotkeyEvent::Toggle, HotkeyEvent::Cancel]
        );
    }

    #[test]
    fn missed_pure_modifier_keyup_resets_pending_on_next_fresh_press() {
        let (ctrl, rx) = test_runtime(vec![0xA4], TriggerMode::Hold);
        let rt = &ctrl.runtime;

        // Press Left Alt, then key-up is dropped (e.g. UAC / lock screen).
        assert!(handle_key_event(rt, 0xA4, true, false, 1000, |_| false).start_grace_timer);
        // Next fresh press sees Left Alt is physically up before this press:
        // resync clears stale pending and cleanly restarts the grace timer.
        let second = handle_key_event(rt, 0xA4, true, false, 2000, |_| false);
        assert!(second.cancel_grace_timer);
        assert!(second.start_grace_timer);
        assert!(handle_grace_timeout(rt, |k| k == 0xA4));
        handle_key_event(rt, 0xA4, false, true, 2500, |k| k == 0xA4);

        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![HotkeyEvent::Start, HotkeyEvent::Stop]
        );
    }

    #[test]
    fn escape_recovers_after_missed_keyup() {
        let (ctrl, rx) = test_runtime(vec![0xA5], TriggerMode::Toggle);
        ctrl.set_active(true);
        let rt = &ctrl.runtime;

        assert!(handle_key_event(rt, VK_ESCAPE as u32, true, false, 1000, |_| false).swallow);
        // Key-up missed; next Esc press past SWALLOWED_REPEAT_WINDOW_MS still cancels.
        assert!(handle_key_event(rt, VK_ESCAPE as u32, true, false, 3000, |_| false).swallow);

        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![HotkeyEvent::Cancel, HotkeyEvent::Cancel]
        );
    }
}

//! Global hotkey listener on macOS using a `CGEventTap` on its own `CFRunLoop` thread.
//!
//! Mirrors the Windows state machine: supports Hold, Toggle, and Auto modes,
//! pure-modifier chords with a grace window, Escape cancel, 1-4 style switching,
//! Right Shift agent flip, and auto-expiring pause during hotkey capture.

use super::keymap::{
    is_modifier_down_in_flags, is_modifier_vk_down_in_flags, mac_keycode_to_vk, VK_ESCAPE,
    VK_SHIFT_R,
};
use super::NEATSAY_EXTRA_INFO;
use crate::models::{HotkeyBinding, TriggerMode};
use crate::platform::hotkey_logic::*;
use crate::platform::{HotkeyControl, HotkeyEvent};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const PAUSE_MAX: Duration = Duration::from_secs(20);
const AUTO_HOLD_THRESHOLD_MS: u32 = 350;
const PURE_MODIFIER_HOLD_GRACE_MS: u64 = 160;
const SWALLOWED_REPEAT_WINDOW_MS: u32 = 1200;

const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_SESSION_EVENT_TAP: u32 = 1;
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const K_CG_EVENT_TAP_OPTION_DEFAULT: u32 = 0;

const K_CG_EVENT_KEY_DOWN: u32 = 10;
const K_CG_EVENT_KEY_UP: u32 = 11;
const K_CG_EVENT_FLAGS_CHANGED: u32 = 12;
const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
const K_CG_KEYBOARD_EVENT_AUTOREPEAT: u32 = 8;
const K_CG_EVENT_SOURCE_USER_DATA: u32 = 42;
const K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION: i32 = 0;

type CGEventTapCallBack = unsafe extern "C" fn(
    proxy: *mut c_void,
    event_type: u32,
    event: *mut c_void,
    user_info: *mut c_void,
) -> *mut c_void;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> *mut c_void;
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
    fn CGEventGetIntegerValueField(event: *mut c_void, field: u32) -> i64;
    fn CGEventGetFlags(event: *mut c_void) -> u64;
    fn CGEventSourceFlagsState(state_id: i32) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: *mut c_void,
        order: isize,
    ) -> *mut c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopAddSource(rl: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopRun();
    fn CFRelease(cf: *const c_void);
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    static kCFRunLoopCommonModes: *const c_void;
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
    static kAXTrustedCheckOptionPrompt: *const c_void;
}

/// Checks Accessibility permission and, when `prompt` is true, asks macOS to display
/// the system Accessibility permission dialog and register this app in System Settings.
unsafe fn check_accessibility_trusted(prompt: bool) -> bool {
    if !prompt {
        return AXIsProcessTrusted();
    }
    let keys = [kAXTrustedCheckOptionPrompt];
    let vals = [kCFBooleanTrue];
    let dict = CFDictionaryCreate(
        std::ptr::null(),
        keys.as_ptr(),
        vals.as_ptr(),
        1,
        &kCFTypeDictionaryKeyCallBacks as *const c_void,
        &kCFTypeDictionaryValueCallBacks as *const c_void,
    );
    if dict.is_null() {
        return AXIsProcessTrusted();
    }
    let trusted = AXIsProcessTrustedWithOptions(dict);
    CFRelease(dict);
    trusted
}

struct HookRuntime {
    keys: Mutex<Vec<u32>>,
    mode: Mutex<TriggerMode>,
    paused: AtomicBool,
    active: AtomicBool,
    pause_gen: AtomicU64,
    chord_active: AtomicBool,
    chord_down_ms: AtomicU32,
    auto_stop_on_up: AtomicBool,
    pending_modifier_chord: AtomicBool,
    pending_down_ms: AtomicU32,
    grace_gen: AtomicU64,
    pressed_keys: KeyBitset,
    swallowed_keys: KeyBitset,
    swallowed_down_ms: [AtomicU32; 256],
    style_keys_enabled: AtomicBool,
    listening: AtomicBool,
    flip_armed: AtomicBool,
    flip_enabled: AtomicBool,
    flip_vk: AtomicU32,
    started_at: Instant,
    tap_port: Mutex<usize>,
    tx: mpsc::Sender<HotkeyEvent>,
}

static HOOK_RUNTIME: OnceLock<Arc<HookRuntime>> = OnceLock::new();

pub struct MacHotkeyController {
    runtime: Arc<HookRuntime>,
}

impl HotkeyControl for MacHotkeyController {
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

impl MacHotkeyController {
    fn reset_state(&self) {
        self.runtime.chord_active.store(false, Ordering::SeqCst);
        self.runtime.auto_stop_on_up.store(false, Ordering::SeqCst);
        self.runtime.pending_modifier_chord.store(false, Ordering::SeqCst);
        self.runtime.grace_gen.fetch_add(1, Ordering::SeqCst);
        self.runtime.flip_armed.store(false, Ordering::SeqCst);
        self.runtime.pressed_keys.clear_all();
        self.runtime.swallowed_keys.clear_all();
    }
}

fn now_ms(rt: &HookRuntime) -> u32 {
    rt.started_at.elapsed().as_millis() as u32
}

fn async_vk_down(vk: u32) -> bool {
    let flags = unsafe { CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION) };
    is_modifier_vk_down_in_flags(vk, flags)
}

fn is_within_repeat_window(last_ms: u32, cur_ms: u32) -> bool {
    cur_ms.wrapping_sub(last_ms) <= SWALLOWED_REPEAT_WINDOW_MS
}

fn spawn_grace_timer(rt: &Arc<HookRuntime>) {
    let gen = rt.grace_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let rt_clone = rt.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(PURE_MODIFIER_HOLD_GRACE_MS));
        if rt_clone.grace_gen.load(Ordering::SeqCst) != gen {
            return;
        }
        handle_grace_timeout(&rt_clone, async_vk_down);
    });
}

fn handle_grace_timeout<F>(rt: &HookRuntime, async_is_down: F)
where
    F: Fn(u32) -> bool,
{
    if rt.paused.load(Ordering::Relaxed) || !rt.pending_modifier_chord.load(Ordering::SeqCst) {
        return;
    }
    let keys = rt.keys.lock().map(|g| g.clone()).unwrap_or_default();
    let mode = rt.mode.lock().map(|g| *g).unwrap_or(TriggerMode::Hold);
    if !is_modifier_only_chord(&keys)
        || !is_chord_satisfied(&keys, |k| rt.pressed_keys.is_down(k))
        || has_extra_modifiers(&keys, &async_is_down)
    {
        rt.pending_modifier_chord.store(false, Ordering::SeqCst);
        return;
    }
    if !rt.pending_modifier_chord.swap(false, Ordering::SeqCst) {
        return;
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
            }
        }
    }
}

/// Returns `true` if the event should be swallowed (not delivered to the foreground app).
fn handle_key_event<F>(
    rt: &Arc<HookRuntime>,
    vk: u32,
    is_down: bool,
    is_up: bool,
    is_repeat: bool,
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
        // Escape cancels active dictation/polishing.
        if vk == VK_ESCAPE && rt.active.load(Ordering::Relaxed) {
            rt.pending_modifier_chord.store(false, Ordering::SeqCst);
            rt.grace_gen.fetch_add(1, Ordering::SeqCst);
            if !is_repeat {
                let _ = rt.tx.send(HotkeyEvent::Cancel);
            }
            if (vk as usize) < 256 {
                rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
            }
            rt.swallowed_keys.set(vk);
            return true;
        }

        // Configured flip key tap while listening flips dictation <-> agent.
        let flip_vk = rt.flip_vk.load(Ordering::Relaxed);
        if flip_vk != 0
            && vk == flip_vk
            && rt.listening.load(Ordering::Relaxed)
            && rt.flip_enabled.load(Ordering::Relaxed)
            && !key_belongs_to_chord(&keys, vk)
        {
            rt.pending_modifier_chord.store(false, Ordering::SeqCst);
            rt.grace_gen.fetch_add(1, Ordering::SeqCst);
            if !is_repeat {
                rt.flip_armed.store(true, Ordering::Relaxed);
            }
            if (vk as usize) < 256 {
                rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
            }
            rt.swallowed_keys.set(vk);
            return true;
        }
        if vk != flip_vk && !key_belongs_to_chord(&keys, vk) {
            rt.flip_armed.store(false, Ordering::Relaxed);
        }

        // Keys 1-4 switch quick polish styles while listening.
        if rt.style_keys_enabled.load(Ordering::Relaxed)
            && rt.listening.load(Ordering::Relaxed)
            && !key_belongs_to_chord(&keys, vk)
        {
            if let Some(slot) = crate::style_select::digit_vk_to_slot(vk) {
                rt.pending_modifier_chord.store(false, Ordering::SeqCst);
                rt.grace_gen.fetch_add(1, Ordering::SeqCst);
                if !is_repeat {
                    let _ = rt.tx.send(HotkeyEvent::SelectSlot(slot));
                }
                if (vk as usize) < 256 {
                    rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
                }
                rt.swallowed_keys.set(vk);
                return true;
            }
        }

        if rt.swallowed_keys.is_down(vk) {
            if is_repeat
                || ((vk as usize) < 256
                    && is_within_repeat_window(
                        rt.swallowed_down_ms[vk as usize].load(Ordering::Relaxed),
                        time_ms,
                    ))
            {
                if (vk as usize) < 256 {
                    rt.swallowed_down_ms[vk as usize].store(time_ms, Ordering::Relaxed);
                }
                return true;
            }
            rt.swallowed_keys.clear(vk);
        }

        let fresh = !is_repeat && !rt.pressed_keys.is_down(vk);
        if fresh && !key_belongs_to_chord(&keys, vk) {
            rt.pending_modifier_chord.store(false, Ordering::SeqCst);
            rt.grace_gen.fetch_add(1, Ordering::SeqCst);
        }

        rt.pressed_keys.set(vk);

        if key_belongs_to_chord(&keys, vk)
            && is_chord_satisfied(&keys, |k| rt.pressed_keys.is_down(k))
        {
            if has_extra_modifiers(&keys, &async_is_down) {
                rt.pending_modifier_chord.store(false, Ordering::SeqCst);
                rt.grace_gen.fetch_add(1, Ordering::SeqCst);
                return false;
            }

            if is_modifier_only_chord(&keys) {
                if fresh
                    && !rt.chord_active.load(Ordering::SeqCst)
                    && !rt.pending_modifier_chord.swap(true, Ordering::SeqCst)
                {
                    rt.pending_down_ms.store(time_ms, Ordering::Relaxed);
                    if matches!(mode, TriggerMode::Hold | TriggerMode::Auto) {
                        spawn_grace_timer(rt);
                    }
                }
                return false;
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
                return true;
            } else if rt.swallowed_keys.is_down(vk) {
                return true;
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
            rt.grace_gen.fetch_add(1, Ordering::SeqCst);
            if matches!(mode, TriggerMode::Toggle | TriggerMode::Auto) {
                let _ = rt.tx.send(HotkeyEvent::Toggle);
            }
        }

        if key_belongs_to_chord(&keys, vk)
            && !is_chord_satisfied(&keys, |k| rt.pressed_keys.is_down(k))
            && rt.chord_active.swap(false, Ordering::SeqCst)
        {
            match mode {
                TriggerMode::Hold => {
                    let _ = rt.tx.send(HotkeyEvent::Stop);
                }
                TriggerMode::Auto => {
                    let held_ms = time_ms.wrapping_sub(rt.chord_down_ms.load(Ordering::Relaxed));
                    let stop_on_up = rt.auto_stop_on_up.swap(false, Ordering::Relaxed);
                    if stop_on_up && held_ms >= AUTO_HOLD_THRESHOLD_MS {
                        let _ = rt.tx.send(HotkeyEvent::Stop);
                    }
                }
                TriggerMode::Toggle => {}
            }
        }

        if rt.swallowed_keys.clear_and_was_set(vk) {
            return true;
        }
    }

    false
}

unsafe extern "C" fn event_tap_callback(
    _proxy: *mut c_void,
    event_type: u32,
    event: *mut c_void,
    _user_info: *mut c_void,
) -> *mut c_void {
    let Some(rt) = HOOK_RUNTIME.get() else {
        return event;
    };

    if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
        || event_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
    {
        // Clear any keys whose key-up may have been missed while the tap was disabled.
        rt.pressed_keys.clear_all();
        rt.swallowed_keys.clear_all();
        if let Ok(port) = rt.tap_port.lock() {
            if *port != 0 {
                CGEventTapEnable(*port as *mut c_void, true);
            }
        }
        let _ = rt.tx.send(HotkeyEvent::Diag(format!(
            "CGEventTap re-enabled after {event_type:#x}"
        )));
        return event;
    }

    let user_data = CGEventGetIntegerValueField(event, K_CG_EVENT_SOURCE_USER_DATA);
    if user_data == NEATSAY_EXTRA_INFO as i64 {
        return event;
    }

    let keycode = CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) as u16;
    let Some(vk) = mac_keycode_to_vk(keycode) else {
        return event;
    };

    let flags = CGEventGetFlags(event);
    let (is_down, is_up, is_repeat) = match event_type {
        K_CG_EVENT_KEY_DOWN => {
            let rep = CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_AUTOREPEAT) != 0;
            (true, false, rep)
        }
        K_CG_EVENT_KEY_UP => (false, true, false),
        K_CG_EVENT_FLAGS_CHANGED => match is_modifier_down_in_flags(keycode, flags) {
            Some(true) => {
                // macOS never auto-repeats FlagsChanged down events for a held modifier;
                // clear any stale pressed bit so a missed earlier key-up never drops this press.
                rt.pressed_keys.clear(vk);
                (true, false, false)
            }
            Some(false) => (false, true, false),
            None => return event,
        },
        _ => return event,
    };

    let swallow = handle_key_event(rt, vk, is_down, is_up, is_repeat, now_ms(rt), |m| {
        is_modifier_vk_down_in_flags(m, flags)
    });
    if swallow {
        std::ptr::null_mut()
    } else {
        event
    }
}

pub fn start_hotkey_listener(
    binding: HotkeyBinding,
    mode: TriggerMode,
) -> Result<(MacHotkeyController, mpsc::Receiver<HotkeyEvent>), String> {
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
        grace_gen: AtomicU64::new(0),
        pressed_keys: KeyBitset::new(),
        swallowed_keys: KeyBitset::new(),
        swallowed_down_ms: std::array::from_fn(|_| AtomicU32::new(0)),
        style_keys_enabled: AtomicBool::new(false),
        listening: AtomicBool::new(false),
        flip_armed: AtomicBool::new(false),
        flip_enabled: AtomicBool::new(false),
        flip_vk: AtomicU32::new(VK_SHIFT_R),
        started_at: Instant::now(),
        tap_port: Mutex::new(0),
        tx,
    });
    let _ = HOOK_RUNTIME.set(runtime.clone());
    let thread_rt = runtime.clone();

    std::thread::Builder::new()
        .name("neatsay-macos-hotkey".into())
        .spawn(move || unsafe {
            let mask: u64 = (1u64 << K_CG_EVENT_KEY_DOWN)
                | (1u64 << K_CG_EVENT_KEY_UP)
                | (1u64 << K_CG_EVENT_FLAGS_CHANGED);

            // Retry installing the tap if Accessibility permission is granted after launch.
            let mut prompted = false;
            loop {
                let mut tap = CGEventTapCreate(
                    K_CG_HID_EVENT_TAP,
                    K_CG_HEAD_INSERT_EVENT_TAP,
                    K_CG_EVENT_TAP_OPTION_DEFAULT,
                    mask,
                    event_tap_callback,
                    std::ptr::null_mut(),
                );
                if tap.is_null() {
                    tap = CGEventTapCreate(
                        K_CG_SESSION_EVENT_TAP,
                        K_CG_HEAD_INSERT_EVENT_TAP,
                        K_CG_EVENT_TAP_OPTION_DEFAULT,
                        mask,
                        event_tap_callback,
                        std::ptr::null_mut(),
                    );
                }
                if tap.is_null() {
                    let trusted = check_accessibility_trusted(!prompted);
                    if !prompted {
                        prompted = true;
                        let _ = thread_rt.tx.send(HotkeyEvent::Diag(format!(
                            "CGEventTapCreate failed (AXIsProcessTrusted={trusted}); prompted user and waiting for Accessibility permission"
                        )));
                    }
                    std::thread::sleep(Duration::from_millis(1500));
                    continue;
                }

                if let Ok(mut port) = thread_rt.tap_port.lock() {
                    *port = tap as usize;
                }
                let _ = thread_rt.tx.send(HotkeyEvent::Diag(
                    "CGEventTap installed successfully".to_string(),
                ));

                let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
                if source.is_null() {
                    CFRelease(tap);
                    std::thread::sleep(Duration::from_secs(3));
                    continue;
                }
                let rl = CFRunLoopGetCurrent();
                CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
                CGEventTapEnable(tap, true);
                CFRunLoopRun();

                CFRelease(source);
                CFRelease(tap);
                break;
            }
        })
        .map_err(|e| format!("启动快捷键监听线程失败: {e}"))?;

    Ok((MacHotkeyController { runtime }, rx))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_runtime(keys: Vec<u32>, mode: TriggerMode) -> (Arc<HookRuntime>, mpsc::Receiver<HotkeyEvent>) {
        let (tx, rx) = mpsc::channel();
        let rt = Arc::new(HookRuntime {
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
            grace_gen: AtomicU64::new(0),
            pressed_keys: KeyBitset::new(),
            swallowed_keys: KeyBitset::new(),
            swallowed_down_ms: std::array::from_fn(|_| AtomicU32::new(0)),
            style_keys_enabled: AtomicBool::new(true),
            listening: AtomicBool::new(false),
            flip_armed: AtomicBool::new(false),
            flip_enabled: AtomicBool::new(true),
            flip_vk: AtomicU32::new(VK_SHIFT_R),
            started_at: Instant::now(),
            tap_port: Mutex::new(0),
            tx,
        });
        (rt, rx)
    }

    #[test]
    fn f2_hold_starts_and_stops() {
        let (rt, rx) = test_runtime(vec![0x71], TriggerMode::Hold);
        assert!(handle_key_event(&rt, 0x71, true, false, false, 100, |_| false));
        assert_eq!(rx.try_recv().unwrap(), HotkeyEvent::Start);
        assert!(handle_key_event(&rt, 0x71, false, true, false, 400, |_| false));
        assert_eq!(rx.try_recv().unwrap(), HotkeyEvent::Stop);
    }

    #[test]
    fn right_option_tap_toggles_in_auto_mode() {
        let (rt, rx) = test_runtime(vec![0xA5], TriggerMode::Auto);
        assert!(!handle_key_event(&rt, 0xA5, true, false, false, 100, |_| false));
        assert!(!handle_key_event(&rt, 0xA5, false, true, false, 150, |_| false));
        assert_eq!(rx.try_recv().unwrap(), HotkeyEvent::Toggle);
    }

    #[test]
    fn escape_cancels_when_active() {
        let (rt, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        rt.active.store(true, Ordering::SeqCst);
        assert!(handle_key_event(&rt, VK_ESCAPE, true, false, false, 200, |_| false));
        assert_eq!(rx.try_recv().unwrap(), HotkeyEvent::Cancel);
    }

    #[test]
    fn digit_keys_select_style_while_listening() {
        let (rt, rx) = test_runtime(vec![0xA5], TriggerMode::Hold);
        rt.listening.store(true, Ordering::SeqCst);
        assert!(handle_key_event(&rt, 0x32, true, false, false, 200, |_| false));
        assert_eq!(rx.try_recv().unwrap(), HotkeyEvent::SelectSlot(1));
    }
}

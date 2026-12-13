//! Pasting text into the foreground app without losing the user's clipboard.

use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_SHIFT,
};
use super::NEATSAY_EXTRA_INFO;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}

pub fn right_shift_down() -> bool {
    async_key_down(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RSHIFT)
}

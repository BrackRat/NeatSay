//! Where the hotkey was pressed: the focused element (UI Automation) and, in
//! File Explorer or on the desktop, the folder shown and the selected files
//! (Shell COM). Read on its own COM thread with a time limit, like the selection.

use super::super::scene_logic::{classify, pick_front_tab, FocusFacts, FocusKind, SceneInfo};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;
use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IServiceProvider, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationValuePattern, UIA_TextPatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::Shell::{
    IFolderView, IShellBrowser, IShellItem, IShellItemArray, IShellWindows, IWebBrowserApp, ShellWindows,
    SID_STopLevelBrowser, SIGDN_FILESYSPATH, SVGIO_SELECTION, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};

const READ_TIMEOUT: Duration = Duration::from_millis(200);
const MAX_FILES: usize = 50;

pub(crate) fn read_scene() -> SceneInfo {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("neatsay-scene".into()).spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let _ = tx.send(scene_now());
    });
    if spawned.is_err() {
        return SceneInfo::default();
    }
    rx.recv_timeout(READ_TIMEOUT).unwrap_or_default()
}

/// Loads UI Automation and the Shell's COM objects once, without a time limit,
/// so the first real read at a hotkey press is not the slow one.
pub(crate) fn warm_up() {
    let _ = std::thread::Builder::new().name("neatsay-scene-warm".into()).spawn(|| {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let _ = scene_now();
        let hwnd = unsafe { GetForegroundWindow() };
        let _ = explorer_view(hwnd, true);
    }).map(|h| h.join());
}

fn scene_now() -> SceneInfo {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() || own_window(hwnd) {
        return SceneInfo::default();
    }
    let window_class = class_of(hwnd);
    let facts = focus_facts(window_class.clone()).unwrap_or(FocusFacts { window_class: window_class.clone(), ..Default::default() });
    let kind = classify(&facts);
    let mut scene = SceneInfo { kind, window_title: title_of(hwnd), ..Default::default() };
    if kind == FocusKind::NotEditable {
        let desktop = matches!(window_class.as_str(), "Progman" | "WorkerW");
        if desktop || window_class == "CabinetWClass" {
            if let Some((folder, files)) = explorer_view(hwnd, desktop) {
                scene.folder = Some(folder);
                scene.selected_files = files;
            }
        }
    }
    scene
}

fn own_window(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid == std::process::id()
}

fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn title_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn focus_facts(window_class: String) -> Option<FocusFacts> {
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let el = uia.GetFocusedElement().ok()?;
        if el.CurrentProcessId().ok()? as u32 == std::process::id() {
            return None;
        }
        let value_read_only = el
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()
            .and_then(|v| v.CurrentIsReadOnly().ok())
            .map(|b| b.as_bool());
        Some(FocusFacts {
            window_class,
            control_type: el.CurrentControlType().ok().map(|c| c.0),
            class_name: el.CurrentClassName().map(|s| s.to_string()).unwrap_or_default(),
            has_text_pattern: el.GetCurrentPattern(UIA_TextPatternId).is_ok_and(|p| !p.as_raw().is_null()),
            value_read_only,
            keyboard_focusable: el.CurrentIsKeyboardFocusable().is_ok_and(|b| b.as_bool()),
            is_password: el.CurrentIsPassword().is_ok_and(|b| b.as_bool()),
        })
    }
}

/// The folder an Explorer window (or the desktop) shows and its selected items.
fn explorer_view(hwnd: HWND, desktop: bool) -> Option<(PathBuf, Vec<PathBuf>)> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let top_browser = |app: &IWebBrowserApp| -> Option<IShellBrowser> {
            let sp: IServiceProvider = app.cast().ok()?;
            sp.QueryService(&SID_STopLevelBrowser).ok()
        };
        let browser: IShellBrowser = if desktop {
            let empty = VARIANT::default();
            let mut found = 0i32;
            let disp = windows
                .FindWindowSW(&VARIANT::from(0i32), &empty, SWC_DESKTOP, &mut found, SWFO_NEEDDISPATCH)
                .ok()?;
            top_browser(&disp.cast().ok()?)?
        } else {
            // Tabs of one Explorer window share its HWND (and the tab views cannot be
            // asked for their own windows from here); the title names the tab in front.
            let count = windows.Count().ok()?;
            let tabs: Vec<(IShellBrowser, String)> = (0..count)
                .filter_map(|i| {
                    let app: IWebBrowserApp = windows.Item(&VARIANT::from(i)).ok()?.cast().ok()?;
                    if app.HWND().ok()?.0 as isize != hwnd.0 as isize {
                        return None;
                    }
                    let name = app.LocationName().map(|s| s.to_string()).unwrap_or_default();
                    Some((top_browser(&app)?, name))
                })
                .collect();
            let mut title = [0u16; 512];
            let n = GetWindowTextW(hwnd, &mut title);
            pick_front_tab(tabs, &String::from_utf16_lossy(&title[..n.max(0) as usize]))?
        };
        let view: IFolderView = browser.QueryActiveShellView().ok()?.cast().ok()?;
        let folder: IShellItem = view.GetFolder().ok()?;
        let folder = path_of(&folder)?;
        let mut files = Vec::new();
        if let Ok(items) = view.Items::<IShellItemArray>(SVGIO_SELECTION) {
            let n = items.GetCount().unwrap_or(0) as usize;
            for i in 0..n.min(MAX_FILES) {
                if let Some(p) = items.GetItemAt(i as u32).ok().and_then(|it| path_of(&it)) {
                    files.push(p);
                }
            }
        }
        Some((folder, files))
    }
}

fn path_of(item: &IShellItem) -> Option<PathBuf> {
    unsafe {
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lists every open Explorer window's tabs and the folder the press would use.
    /// Run: cargo test live_explorer_tabs -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_explorer_tabs() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).unwrap();
            let mut hwnds = Vec::new();
            for i in 0..windows.Count().unwrap() {
                let Ok(d) = windows.Item(&VARIANT::from(i)) else { continue };
                let app: IWebBrowserApp = d.cast().unwrap();
                let h = app.HWND().unwrap().0 as isize;
                println!("tab in {h:#x}: {}", app.LocationName().map(|s| s.to_string()).unwrap_or_default());
                if !hwnds.contains(&h) {
                    hwnds.push(h);
                }
            }
            for h in hwnds {
                let mut title = [0u16; 512];
                let n = GetWindowTextW(HWND(h as _), &mut title);
                println!(
                    "window {h:#x} \"{}\" -> {:?}",
                    String::from_utf16_lossy(&title[..n as usize]),
                    explorer_view(HWND(h as _), false).map(|v| v.0)
                );
            }
        }
    }

    /// Opens Explorer on a temp folder and reads the scene the way the hotkey does.
    /// Run: cargo test live_scene_explorer -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_scene_explorer() {
        let dir = std::env::temp_dir().join("neatsay-scene-test");
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
        std::thread::sleep(Duration::from_millis(3000));
        // The first UIA/Shell call in a process is slow; the app warms up at start.
        warm_up();
        let started = std::time::Instant::now();
        let scene = read_scene();
        println!("read in {:?}: {scene:?}", started.elapsed());
        assert_eq!(scene.kind, FocusKind::NotEditable);
        let folder = scene.folder.expect("folder").to_string_lossy().to_lowercase();
        assert!(folder.ends_with("neatsay-scene-test"), "{folder}");
    }
}

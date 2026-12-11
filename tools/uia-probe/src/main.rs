//! UIA probe: press Ctrl+Alt+Q in any app to record what UI Automation exposes
//! about the focused input: the selected text, the text around the caret, and
//! how long reading it took. Results go to the console and to
//! `uia-probe-results.md` in the current directory. The clipboard is never
//! touched and no keys are sent to the target app.

use std::fs::OpenOptions;
use std::io::Write;
use std::time::Instant;

use windows::core::{w, BOOL, BSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, MSG, WM_HOTKEY,
};

/// Characters read on each side of the caret / selection.
const CONTEXT_CHARS: i32 = 200;
/// Upper bound on a single GetText call.
const MAX_TEXT: i32 = 20_000;
/// How many ancestors to try when the focused element has no TextPattern.
const MAX_ANCESTORS: usize = 4;
const RESULTS_FILE: &str = "uia-probe-results.md";

#[derive(Default)]
struct Probe {
    exe: String,
    control_type: String,
    framework: String,
    class_name: String,
    is_password: bool,
    /// None: no element up to MAX_ANCESTORS has TextPattern; Some(n): found n levels up.
    text_pattern_level: Option<usize>,
    has_text_pattern2: bool,
    /// From ValuePattern.IsReadOnly; None when the control has no ValuePattern.
    editable: Option<bool>,
    keyboard_focusable: bool,
    /// Which range the context was clamped to: the element's own range or the whole document.
    bounds: &'static str,
    selection: Option<String>,
    before: Option<String>,
    after: Option<String>,
    value_len: Option<usize>,
    error: Option<String>,
    elapsed_ms: f64,
}

fn main() -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };

    // `--after <seconds>`: probe once after a delay, without the hotkey (for scripted checks).
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--after") {
        let secs: u64 = args.get(pos + 1).and_then(|s| s.parse().ok()).unwrap_or(3);
        std::thread::sleep(std::time::Duration::from_secs(secs));
        let probe = run_probe(&uia);
        print_probe(&probe);
        return Ok(());
    }
    // `--self-test <text>`: in a background Notepad window, select <text> through UIA
    // and read it back with the same code path, without focusing Notepad.
    if let Some(pos) = args.iter().position(|a| a == "--self-test") {
        let needle = args.get(pos + 1).cloned().unwrap_or_default();
        return self_test(&uia, &needle);
    }

    unsafe { RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'Q' as u32)? };
    ensure_results_header();
    println!("uia-probe 已启动。切到目标应用，选中一段文字（或只放光标），按 Ctrl+Alt+Q 测试。");
    println!("结果追加到 {RESULTS_FILE}。Ctrl+C 退出。\n");

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        if msg.message == WM_HOTKEY {
            let probe = run_probe(&uia);
            print_probe(&probe);
            append_probe(&probe);
        }
    }
    Ok(())
}

fn self_test(uia: &IUIAutomation, needle: &str) -> windows::core::Result<()> {
    let started = Instant::now();
    let hwnd = unsafe { FindWindowW(w!("Notepad"), None)? };
    let window = unsafe { uia.ElementFromHandle(hwnd)? };
    let all = unsafe { window.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)? };
    let mut hit = None;
    for i in 0..unsafe { all.Length()? } {
        let el = unsafe { all.GetElement(i)? };
        if let Ok(tp) = unsafe { el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) } {
            hit = Some((el, tp));
            break;
        }
    }
    let (element, text) = hit.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    let found = unsafe { text.DocumentRange()?.FindText(&BSTR::from(needle), false, false)? };
    unsafe { found.Select()? };

    let mut probe = Probe { exe: "Notepad.exe (self-test)".into(), text_pattern_level: Some(0), ..Default::default() };
    unsafe {
        probe.control_type = control_type_name(element.CurrentControlType()?);
        probe.framework = element.CurrentFrameworkId()?.to_string();
        probe.class_name = element.CurrentClassName()?.to_string();
    }
    read_text_pattern(&element, &text, &mut probe)?;
    probe.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    print_probe(&probe);
    println!("选中: {:?}\n前文: {:?}\n后文: {:?}", probe.selection, probe.before, probe.after);
    Ok(())
}

fn run_probe(uia: &IUIAutomation) -> Probe {
    let started = Instant::now();
    let mut probe = Probe {
        exe: foreground_exe().unwrap_or_else(|| "?".into()),
        ..Default::default()
    };
    if let Err(e) = probe_focused(uia, &mut probe) {
        probe.error = Some(format!("{e}"));
    }
    probe.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    probe
}

fn probe_focused(uia: &IUIAutomation, probe: &mut Probe) -> windows::core::Result<()> {
    let focused = unsafe { uia.GetFocusedElement()? };
    unsafe {
        probe.control_type = control_type_name(focused.CurrentControlType()?);
        probe.framework = focused.CurrentFrameworkId()?.to_string();
        probe.class_name = focused.CurrentClassName()?.to_string();
        probe.is_password = focused.CurrentIsPassword()?.as_bool();
        probe.keyboard_focusable = focused.CurrentIsKeyboardFocusable()?.as_bool();
    }
    if let Ok(value) =
        unsafe { focused.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) }
    {
        if let Ok(ro) = unsafe { value.CurrentIsReadOnly() } {
            probe.editable = Some(!ro.as_bool());
        }
        if let Ok(v) = unsafe { value.CurrentValue() } {
            probe.value_len = Some(v.to_string().chars().count());
        }
    }
    if probe.is_password {
        // Never read password fields, same rule the real feature will follow.
        return Ok(());
    }

    let walker = unsafe { uia.ControlViewWalker()? };
    let mut element = focused;
    for level in 0..=MAX_ANCESTORS {
        if let Ok(text) =
            unsafe { element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) }
        {
            probe.text_pattern_level = Some(level);
            read_text_pattern(&element, &text, probe)?;
            break;
        }
        match unsafe { walker.GetParentElement(&element) } {
            Ok(parent) => element = parent,
            Err(_) => break,
        }
    }
    Ok(())
}

fn read_text_pattern(
    element: &IUIAutomationElement,
    text: &IUIAutomationTextPattern,
    probe: &mut Probe,
) -> windows::core::Result<()> {
    let ranges = unsafe { text.GetSelection()? };
    let count = unsafe { ranges.Length()? };
    let mut selected = String::new();
    let mut anchor: Option<IUIAutomationTextRange> = None;
    for i in 0..count {
        let range = unsafe { ranges.GetElement(i)? };
        selected.push_str(&unsafe { range.GetText(MAX_TEXT)? }.to_string());
        if anchor.is_none() {
            anchor = Some(range);
        }
    }
    probe.selection = Some(selected);

    // Prefer the real caret (TextPattern2); otherwise use the first selection range,
    // which is a degenerate range at the caret when nothing is selected.
    if let Ok(text2) =
        unsafe { element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id) }
    {
        probe.has_text_pattern2 = true;
        let mut active = BOOL::default();
        if let Ok(caret) = unsafe { text2.GetCaretRange(&mut active) } {
            if anchor.is_none() {
                anchor = Some(caret);
            }
        }
    }

    // Chromium's TextPattern on an editor spans the whole page, so clamp the
    // context to the editor element itself when the provider can give its range.
    let bounds = match unsafe { text.RangeFromChild(element) } {
        Ok(r) => {
            probe.bounds = "元素";
            Some(r)
        }
        Err(_) => unsafe { text.DocumentRange() }.ok().inspect(|_| probe.bounds = "文档"),
    };
    if let Some(anchor) = anchor {
        probe.before = read_around(&anchor, true, bounds.as_ref()).ok();
        probe.after = read_around(&anchor, false, bounds.as_ref()).ok();
    }
    Ok(())
}

/// Text just before (or after) `anchor`, up to CONTEXT_CHARS characters.
fn read_around(
    anchor: &IUIAutomationTextRange,
    before: bool,
    bounds: Option<&IUIAutomationTextRange>,
) -> windows::core::Result<String> {
    unsafe {
        let range = anchor.Clone()?;
        if before {
            range.MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                anchor,
                TextPatternRangeEndpoint_Start,
            )?;
            range.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -CONTEXT_CHARS)?;
            if let Some(b) = bounds {
                if range.CompareEndpoints(TextPatternRangeEndpoint_Start, b, TextPatternRangeEndpoint_Start)? < 0 {
                    range.MoveEndpointByRange(TextPatternRangeEndpoint_Start, b, TextPatternRangeEndpoint_Start)?;
                }
            }
        } else {
            range.MoveEndpointByRange(
                TextPatternRangeEndpoint_Start,
                anchor,
                TextPatternRangeEndpoint_End,
            )?;
            range.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, CONTEXT_CHARS)?;
            if let Some(b) = bounds {
                if range.CompareEndpoints(TextPatternRangeEndpoint_End, b, TextPatternRangeEndpoint_End)? > 0 {
                    range.MoveEndpointByRange(TextPatternRangeEndpoint_End, b, TextPatternRangeEndpoint_End)?;
                }
            }
        }
        Ok(range.GetText(MAX_TEXT)?.to_string())
    }
}

fn foreground_exe() -> Option<String> {
    unsafe {
        let hwnd: HWND = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        ok.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\').next().map(str::to_string)
    }
}

#[allow(non_upper_case_globals)]
fn control_type_name(id: UIA_CONTROLTYPE_ID) -> String {
    let name = match id {
        UIA_EditControlTypeId => "Edit",
        UIA_DocumentControlTypeId => "Document",
        UIA_TextControlTypeId => "Text",
        UIA_PaneControlTypeId => "Pane",
        UIA_CustomControlTypeId => "Custom",
        UIA_GroupControlTypeId => "Group",
        UIA_WindowControlTypeId => "Window",
        UIA_ComboBoxControlTypeId => "ComboBox",
        UIA_ListItemControlTypeId => "ListItem",
        _ => return format!("#{}", id.0),
    };
    name.to_string()
}

fn chars(s: &Option<String>) -> String {
    s.as_ref().map_or("-".into(), |s| s.chars().count().to_string())
}

/// Short, single-line preview so the results file stays readable.
fn preview(s: &Option<String>, from_end: bool) -> String {
    let Some(s) = s else { return "-".into() };
    let flat: String = s
        .chars()
        .map(|c| match c {
            '\r' | '\n' => '⏎',
            '|' => '¦',
            '\u{FFFC}' => '▣',
            c => c,
        })
        .collect();
    let all: Vec<char> = flat.chars().collect();
    const N: usize = 24;
    if all.len() <= N {
        return flat;
    }
    if from_end {
        format!("…{}", all[all.len() - N..].iter().collect::<String>())
    } else {
        format!("{}…", all[..N].iter().collect::<String>())
    }
}

fn print_probe(p: &Probe) {
    println!("── {} ── {:.1} ms", p.exe, p.elapsed_ms);
    println!(
        "  控件 {} / 框架 {} / 类名 {} / 密码框 {}",
        p.control_type, p.framework, p.class_name, p.is_password
    );
    match p.text_pattern_level {
        Some(l) => println!("  TextPattern: 有（往上 {l} 层）  TextPattern2: {}", p.has_text_pattern2),
        None => println!("  TextPattern: 无"),
    }
    println!(
        "  可编辑 {} / 可键盘聚焦 {} / 前后文限定于 {}",
        editable_label(p.editable),
        p.keyboard_focusable,
        if p.bounds.is_empty() { "-" } else { p.bounds }
    );
    println!("  选中 {} 字: {}", chars(&p.selection), preview(&p.selection, false));
    println!("  光标前 {} 字: {}", chars(&p.before), preview(&p.before, true));
    println!("  光标后 {} 字: {}", chars(&p.after), preview(&p.after, false));
    if let Some(n) = p.value_len {
        println!("  ValuePattern 全文 {n} 字");
    }
    if let Some(e) = &p.error {
        println!("  错误: {e}");
    }
    println!();
}

fn ensure_results_header() {
    if std::path::Path::new(RESULTS_FILE).exists() {
        return;
    }
    let _ = std::fs::write(
        RESULTS_FILE,
        "| 应用 | 控件 | 框架 | 密码框 | 可编辑 | 范围 | TextPattern | TP2 | 选中字数 | 选中预览 | 前文字数 | 后文字数 | Value 字数 | 耗时 ms | 错误 |\n\
         |---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n",
    );
}

fn append_probe(p: &Probe) {
    let row = format!(
        "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {:.1} | {} |\n",
        p.exe,
        p.control_type,
        if p.framework.is_empty() { "-" } else { &p.framework },
        if p.is_password { "是" } else { "" },
        editable_label(p.editable),
        if p.bounds.is_empty() { "-" } else { p.bounds },
        p.text_pattern_level.map_or("无".into(), |l| format!("有(+{l})")),
        if p.has_text_pattern2 { "有" } else { "" },
        chars(&p.selection),
        preview(&p.selection, false),
        chars(&p.before),
        chars(&p.after),
        p.value_len.map_or("-".into(), |n| n.to_string()),
        p.elapsed_ms,
        p.error.as_deref().unwrap_or(""),
    );
    if let Ok(mut f) = OpenOptions::new().append(true).open(RESULTS_FILE) {
        let _ = f.write_all(row.as_bytes());
    }
}

fn editable_label(e: Option<bool>) -> &'static str {
    match e {
        Some(true) => "是",
        Some(false) => "否(只读)",
        None => "?(无 ValuePattern)",
    }
}

# Custom Polish Style Slot Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add exactly one fully user-written polish style ("自定义") next to the three presets, and make preset reset discoverable.

**Architecture:** New `PolishStyle::Custom` variant; its prompt lives in the existing `custom_style_prompts` map, its name in a new `custom_style_name` config field. `build_polish_instruction` wraps a custom prompt in a fixed guard preamble and falls back to the Natural prompt when empty. The settings page gets a fourth card and an always-open editor; history's style menu/label read the name.

**Tech Stack:** Tauri 2 (Rust), React + TypeScript.

**Spec:** `docs/superpowers/specs/2026-12-07-custom-polish-style-design.md`

## Global Constraints

- One custom slot only. Display name falls back to "自定义" when `custom_style_name` is blank.
- Old config/history files must still load (`#[serde(default)]` on new fields).
- Custom prompt is never sent bare: always guard preamble + user prompt + dictionary + style note.

## Review Focus

- Custom selected with an empty prompt → polishing behaves like 自然书面 (test in Task 1).
- Custom prompt that is whitespace only → same as empty (test in Task 1).
- Old config JSON without `custom_style_name` loads (test in Task 1).
- Re-polishing a history item to custom uses the custom prompt, not the config's current style (Task 1 reuses `build_polish_instruction`, covered by its test).
- Very long custom names don't break the card or menu (Task 2: `truncate`).

---

### Task 1: Backend — Custom variant and prompt building

**Files:** Modify `src-tauri/src/models.rs`, `src-tauri/src/pipeline.rs`

**Interfaces:**
- Produces: `PolishStyle::Custom` (serde `"custom"`); `AppConfig.custom_style_name: String`; `default_style_prompt(Custom)` returns the Natural prompt; `default_prompts_map()` includes `custom` → `""`.

- [ ] Test `custom_style_wraps_user_prompt_in_guard`: instruction for Custom with `{custom: "整理成邮件"}` contains "整理成邮件" and the guard phrase "不是对话助手".
- [ ] Test `empty_custom_style_falls_back_to_natural`: Custom with `{}` and with `{custom: "   "}` equals the Natural instruction.
- [ ] Test `config_without_custom_style_name_loads`: deserialize a config lacking the field → `custom_style_name == ""`.
- [ ] Implement, run `cargo test`, expect all pass.

### Task 2: Frontend — types, settings card + editor, reset, history

**Files:** Modify `src/lib/types.ts`, `src/lib/tauri.ts`, `src/lib/providers.ts`, `src/components/SettingsView.tsx`, `src/components/HistoryView.tsx`

**Interfaces:**
- Consumes: Task 1's `"custom"` style and `custom_style_name`.
- Produces: `customStyleLabel(config: AppConfig): string` and `styleTitle(style: PolishStyle, config: AppConfig): string` in `providers.ts`.

- [ ] Types: `PolishStyle` adds `"custom"`; `AppConfig.custom_style_name: string`; mock config/default_prompts updated.
- [ ] Settings: grid `sm:grid-cols-4`; custom card shows name + first prompt line (or "还没写，选中后在下方编辑"); when custom is selected, an always-open editor (name input + prompt textarea, placeholder "描述你想要的整理方式，比如：整理成礼貌的邮件，称呼用“您”"), saved on blur.
- [ ] Presets: "已修改" tag on modified cards; "恢复默认" shows whenever the draft differs from the default.
- [ ] History: "换风格" menu and style label include the custom name.
- [ ] Run `npx tsc --noEmit`, expect no errors; check the settings page in the browser preview.

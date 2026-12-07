//! Which polish style one dictation uses: app rule or default at start,
//! manual changes while listening, locked once recording stops.

use serde::{Deserialize, Serialize};

use crate::models::{AppStyleRule, HistoryItem, PolishStyle, StyleSource};

/// The app in front when a dictation started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppIdentity {
    /// Lowercase exe file name, e.g. "wechat.exe".
    pub exe: String,
    pub display_name: String,
}

/// App rule wins over the default; rules match on exe name.
pub fn resolve_style(
    rules: &[AppStyleRule],
    app: Option<&AppIdentity>,
    default: PolishStyle,
) -> (PolishStyle, StyleSource) {
    app.and_then(|a| rules.iter().find(|r| r.exe == a.exe))
        .map(|r| (r.style, StyleSource::App))
        .unwrap_or((default, StyleSource::Default))
}

#[derive(Clone, Debug)]
pub struct DictationStyle {
    pub style: PolishStyle,
    pub source: StyleSource,
    pub app: Option<AppIdentity>,
    pub locked: bool,
    pub manually_changed: bool,
}

impl Default for DictationStyle {
    fn default() -> Self {
        Self {
            style: PolishStyle::Natural,
            source: StyleSource::Default,
            app: None,
            locked: false,
            manually_changed: false,
        }
    }
}

impl DictationStyle {
    pub fn begin(rules: &[AppStyleRule], app: Option<AppIdentity>, default: PolishStyle) -> Self {
        let (style, source) = resolve_style(rules, app.as_ref(), default);
        Self { style, source, app, locked: false, manually_changed: false }
    }

    /// Manual choice for this dictation only. Ignored once locked.
    pub fn select(&mut self, style: PolishStyle) -> bool {
        if self.locked {
            return false;
        }
        self.style = style;
        self.source = StyleSource::Manual;
        self.manually_changed = true;
        true
    }

    pub fn lock(&mut self) {
        self.locked = true;
    }

    /// Offer "always use this in <app>" only after a manual change in a known app.
    pub fn offer_rule(&self) -> bool {
        self.manually_changed && self.app.is_some()
    }
}

pub fn upsert_rule(rules: &mut Vec<AppStyleRule>, app: &AppIdentity, style: PolishStyle) {
    if let Some(r) = rules.iter_mut().find(|r| r.exe == app.exe) {
        r.style = style;
        r.display_name = app.display_name.clone();
    } else {
        rules.push(AppStyleRule {
            exe: app.exe.clone(),
            display_name: app.display_name.clone(),
            style,
        });
    }
}

/// Main-row digit keys 1-4; numpad and other keys are not style keys.
pub fn digit_vk_to_style(vk: u32) -> Option<PolishStyle> {
    match vk {
        0x31 => Some(PolishStyle::Light),
        0x32 => Some(PolishStyle::Natural),
        0x33 => Some(PolishStyle::Concise),
        0x34 => Some(PolishStyle::Custom),
        _ => None,
    }
}

/// Apps seen in history, newest first, unique by exe.
pub fn recent_apps(history: &[HistoryItem], limit: usize) -> Vec<AppIdentity> {
    let mut out: Vec<AppIdentity> = Vec::new();
    for item in history {
        if out.len() >= limit {
            break;
        }
        let Some(exe) = item.app_exe.as_deref().filter(|e| !e.is_empty()) else {
            continue;
        };
        if out.iter().any(|a| a.exe == exe) {
            continue;
        }
        let display_name = item
            .app_name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| exe.trim_end_matches(".exe").to_string());
        out.push(AppIdentity { exe: exe.to_string(), display_name });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ProviderId, RecordStatus};

    fn wechat() -> AppIdentity {
        AppIdentity { exe: "wechat.exe".into(), display_name: "微信".into() }
    }

    fn rule(exe: &str, style: PolishStyle) -> AppStyleRule {
        AppStyleRule { exe: exe.into(), display_name: exe.into(), style }
    }

    #[test]
    fn resolve_prefers_rule_over_default() {
        let rules = vec![rule("wechat.exe", PolishStyle::Concise)];
        assert_eq!(
            resolve_style(&rules, Some(&wechat()), PolishStyle::Natural),
            (PolishStyle::Concise, StyleSource::App)
        );
    }

    #[test]
    fn resolve_falls_back_to_default() {
        let rules = vec![rule("wechat.exe", PolishStyle::Concise)];
        assert_eq!(
            resolve_style(&rules, None, PolishStyle::Natural),
            (PolishStyle::Natural, StyleSource::Default)
        );
        let code = AppIdentity { exe: "code.exe".into(), display_name: "VS Code".into() };
        assert_eq!(
            resolve_style(&rules, Some(&code), PolishStyle::Natural),
            (PolishStyle::Natural, StyleSource::Default)
        );
    }

    #[test]
    fn resolve_uses_rule_even_for_custom() {
        let rules = vec![rule("wechat.exe", PolishStyle::Custom)];
        assert_eq!(
            resolve_style(&rules, Some(&wechat()), PolishStyle::Natural),
            (PolishStyle::Custom, StyleSource::App)
        );
    }

    #[test]
    fn select_then_lock_keeps_selection() {
        let mut d = DictationStyle::begin(&[], None, PolishStyle::Natural);
        assert!(d.select(PolishStyle::Concise));
        d.lock();
        assert_eq!(d.style, PolishStyle::Concise);
        assert_eq!(d.source, StyleSource::Manual);
        assert!(d.locked);
    }

    #[test]
    fn select_after_lock_is_ignored() {
        let mut d = DictationStyle::begin(&[], None, PolishStyle::Natural);
        d.lock();
        assert!(!d.select(PolishStyle::Light));
        assert_eq!(d.style, PolishStyle::Natural);
        assert_eq!(d.source, StyleSource::Default);
    }

    #[test]
    fn offer_rule_requires_manual_change_and_app() {
        let d = DictationStyle::begin(&[], Some(wechat()), PolishStyle::Natural);
        assert!(!d.offer_rule());
        let mut no_app = DictationStyle::begin(&[], None, PolishStyle::Natural);
        no_app.select(PolishStyle::Light);
        assert!(!no_app.offer_rule());
        let mut both = DictationStyle::begin(&[], Some(wechat()), PolishStyle::Natural);
        both.select(PolishStyle::Light);
        assert!(both.offer_rule());
    }

    #[test]
    fn upsert_rule_replaces_existing_exe() {
        let mut rules = Vec::new();
        upsert_rule(&mut rules, &wechat(), PolishStyle::Light);
        upsert_rule(&mut rules, &wechat(), PolishStyle::Concise);
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].style, PolishStyle::Concise);
        assert_eq!(rules[0].display_name, "微信");
    }

    #[test]
    fn digit_mapping() {
        assert_eq!(digit_vk_to_style(0x31), Some(PolishStyle::Light));
        assert_eq!(digit_vk_to_style(0x32), Some(PolishStyle::Natural));
        assert_eq!(digit_vk_to_style(0x33), Some(PolishStyle::Concise));
        assert_eq!(digit_vk_to_style(0x34), Some(PolishStyle::Custom));
        assert_eq!(digit_vk_to_style(0x30), None);
        assert_eq!(digit_vk_to_style(0x35), None);
        assert_eq!(digit_vk_to_style(0x61), None);
    }

    fn item(id: &str, exe: Option<&str>) -> HistoryItem {
        HistoryItem {
            id: id.into(),
            created_at: "2026-12-07T00:00:00Z".into(),
            duration_ms: 1,
            provider: ProviderId::Gemini,
            style: PolishStyle::Natural,
            raw_text: String::new(),
            polished_text: String::new(),
            status: RecordStatus::Success,
            audio_file: None,
            error_message: None,
            app_exe: exe.map(String::from),
            app_name: exe.map(|e| e.trim_end_matches(".exe").to_string()),
        }
    }

    #[test]
    fn recent_apps_dedupes_and_keeps_order() {
        let history = vec![
            item("1", Some("wechat.exe")),
            item("2", None),
            item("3", Some("code.exe")),
            item("4", Some("wechat.exe")),
            item("5", Some("winword.exe")),
        ];
        let apps: Vec<String> = recent_apps(&history, 2).into_iter().map(|a| a.exe).collect();
        assert_eq!(apps, vec!["wechat.exe", "code.exe"]);
        assert_eq!(recent_apps(&history, 10).len(), 3);
    }
}

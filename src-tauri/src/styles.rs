//! The style library: the ordered list of polish styles in `AppConfig.styles`.
//! The first four are the quick switch (capsule picker, keys 1-4, tray).

use crate::models::{AppConfig, PolishStyle, StyleDef};

/// How many styles the quick switch shows.
pub const QUICK_COUNT: usize = 4;

/// Name shown for a user style left unnamed.
const UNNAMED: &str = "自定义";

pub const BUILTINS: [(PolishStyle, &str); 3] = [
    (PolishStyle::Light, "轻度清理"),
    (PolishStyle::Natural, "自然书面"),
    (PolishStyle::Concise, "精炼要点"),
];

pub fn is_builtin(id: &PolishStyle) -> bool {
    BUILTINS.iter().any(|(b, _)| b == id)
}

pub fn builtin_defs() -> Vec<StyleDef> {
    BUILTINS
        .iter()
        .map(|(id, name)| StyleDef { id: id.clone(), name: name.to_string(), prompt: String::new() })
        .collect()
}

pub fn find<'a>(styles: &'a [StyleDef], id: &PolishStyle) -> Option<&'a StyleDef> {
    styles.iter().find(|s| &s.id == id)
}

/// The name a style is shown by.
pub fn display_name(styles: &[StyleDef], id: &PolishStyle) -> String {
    if let Some((_, name)) = BUILTINS.iter().find(|(b, _)| b == id) {
        return name.to_string();
    }
    match find(styles, id) {
        Some(def) if !def.name.trim().is_empty() => def.name.trim().to_string(),
        _ => UNNAMED.to_string(),
    }
}

/// The quick-switch styles, in order (up to `quick_count`, capped at `QUICK_COUNT`).
pub fn quick(styles: &[StyleDef], quick_count: usize) -> Vec<PolishStyle> {
    styles.iter().take(quick_count.min(QUICK_COUNT)).map(|s| s.id.clone()).collect()
}

/// The style in quick-switch slot `index` (0-based), if there is one.
pub fn quick_slot(styles: &[StyleDef], quick_count: usize, index: usize) -> Option<PolishStyle> {
    if index >= quick_count.min(QUICK_COUNT) {
        return None;
    }
    styles.get(index).map(|s| s.id.clone())
}

/// Brings a config into shape: builds the library from the pre-library fields
/// when it is empty, keeps the built-ins present, drops duplicate ids, and
/// points the default and app rules that name a missing style at "natural".
/// Returns whether anything changed.
pub fn normalize(cfg: &mut AppConfig) -> bool {
    let before = (
        cfg.styles.clone(),
        cfg.quick_count,
        cfg.polish_style.clone(),
        cfg.app_style_rules.clone(),
        cfg.custom_style_prompts.len(),
        cfg.custom_style_name.clone(),
    );

    if cfg.styles.is_empty() {
        cfg.styles = migrate_legacy(cfg);
    }
    cfg.quick_count = cfg.quick_count.min(QUICK_COUNT);
    cfg.custom_style_prompts.clear();
    cfg.custom_style_name.clear();

    let mut seen = std::collections::HashSet::new();
    cfg.styles.retain(|s| !s.id.as_str().trim().is_empty() && seen.insert(s.id.clone()));
    for (id, name) in BUILTINS.iter() {
        match cfg.styles.iter_mut().find(|s| &s.id == id) {
            Some(def) => def.name = name.to_string(),
            None => cfg.styles.push(StyleDef { id: id.clone(), name: name.to_string(), prompt: String::new() }),
        }
    }

    let known = |id: &PolishStyle, styles: &[StyleDef]| find(styles, id).is_some();
    if !known(&cfg.polish_style, &cfg.styles) {
        cfg.polish_style = PolishStyle::Natural;
    }
    let styles = cfg.styles.clone();
    for rule in cfg.app_style_rules.iter_mut() {
        if !known(&rule.style, &styles) {
            rule.style = PolishStyle::Natural;
        }
    }

    before
        != (
            cfg.styles.clone(),
            cfg.quick_count,
            cfg.polish_style.clone(),
            cfg.app_style_rules.clone(),
            cfg.custom_style_prompts.len(),
            cfg.custom_style_name.clone(),
        )
}

/// The library for a config from before it existed: the built-ins in their old
/// 1-4 order, plus the old custom style when it was written or in use.
fn migrate_legacy(cfg: &AppConfig) -> Vec<StyleDef> {
    let mut out: Vec<StyleDef> = BUILTINS
        .iter()
        .map(|(id, name)| StyleDef {
            id: id.clone(),
            name: name.to_string(),
            prompt: cfg.custom_style_prompts.get(id).map(|p| p.trim().to_string()).unwrap_or_default(),
        })
        .collect();
    let custom_prompt = cfg
        .custom_style_prompts
        .get(&PolishStyle::Custom)
        .map(|p| p.trim().to_string())
        .unwrap_or_default();
    let custom_used = cfg.polish_style == PolishStyle::Custom
        || cfg.app_style_rules.iter().any(|r| r.style == PolishStyle::Custom);
    if !custom_prompt.is_empty() || custom_used {
        let name = cfg.custom_style_name.trim();
        out.push(StyleDef {
            id: PolishStyle::Custom,
            name: if name.is_empty() { UNNAMED.to_string() } else { name.to_string() },
            prompt: custom_prompt,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AppStyleRule;

    fn ids(cfg: &AppConfig) -> Vec<&str> {
        cfg.styles.iter().map(|s| s.id.as_str()).collect()
    }

    fn user(id: &str, name: &str, prompt: &str) -> StyleDef {
        StyleDef { id: PolishStyle::new(id), name: name.into(), prompt: prompt.into() }
    }

    #[test]
    fn default_config_has_the_three_builtins() {
        let cfg = AppConfig::default();
        assert_eq!(ids(&cfg), vec!["light", "natural", "concise"]);
    }

    #[test]
    fn old_config_migrates_builtin_overrides_and_custom_style() {
        let mut cfg = AppConfig::default();
        cfg.styles.clear();
        cfg.custom_style_prompts.insert(PolishStyle::Concise, "只要要点".into());
        cfg.custom_style_prompts.insert(PolishStyle::Custom, "整理成邮件".into());
        cfg.custom_style_name = "邮件".into();
        cfg.polish_style = PolishStyle::Custom;

        assert!(normalize(&mut cfg));
        assert_eq!(ids(&cfg), vec!["light", "natural", "concise", "custom"]);
        assert_eq!(cfg.styles[2].prompt, "只要要点");
        assert_eq!(cfg.styles[3].name, "邮件");
        assert_eq!(cfg.styles[3].prompt, "整理成邮件");
        assert_eq!(cfg.polish_style, PolishStyle::Custom);
        assert!(cfg.custom_style_prompts.is_empty());
        assert!(cfg.custom_style_name.is_empty());
    }

    #[test]
    fn unused_empty_custom_style_is_not_migrated() {
        let mut cfg = AppConfig::default();
        cfg.styles.clear();
        normalize(&mut cfg);
        assert_eq!(ids(&cfg), vec!["light", "natural", "concise"]);
    }

    #[test]
    fn custom_style_used_by_an_app_rule_is_migrated_even_if_blank() {
        let mut cfg = AppConfig::default();
        cfg.styles.clear();
        cfg.app_style_rules.push(AppStyleRule {
            exe: "outlook.exe".into(),
            display_name: "Outlook".into(),
            style: PolishStyle::Custom,
        });
        normalize(&mut cfg);
        assert_eq!(ids(&cfg), vec!["light", "natural", "concise", "custom"]);
        assert_eq!(cfg.styles[3].name, "自定义");
        assert_eq!(cfg.app_style_rules[0].style, PolishStyle::Custom);
    }

    #[test]
    fn missing_builtins_come_back_and_duplicates_go() {
        let mut cfg = AppConfig::default();
        cfg.styles = vec![user("u-1", "邮件", "x"), user("u-1", "重复", "y"), user("natural", "改名", "")];
        normalize(&mut cfg);
        assert_eq!(ids(&cfg), vec!["u-1", "natural", "light", "concise"]);
        assert_eq!(cfg.styles[0].name, "邮件");
        assert_eq!(cfg.styles[1].name, "自然书面", "built-in names are fixed");
    }

    #[test]
    fn default_and_rules_pointing_at_missing_styles_fall_back_to_natural() {
        let mut cfg = AppConfig::default();
        cfg.polish_style = PolishStyle::new("u-gone");
        cfg.app_style_rules.push(AppStyleRule {
            exe: "wechat.exe".into(),
            display_name: "微信".into(),
            style: PolishStyle::new("u-gone"),
        });
        assert!(normalize(&mut cfg));
        assert_eq!(cfg.polish_style, PolishStyle::Natural);
        assert_eq!(cfg.app_style_rules[0].style, PolishStyle::Natural);
    }

    #[test]
    fn normalize_reports_no_change_on_a_clean_config() {
        let mut cfg = AppConfig::default();
        assert!(!normalize(&mut cfg));
    }

    #[test]
    fn display_names() {
        let styles = vec![user("u-1", "邮件", ""), user("u-2", "  ", "")];
        assert_eq!(display_name(&styles, &PolishStyle::Concise), "精炼要点");
        assert_eq!(display_name(&styles, &PolishStyle::new("u-1")), "邮件");
        assert_eq!(display_name(&styles, &PolishStyle::new("u-2")), "自定义");
    }

    #[test]
    fn quick_switch_respects_quick_count_up_to_four() {
        let mut cfg = AppConfig::default();
        cfg.styles.insert(0, user("u-1", "邮件", ""));
        cfg.styles.push(user("u-2", "代码", ""));
        assert_eq!(
            quick(&cfg.styles, 4).iter().map(|s| s.as_str()).collect::<Vec<_>>(),
            vec!["u-1", "light", "natural", "concise"]
        );
        assert_eq!(
            quick(&cfg.styles, 3).iter().map(|s| s.as_str()).collect::<Vec<_>>(),
            vec!["u-1", "light", "natural"]
        );
        assert!(quick(&cfg.styles, 0).is_empty());
        assert_eq!(quick(&cfg.styles, 9).len(), 4, "capped at QUICK_COUNT");

        assert_eq!(quick_slot(&cfg.styles, 3, 0), Some(PolishStyle::new("u-1")));
        assert_eq!(quick_slot(&cfg.styles, 3, 2), Some(PolishStyle::Natural));
        assert_eq!(quick_slot(&cfg.styles, 3, 3), None, "slot 4 is outside quick_count=3");
        assert_eq!(quick_slot(&cfg.styles, 4, 4), None, "slot 5 is not a quick slot");

        cfg.quick_count = 99;
        assert!(normalize(&mut cfg));
        assert_eq!(cfg.quick_count, 4);
    }

    #[test]
    fn library_round_trips_through_toml_without_legacy_fields() {
        let mut cfg = AppConfig::default();
        cfg.styles.push(user("u-1", "邮件", "整理成邮件"));
        let text = toml::to_string(&cfg).unwrap();
        assert!(!text.contains("custom_style_prompts"));
        assert!(!text.contains("custom_style_name"));
        let back: AppConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.styles, cfg.styles);
    }
}

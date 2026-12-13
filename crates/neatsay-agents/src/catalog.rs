//! The agents NeatSay can hand a task to. Every agent is data: the built-in
//! entries ship as `catalog.json`, the user can add their own and turn any off.
//! Nothing elsewhere in the app knows about a particular agent.

use crate::models::AppConfig;
pub use neatsay_models::{AgentEntry, Launch, Quirks};
use std::path::Path;

const REQUIRES_PATH: &str = "${requires_path}";

/// The entries shipped with NeatSay, in display order.
pub fn builtin_entries() -> Vec<AgentEntry> {
    let mut entries: Vec<AgentEntry> =
        serde_json::from_str(include_str!("catalog.json")).expect("catalog.json is valid");
    for e in &mut entries {
        e.builtin = true;
    }
    entries
}

/// Built-ins the user has not turned off, then the user's own entries; a user
/// entry with a built-in's id takes that entry's place.
pub fn effective_entries(config: &AppConfig) -> Vec<AgentEntry> {
    let mut out: Vec<AgentEntry> = builtin_entries()
        .into_iter()
        .filter(|e| !config.disabled_agents.contains(&e.id))
        .collect();
    for custom in &config.custom_agents {
        let mut custom = custom.clone();
        custom.builtin = false;
        match out.iter_mut().find(|e| e.id == custom.id) {
            Some(slot) => *slot = custom,
            None => out.push(custom),
        }
    }
    out
}

/// The entry's extra environment with `${requires_path}` filled in; a variable
/// that needs the path is left out when there is none.
pub fn expand_env(entry: &AgentEntry, requires_path: Option<&Path>) -> Vec<(String, String)> {
    entry
        .env
        .iter()
        .filter_map(|(k, v)| {
            if v.contains(REQUIRES_PATH) {
                let path = requires_path?.to_string_lossy();
                Some((k.clone(), v.replace(REQUIRES_PATH, &path)))
            } else {
                Some((k.clone(), v.clone()))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AppConfig;
    use std::path::Path;

    fn ids(entries: &[AgentEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.id.as_str()).collect()
    }

    #[test]
    fn builtins_parse_and_cover_seven_agents() {
        let all = builtin_entries();
        assert_eq!(ids(&all), ["claude", "codex", "opencode", "pi", "omp", "antigravity", "muse"]);
        let command = |id: &str| all.iter().find(|e| e.id == id).unwrap().launch.clone();
        let cmd = |p: &str, a: &[&str]| Launch::Command { program: p.into(), args: a.iter().map(|s| s.to_string()).collect() };
        assert_eq!(command("opencode"), cmd("opencode", &["acp"]));
        assert_eq!(command("omp"), cmd("omp", &["acp"]));
        assert_eq!(command("muse"), cmd("muse", &["acp"]));
        for id in ["opencode", "omp", "muse"] {
            let e = all.iter().find(|e| e.id == id).unwrap();
            assert_eq!(e.requires.as_deref(), Some(match &e.launch { Launch::Command { program, .. } => program.as_str(), _ => "" }));
        }
        for id in ["omp", "muse", "pi"] {
            assert!(all.iter().find(|e| e.id == id).unwrap().experimental, "{id} is experimental");
        }
        assert!(all.iter().all(|e| e.builtin));
        assert!(all.iter().find(|e| e.id == "pi").unwrap().experimental);
        let agy = all.iter().find(|e| e.id == "antigravity").unwrap();
        assert_eq!(agy.requires.as_deref(), Some("agy"));
        assert_eq!(agy.launch, Launch::Command { program: "agy".into(), args: vec!["acp".into()] });
        let claude = all.iter().find(|e| e.id == "claude").unwrap();
        assert!(matches!(&claude.launch, Launch::NpmAdapter { package, bin, .. }
            if package == "@agentclientprotocol/claude-agent-acp" && bin == "claude-agent-acp"));
    }

    #[test]
    fn disabled_and_custom_merge() {
        let mine = AgentEntry {
            id: "mine".into(),
            name: "Mine".into(),
            requires: None,
            launch: Launch::Command { program: "mine".into(), args: vec!["--acp".into()] },
            env: Default::default(),
            quirks: Quirks::default(),
            experimental: false,
            builtin: false,
        };
        let my_claude = AgentEntry { id: "claude".into(), name: "My Claude".into(), ..mine.clone() };
        let config = AppConfig {
            disabled_agents: vec!["codex".into()],
            custom_agents: vec![my_claude, mine],
            ..Default::default()
        };
        let merged = effective_entries(&config);
        assert_eq!(ids(&merged), ["claude", "opencode", "pi", "omp", "antigravity", "muse", "mine"]);
        let claude = &merged[0];
        assert_eq!(claude.name, "My Claude");
        assert!(!claude.builtin);
    }

    #[test]
    fn env_expands_requires_path() {
        let claude = builtin_entries().into_iter().find(|e| e.id == "claude").unwrap();
        assert_eq!(
            expand_env(&claude, Some(Path::new("C:\\x\\claude.exe"))),
            vec![("CLAUDE_CODE_EXECUTABLE".to_string(), "C:\\x\\claude.exe".to_string())]
        );
        assert!(expand_env(&claude, None).is_empty());
    }

    #[test]
    fn old_config_without_agent_fields_loads() {
        let config: AppConfig = toml::from_str("active_provider = \"openai\"\n").unwrap();
        assert!(!config.agent_mode);
        assert!(config.default_agent.is_none());
        assert!(config.custom_agents.is_empty());
    }

    #[test]
    fn custom_entries_round_trip_through_toml() {
        let config = AppConfig {
            custom_agents: builtin_entries(),
            ..Default::default()
        };
        let text = toml::to_string(&config).unwrap();
        let back: AppConfig = toml::from_str(&text).unwrap();
        // `builtin` is the loader's to set, never stored.
        assert!(back.custom_agents.iter().all(|e| !e.builtin));
        assert_eq!(ids(&back.custom_agents), ids(&config.custom_agents));
        assert_eq!(back.custom_agents[0].env, config.custom_agents[0].env);
    }

    #[test]
    fn builtin_flag_reaches_the_ui_but_is_not_stored_for_custom() {
        let b = builtin_entries().remove(0);
        assert_eq!(serde_json::to_value(&b).unwrap()["builtin"], serde_json::json!(true));
        let mut c = b.clone();
        c.builtin = false;
        assert!(serde_json::to_value(&c).unwrap().get("builtin").is_none());
    }

}

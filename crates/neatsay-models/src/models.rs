use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    Gemini,
    Openai,
    Siliconflow,
    Dashscope,
    Deepseek,
    Groq,
    Custom,
    /// Volcengine Doubao: speech recognition only.
    Doubao,
    /// Deepgram: streaming speech recognition only.
    Deepgram,
    /// Zhipu AI (BigModel): GLM-ASR + GLM LLM.
    Zhipu,
    /// iFlytek RTASR: streaming speech recognition only.
    Xfyun,
}

impl ProviderId {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Gemini => "Google Gemini",
            Self::Openai => "OpenAI",
            Self::Siliconflow => "硅基流动",
            Self::Dashscope => "阿里云百炼",
            Self::Deepseek => "DeepSeek",
            Self::Groq => "Groq",
            Self::Custom => "自定义接口",
            Self::Doubao => "豆包",
            Self::Deepgram => "Deepgram",
            Self::Zhipu => "智谱 AI",
            Self::Xfyun => "科大讯飞",
        }
    }

    pub fn is_asr_only(&self) -> bool {
        matches!(self, Self::Doubao | Self::Deepgram | Self::Xfyun)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeedTier {
    Balanced,
    Fast,
}

/// A polish style's id. Built-ins are "light", "natural" and "concise"; "custom"
/// is the one user style from before the style library, and newer user styles
/// get ids like "u-lq3k9z". Stored as a bare string, so old configs still read.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PolishStyle(pub std::borrow::Cow<'static, str>);

#[allow(non_upper_case_globals)]
impl PolishStyle {
    pub const Light: PolishStyle = PolishStyle(std::borrow::Cow::Borrowed("light"));
    pub const Natural: PolishStyle = PolishStyle(std::borrow::Cow::Borrowed("natural"));
    pub const Concise: PolishStyle = PolishStyle(std::borrow::Cow::Borrowed("concise"));
    /// The single user style from before the style library.
    pub const Custom: PolishStyle = PolishStyle(std::borrow::Cow::Borrowed("custom"));

    pub fn new(id: impl Into<String>) -> Self {
        PolishStyle(std::borrow::Cow::Owned(id.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One entry of the style library. For a built-in, `name` is ignored and an
/// empty `prompt` means its default prompt; for a user style both are the user's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyleDef {
    pub id: PolishStyle,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub prompt: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingMode {
    #[default]
    Off,
    Auto,
    On,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordStatus {
    #[default]
    Success,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LivePreviewMode {
    #[default]
    Asr,
    AsrAndPolish,
    Off,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DailyStat {
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub chars: u64,
    #[serde(default)]
    pub duration_ms: u64,
    /// Dictations per local hour (24 slots). Empty for days recorded before this existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hours: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerMode {
    Auto,
    Hold,
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Light,
    Dark,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlipHotkey {
    pub vk_code: u32,
    pub label: String,
}

impl Default for FlipHotkey {
    fn default() -> Self {
        Self {
            vk_code: 0xA1,
            label: "右 Shift".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    #[serde(default)]
    pub keys: Vec<u32>,
    #[serde(default)]
    pub vk_code: u32,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    pub label: String,
}

impl Default for HotkeyBinding {
    fn default() -> Self {
        #[cfg(target_os = "macos")]
        let label = "右 Option".to_string();
        #[cfg(not(target_os = "macos"))]
        let label = "右 Alt".to_string();
        Self {
            keys: vec![0xA5], // VK_RMENU (Right Alt / Right Option)
            vk_code: 0xA5,
            ctrl: false,
            alt: false,
            shift: false,
            label,
        }
    }
}

impl HotkeyBinding {
    /// Returns the active list of Windows virtual-key codes required for this chord.
    /// Falls back to legacy single-key + modifier flags when `keys` is empty.
    pub fn effective_keys(&self) -> Vec<u32> {
        let mut out = Vec::new();
        if !self.keys.is_empty() {
            for &k in &self.keys {
                if k != 0 && !out.contains(&k) {
                    out.push(k);
                }
            }
            return out;
        }
        if self.ctrl {
            out.push(0x11); // VK_CONTROL
        }
        if self.alt {
            out.push(0x12); // VK_MENU
        }
        if self.shift {
            out.push(0x10); // VK_SHIFT
        }
        if self.vk_code != 0 && !out.contains(&self.vk_code) {
            out.push(self.vk_code);
        }
        out
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProviderCredential {
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub custom_base_url: Option<String>,
    #[serde(default)]
    pub custom_asr_model: Option<String>,
    #[serde(default)]
    pub custom_llm_model: Option<String>,
    /// Run an offline pass alongside the stream and use it as the final text.
    /// Off by default: the streaming result is final. Doubao only, for now.
    #[serde(default)]
    pub asr_offline_final: bool,
    /// Advanced request parameters as JSON text, merged into the provider's requests.
    #[serde(default)]
    pub asr_extra: Option<String>,
}

fn default_history_retention_days() -> u32 {
    30
}

fn default_quick_count() -> usize {
    crate::styles::QUICK_COUNT
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub active_provider: ProviderId,
    #[serde(default)]
    pub split_providers: bool,
    #[serde(default)]
    pub asr_provider: Option<ProviderId>,
    #[serde(default)]
    pub llm_provider: Option<ProviderId>,
    pub speed_tier: SpeedTier,
    #[serde(default)]
    pub credentials: HashMap<ProviderId, ProviderCredential>,
    #[serde(default)]
    pub skip_polish: bool,
    #[serde(default)]
    pub hotkey: HotkeyBinding,
    /// Single key tapped while listening to flip between dictation and the agent.
    #[serde(default)]
    pub flip_hotkey: FlipHotkey,
    pub trigger_mode: TriggerMode,
    #[serde(default)]
    pub live_preview_mode: LivePreviewMode,
    pub polish_style: PolishStyle,
    #[serde(default)]
    pub thinking_mode: ThinkingMode,
    /// Before the style library: prompt overrides per style. Read once to
    /// migrate into `styles`, never written back.
    #[serde(default, skip_serializing)]
    pub custom_style_prompts: HashMap<PolishStyle, String>,
    #[serde(default)]
    pub custom_style_note: String,
    /// Before the style library: name of the one user style. Migration only.
    #[serde(default, skip_serializing)]
    pub custom_style_name: String,
    /// The style library, in the user's order; the leading `quick_count`
    /// (up to four) are the quick switch (capsule picker, keys 1-4, tray).
    #[serde(default)]
    pub styles: Vec<StyleDef>,
    /// How many leading styles in `styles` appear in the quick switch (0..=4).
    #[serde(default = "default_quick_count")]
    pub quick_count: usize,
    #[serde(default)]
    pub microphone: Option<String>,
    pub theme: ThemeMode,
    pub sound_cue: bool,
    pub autostart: bool,
    pub onboarding_completed: bool,
    #[serde(default)]
    pub typing_cpm: Option<u32>,
    #[serde(default = "default_history_retention_days")]
    pub history_retention_days: u32,
    /// Per-app polish style, matched on lowercase exe name.
    #[serde(default)]
    pub app_style_rules: Vec<AppStyleRule>,
    /// Keys 1-4 switch the style while listening.
    #[serde(default)]
    pub style_hotkeys_enabled: bool,
    /// Download and apply updates in the background.
    #[serde(default = "default_true")]
    pub auto_update: bool,
    /// Version that last ran; a lower value on startup means "show what's new".
    #[serde(default)]
    pub last_seen_version: String,
    /// Click-picks in the capsule style picker (retires at 3, or immediately on wheel).
    #[serde(default)]
    pub wheel_style_hint_count: u8,
    /// With text selected in the app in front, the hotkey rewrites it by voice.
    #[serde(default = "default_true")]
    pub rewrite_selection: bool,
    /// Outside a text field, the hotkey hands the spoken task to `default_agent`.
    #[serde(default)]
    pub agent_mode: bool,
    /// Answer the agent's permission asks with "allow once" without showing them.
    #[serde(default = "default_true")]
    pub agent_auto_approve: bool,
    #[serde(default)]
    pub default_agent: Option<String>,
    /// The user's own agents; one with a built-in's id replaces it.
    #[serde(default)]
    pub custom_agents: Vec<crate::agent::AgentEntry>,
    /// Built-in agents turned off, by id.
    #[serde(default)]
    pub disabled_agents: Vec<String>,
    /// Hide the floating overlay capsule from screen recordings and screenshots.
    #[serde(default)]
    pub hide_overlay_from_capture: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppStyleRule {
    pub exe: String,
    pub display_name: String,
    pub style: PolishStyle,
}

/// Where the style of the current dictation came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleSource {
    #[default]
    Default,
    App,
    Manual,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            active_provider: ProviderId::Gemini,
            split_providers: false,
            asr_provider: None,
            llm_provider: None,
            speed_tier: SpeedTier::Balanced,
            credentials: HashMap::new(),
            skip_polish: false,
            hotkey: HotkeyBinding::default(),
            flip_hotkey: FlipHotkey::default(),
            trigger_mode: TriggerMode::Toggle,
            live_preview_mode: LivePreviewMode::Asr,
            polish_style: PolishStyle::Natural,
            thinking_mode: ThinkingMode::Off,
            custom_style_prompts: HashMap::new(),
            custom_style_note: String::new(),
            custom_style_name: String::new(),
            styles: crate::styles::builtin_defs(),
            quick_count: crate::styles::QUICK_COUNT,
            microphone: None,
            theme: ThemeMode::Light,
            sound_cue: true,
            autostart: false,
            onboarding_completed: false,
            typing_cpm: None,
            history_retention_days: default_history_retention_days(),
            app_style_rules: Vec::new(),
            style_hotkeys_enabled: false,
            auto_update: true,
            last_seen_version: String::new(),
            wheel_style_hint_count: 0,
            rewrite_selection: true,
            agent_mode: false,
            agent_auto_approve: true,
            default_agent: None,
            custom_agents: Vec::new(),
            disabled_agents: Vec::new(),
            hide_overlay_from_capture: false,
        }
    }
}

impl AppConfig {
    pub fn effective_asr_provider(&self) -> ProviderId {
        if self.split_providers {
            self.asr_provider.unwrap_or(self.active_provider)
        } else {
            self.active_provider
        }
    }

    pub fn effective_llm_provider(&self) -> ProviderId {
        if self.split_providers {
            self.llm_provider.unwrap_or(self.active_provider)
        } else {
            self.active_provider
        }
    }

    pub fn credential_for(&self, provider: ProviderId) -> ProviderCredential {
        self.credentials.get(&provider).cloned().unwrap_or_default()
    }

    pub fn is_provider_ready(&self, provider: ProviderId, for_asr: bool) -> bool {
        if for_asr && provider == ProviderId::Deepseek {
            return false;
        }
        if !for_asr && provider.is_asr_only() {
            return false;
        }
        let cred = self.credential_for(provider);
        let has_key = !cred.api_key.trim().is_empty();
        if provider == ProviderId::Custom {
            let has_url = cred
                .custom_base_url
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            let has_model = if for_asr {
                cred.custom_asr_model
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
            } else {
                cred.custom_llm_model
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
            };
            has_key && has_url && has_model
        } else {
            has_key
        }
    }

    pub fn is_active_provider_ready(&self) -> bool {
        if self.split_providers {
            let asr = self.effective_asr_provider();
            if !self.is_provider_ready(asr, true) {
                return false;
            }
            if self.skip_polish {
                return true;
            }
            let llm = self.effective_llm_provider();
            self.is_provider_ready(llm, false)
        } else {
            self.is_provider_ready(self.active_provider, true)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryItem {
    pub id: String,
    pub created_at: String,
    pub duration_ms: u64,
    pub provider: ProviderId,
    pub style: PolishStyle,
    pub raw_text: String,
    pub polished_text: String,
    #[serde(default)]
    pub status: RecordStatus,
    #[serde(default)]
    pub audio_file: Option<String>,
    #[serde(default)]
    pub error_message: Option<String>,
    /// Lowercase exe of the app in front when dictation started.
    #[serde(default)]
    pub app_exe: Option<String>,
    #[serde(default)]
    pub app_name: Option<String>,
    /// The style's name when this was dictated, so the row still reads right
    /// after the style is renamed or deleted.
    #[serde(default)]
    pub style_name: Option<String>,
    /// Set when this rewrote selected text: the text as it was. `raw_text` is
    /// then the spoken instruction and `polished_text` the replacement.
    #[serde(default)]
    pub rewrite_source: Option<String>,
    /// Set when this was a task handed to an agent: `raw_text` is the spoken
    /// task and `polished_text` the agent's final reply.
    #[serde(default)]
    pub agent: Option<AgentRecord>,
}

/// The agent task a history item records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentRecord {
    pub agent_id: String,
    pub agent_name: String,
    pub cwd: String,
    /// done | failed | cancelled
    pub outcome: String,
}

/// What the capsule shows of a selection being rewritten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RewriteInfo {
    /// Length of the whole selection.
    pub chars: usize,
    /// The selection, or its two ends joined by "…" when it is long.
    pub excerpt: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayState {
    Hidden,
    Listening,
    Polishing,
    Done,
    /// Recording held no speech; nothing was sent or typed.
    Silent,
    Error,
    /// A task handed to an agent: the capsule is the agent panel.
    Agent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlayPayload {
    pub state: OverlayState,
    pub level: f32,
    pub duration_ms: u64,
    pub preview: Option<String>,
    pub raw_text: Option<String>,
    pub error: Option<String>,
    #[serde(default)]
    pub live_text: Option<String>,
    #[serde(default)]
    pub live_stage: Option<String>,
    /// The capsule shows the live caption above it (recognition runs while speaking).
    #[serde(default)]
    pub caption: bool,
    #[serde(default)]
    pub gen: u64,
    #[serde(default)]
    pub style: Option<PolishStyle>,
    #[serde(default)]
    pub style_label: Option<String>,
    #[serde(default)]
    pub style_source: StyleSource,
    #[serde(default)]
    pub app_name: Option<String>,
    #[serde(default)]
    pub style_locked: bool,
    #[serde(default)]
    pub offer_rule: bool,
    /// The app's icon as a PNG data URL, when known.
    #[serde(default)]
    pub app_icon: Option<String>,
    /// Set when this dictation rewrites the text selected in the target app.
    #[serde(default)]
    pub rewrite: Option<RewriteInfo>,
    /// While listening: the agent this press will hand the task to.
    #[serde(default)]
    pub agent_target: Option<String>,
    /// Right Shift can flip this press to the agent: it is drawn in the agent window
    /// from the start, so a flip never resizes the window.
    #[serde(default)]
    pub agent_window: bool,
    /// With `agent_target`: the task continues a conversation (its session is reused).
    #[serde(default)]
    pub agent_continuing: bool,
    /// With `agent_target`: the instruction of the turn it follows, when known.
    #[serde(default)]
    pub agent_earlier: Option<String>,
    /// Counts refused right-Shift flips; the capsule shakes when it changes.
    #[serde(default)]
    pub flip_refused: u32,
    /// In the Agent state: what the panel shows.
    #[serde(default)]
    pub agent: Option<AgentView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentPhase {
    Starting,
    Thinking,
    Working,
    Waiting,
    Done,
    Failed,
    Cancelled,
}

impl AgentPhase {
    pub fn is_finished(self) -> bool {
        matches!(self, AgentPhase::Done | AgentPhase::Failed | AgentPhase::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentToolView {
    pub id: String,
    pub title: String,
    /// ACP's kind: read | edit | delete | move | search | execute | think | fetch | other
    pub kind: String,
    /// pending | in_progress | completed | failed
    pub status: String,
    /// `path` or `path:line`.
    #[serde(default)]
    pub locations: Vec<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub content: Vec<AgentToolContent>,
    #[serde(default)]
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentToolContent {
    Text { text: String },
    Diff { path: String, old_text: Option<String>, new_text: String },
}

/// One step of the panel's timeline, in the order the agent sent them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentStep {
    Text { text: String },
    Thought { text: String },
    Image { mime: String, data: String },
    Tool { tool: AgentToolView },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentOptionView {
    pub id: String,
    pub label: String,
    /// allow_once | allow_always | reject_once | reject_always
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionView {
    pub request_id: u64,
    pub title: String,
    pub options: Vec<AgentOptionView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanEntryView {
    pub content: String,
    pub status: String,
}

/// A finished turn of the same session, shown above the current one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PastTurn {
    pub instruction: String,
    pub entries: Vec<AgentStep>,
    pub phase: AgentPhase,
    pub error: Option<String>,
    pub attention_thumb: Option<String>,
}

/// The agent panel: one task, from start to finish.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentView {
    pub agent_id: String,
    pub agent_name: String,
    pub instruction: String,
    pub phase: AgentPhase,
    /// The whole reply as text (copy, history): the text entries joined.
    pub text: String,
    pub entries: Vec<AgentStep>,
    /// Oldest entries dropped to keep the panel light.
    #[serde(default)]
    pub dropped: u32,
    pub plan: Vec<PlanEntryView>,
    pub permission: Option<AgentPermissionView>,
    /// Earlier turns of this session, oldest first.
    #[serde(default)]
    pub earlier: Vec<PastTurn>,
    /// Where the pointer went while the instruction was spoken (PNG, base64).
    #[serde(default)]
    pub attention_thumb: Option<String>,
    /// Asks that came while another was showing; shown one by one, oldest first.
    #[serde(skip)]
    pub queued: Vec<AgentPermissionView>,
    pub error: Option<String>,
}

impl Default for OverlayPayload {
    fn default() -> Self {
        Self {
            state: OverlayState::Hidden,
            level: 0.0,
            duration_ms: 0,
            preview: None,
            raw_text: None,
            error: None,
            live_text: None,
            live_stage: None,
            caption: false,
            gen: 0,
            style: None,
            style_label: None,
            style_source: StyleSource::Default,
            app_name: None,
            style_locked: false,
            offer_rule: false,
            app_icon: None,
            rewrite: None,
            agent_target: None,
            agent_window: false,
            agent_continuing: false,
            agent_earlier: None,
            flip_refused: 0,
            agent: None,
        }
    }
}

/// Which OS the backend runs on; lets the UI pick platform-specific pieces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Windows,
    Macos,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapState {
    pub config: AppConfig,
    pub history: Vec<HistoryItem>,
    pub dictionary: Vec<String>,
    pub microphones: Vec<String>,
    pub active_provider_ready: bool,
    pub default_prompts: HashMap<PolishStyle, String>,
    pub daily_stats: HashMap<String, DailyStat>,
    pub platform: Platform,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupBundle {
    pub version: u32,
    pub exported_at: String,
    pub config: AppConfig,
    #[serde(default)]
    pub dictionary: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<HistoryItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_stats: Option<HashMap<String, DailyStat>>,
}

#[cfg(test)]
mod tests {
    #[test]
    fn platform_serializes_lowercase() {
        assert_eq!(serde_json::to_string(&super::Platform::Windows).unwrap(), "\"windows\"");
        assert_eq!(serde_json::to_string(&super::Platform::Macos).unwrap(), "\"macos\"");
    }

    use super::*;

    #[test]
    fn hotkey_effective_keys_supports_legacy_and_multi_chord() {
        let legacy = HotkeyBinding {
            keys: vec![],
            vk_code: 0x20,
            ctrl: false,
            alt: true,
            shift: false,
            label: "Alt + Space".to_string(),
        };
        assert_eq!(legacy.effective_keys(), vec![0x12, 0x20]);

        let chord = HotkeyBinding {
            keys: vec![0xA3, 0xA1],
            vk_code: 0,
            ctrl: false,
            alt: false,
            shift: false,
            label: "右 Ctrl + 右 Shift".to_string(),
        };
        assert_eq!(chord.effective_keys(), vec![0xA3, 0xA1]);
    }

    #[test]
    fn config_defaults_auto_update_on() {
        let mut v = toml::Value::try_from(AppConfig::default()).unwrap();
        let table = v.as_table_mut().unwrap();
        table.remove("auto_update");
        table.remove("last_seen_version");
        let cfg: AppConfig = toml::from_str(&toml::to_string(&v).unwrap()).unwrap();
        assert!(cfg.auto_update);
        assert_eq!(cfg.last_seen_version, "");
    }

    #[test]
    fn split_provider_readiness_checks_both_asr_and_llm() {
        let mut cfg = AppConfig::default();
        cfg.split_providers = true;
        cfg.asr_provider = Some(ProviderId::Siliconflow);
        cfg.llm_provider = Some(ProviderId::Deepseek);
        cfg.credentials.insert(
            ProviderId::Siliconflow,
            ProviderCredential {
                api_key: "sk-sf".to_string(),
                ..Default::default()
            },
        );
        assert!(!cfg.is_active_provider_ready());

        cfg.credentials.insert(
            ProviderId::Deepseek,
            ProviderCredential {
                api_key: "sk-ds".to_string(),
                ..Default::default()
            },
        );
        assert!(cfg.is_active_provider_ready());
    }

    #[test]
    fn app_config_round_trips_optional_typing_cpm() {
        let base_toml = toml::to_string(&AppConfig::default()).expect("serialize default");
        let parsed_default: AppConfig = toml::from_str(&base_toml).expect("deserialize default");
        assert_eq!(parsed_default.typing_cpm, None);

        let absent_json: AppConfig = serde_json::from_str("{}").expect("deserialize empty json");
        assert_eq!(absent_json.typing_cpm, None);

        let mut custom = AppConfig::default();
        custom.typing_cpm = Some(72);
        let custom_toml = toml::to_string(&custom).expect("serialize custom");
        let parsed_custom: AppConfig = toml::from_str(&custom_toml).expect("deserialize custom");
        assert_eq!(parsed_custom.typing_cpm, Some(72));
    }

    #[test]
    fn retention_days_defaults_to_30_and_backup_bundle_round_trips() {
        let empty_cfg: AppConfig = serde_json::from_str("{}").expect("empty json config");
        assert_eq!(empty_cfg.history_retention_days, 30);

        let mut forever_cfg = AppConfig::default();
        forever_cfg.history_retention_days = 0;
        let toml_str = toml::to_string(&forever_cfg).expect("serialize forever");
        let parsed: AppConfig = toml::from_str(&toml_str).expect("deserialize forever");
        assert_eq!(parsed.history_retention_days, 0);

        let bundle_no_hist = BackupBundle {
            version: 1,
            exported_at: "2026-12-07T00:00:00Z".to_string(),
            config: forever_cfg.clone(),
            dictionary: vec!["NeatSay".to_string()],
            history: None,
            daily_stats: None,
        };
        let raw_no_hist = serde_json::to_string(&bundle_no_hist).expect("serialize bundle");
        assert!(!raw_no_hist.contains("\"history\""));
        let decoded: BackupBundle = serde_json::from_str(&raw_no_hist).expect("decode bundle");
        assert_eq!(decoded.version, 1);
        assert_eq!(decoded.config.history_retention_days, 0);
        assert!(decoded.history.is_none());

        let bundle_with_hist = BackupBundle {
            history: Some(vec![HistoryItem {
                id: "1".to_string(),
                created_at: "2026-12-07T00:00:00Z".to_string(),
                duration_ms: 1000,
                provider: ProviderId::Gemini,
                style: PolishStyle::Natural,
                raw_text: "raw".to_string(),
                polished_text: "polished".to_string(),
                status: RecordStatus::Success,
                audio_file: None,
                error_message: None,
                app_exe: None,
                app_name: None,
                style_name: None,
                rewrite_source: None,
                agent: None,
            }]),
            ..bundle_no_hist
        };
        let raw_with = serde_json::to_string(&bundle_with_hist).expect("serialize with hist");
        let decoded_with: BackupBundle = serde_json::from_str(&raw_with).expect("decode with hist");
        assert_eq!(decoded_with.history.as_ref().map(|v| v.len()), Some(1));
    }
}

#[cfg(test)]
mod style_fields_tests {
    use super::*;

    #[test]
    fn old_config_without_style_fields_loads() {
        let cfg: AppConfig = serde_json::from_str("{}").expect("decode empty config");
        assert!(cfg.app_style_rules.is_empty());
        assert!(!cfg.style_hotkeys_enabled);
        assert_eq!(cfg.quick_count, crate::styles::QUICK_COUNT);
    }

    #[test]
    fn old_history_item_without_app_loads() {
        let raw = r#"{"id":"1","created_at":"2026-12-07T00:00:00Z","duration_ms":1000,
            "provider":"gemini","style":"natural","raw_text":"r","polished_text":"p"}"#;
        let item: HistoryItem = serde_json::from_str(raw).expect("decode history item");
        assert_eq!(item.app_exe, None);
        assert_eq!(item.app_name, None);
    }

    #[test]
    fn overlay_payload_default_has_no_style() {
        let p = OverlayPayload::default();
        assert_eq!(p.style, None);
        assert!(!p.style_locked);
        assert!(!p.offer_rule);
    }
}

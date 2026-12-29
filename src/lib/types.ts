export type ProviderId =
  | "gemini"
  | "openai"
  | "siliconflow"
  | "dashscope"
  | "deepseek"
  | "groq"
  | "custom"
  | "doubao"
  | "deepgram"
  | "zhipu"
  | "xfyun";

export type SpeedTier = "balanced" | "fast";
/** A style id: "light" | "natural" | "concise" for the built-ins, anything else is the user's. */
export type PolishStyle = string;

/** One entry of the style library. Built-ins: name fixed, empty prompt = default prompt. */
export interface StyleDef {
  id: PolishStyle;
  name: string;
  prompt: string;
}
/** Where the current dictation's style came from. */
export type StyleSource = "default" | "app" | "manual";

export interface AppStyleRule {
  /** Lowercase exe name, e.g. "wechat.exe". */
  exe: string;
  display_name: string;
  style: PolishStyle;
}

export interface AppIdentity {
  exe: string;
  display_name: string;
}
export type ThinkingMode = "off" | "auto" | "on";
export type RecordStatus = "success" | "failed";
export type LivePreviewMode = "asr" | "asr_and_polish" | "off";
export type TriggerMode = "auto" | "hold" | "toggle";
export type ThemeMode = "light" | "dark" | "system";

export interface DailyStat {
  count: number;
  chars: number;
  duration_ms: number;
  /** Dictations per local hour (24 slots); absent for days recorded before it existed. */
  hours?: number[];
}

export interface FlipHotkey {
  vk_code: number;
  label: string;
}

export interface HotkeyBinding {
  keys: number[];
  vk_code: number;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  label: string;
}

export interface ProviderCredential {
  api_key: string;
  custom_base_url?: string | null;
  custom_asr_model?: string | null;
  custom_llm_model?: string | null;
  /** Run an offline pass beside the stream and use it as the final text (Doubao). */
  asr_offline_final?: boolean;
  /** Advanced request parameters, JSON text (Doubao). */
  asr_extra?: string | null;
}

/** How an agent speaks ACP on stdio. */
export type AgentLaunch =
  | { kind: "command"; program: string; args: string[] }
  | { kind: "npm_adapter"; package: string; version: string; bin: string; args: string[] };

/** One agent NeatSay can hand a task to: built-in, or added by the user. */
export interface AgentEntry {
  id: string;
  name: string;
  requires?: string | null;
  launch: AgentLaunch;
  env?: Record<string, string>;
  quirks?: { supports_mcp_servers: boolean };
  experimental?: boolean;
  /** Shipped with NeatSay; set by the backend, never saved. */
  builtin?: boolean;
}

export interface AppConfig {
  active_provider: ProviderId;
  split_providers: boolean;
  asr_provider: ProviderId | null;
  llm_provider: ProviderId | null;
  speed_tier: SpeedTier;
  credentials: Partial<Record<ProviderId, ProviderCredential>>;
  skip_polish: boolean;
  hotkey: HotkeyBinding;
  flip_hotkey: FlipHotkey;
  trigger_mode: TriggerMode;
  live_preview_mode: LivePreviewMode;
  polish_style: PolishStyle;
  thinking_mode: ThinkingMode;
  custom_style_note: string;
  /** The style library in the user's order; the leading `quick_count` (up to 4) are the quick switch. */
  styles: StyleDef[];
  /** How many leading styles in `styles` appear in the quick switch (0..=4). */
  quick_count: number;
  microphone: string | null;
  theme: ThemeMode;
  sound_cue: boolean;
  autostart: boolean;
  onboarding_completed: boolean;
  typing_cpm?: number | null;
  history_retention_days: number;
  app_style_rules: AppStyleRule[];
  style_hotkeys_enabled: boolean;
  auto_update: boolean;
  last_seen_version: string;
  wheel_style_hint_count?: number;
  /** With text selected in the app in front, the hotkey rewrites it by voice. */
  rewrite_selection: boolean;
  /** Outside a text field, the hotkey hands the spoken task to `default_agent`. */
  agent_mode: boolean;
  /** Answer the agent's permission asks with "allow once" without showing them. */
  agent_auto_approve: boolean;
  default_agent: string | null;
  custom_agents: AgentEntry[];
  disabled_agents: string[];
  /** Hide the floating overlay capsule from screen recordings and screenshots. */
  hide_overlay_from_capture: boolean;
}

export interface HistoryItem {
  id: string;
  created_at: string;
  duration_ms: number;
  provider: ProviderId;
  style: PolishStyle;
  raw_text: string;
  polished_text: string;
  status: RecordStatus;
  audio_file?: string | null;
  error_message?: string | null;
  app_exe?: string | null;
  app_name?: string | null;
  /** The style's name when this was dictated. */
  style_name?: string | null;
  /** Set when this rewrote selected text: the text as it was. `raw_text` is the
   *  spoken instruction and `polished_text` the replacement. */
  rewrite_source?: string | null;
  /** Set when this was a task for an agent: `raw_text` is the spoken task and
   *  `polished_text` the agent's final reply. */
  agent?: AgentRecord | null;
}

export interface AgentRecord {
  agent_id: string;
  agent_name: string;
  cwd: string;
  outcome: "done" | "failed" | "cancelled";
}

export type OverlayState =
  | "hidden"
  | "listening"
  | "polishing"
  | "done"
  | "silent"
  | "error"
  | "agent";

export interface OverlayPayload {
  state: OverlayState;
  level: number;
  duration_ms: number;
  preview: string | null;
  raw_text: string | null;
  error: string | null;
  live_text?: string | null;
  live_stage?: string | null;
  /** The live caption shows above the capsule (recognition runs while speaking). */
  caption?: boolean;
  gen?: number;
  style?: PolishStyle | null;
  style_label?: string | null;
  style_source?: StyleSource;
  app_name?: string | null;
  style_locked?: boolean;
  offer_rule?: boolean;
  /** PNG data URL of the app's icon, when known. */
  app_icon?: string | null;
  /** Set when this dictation rewrites the text selected in the target app. */
  rewrite?: RewriteInfo | null;
  /** While listening or polishing: the agent this press hands the task to. */
  agent_target?: string | null;
  /** Drawn in the agent window: the press can flip, or the overlay was already in it. */
  agent_window?: boolean;
  /** With agent_target: the task continues a conversation. */
  agent_continuing?: boolean;
  /** With agent_target: the instruction of the turn it follows. */
  agent_earlier?: string | null;
  /** Counts refused right-Shift flips; the capsule shakes when it changes. */
  flip_refused?: number;
  /** In the agent state: what the panel shows. */
  agent?: AgentView | null;
}

/** Mirrors `commands::overlay::OverlayRegion`: a rect in CSS px of a `vw` x `vh` page. */
export interface OverlayRegion {
  x: number;
  y: number;
  w: number;
  h: number;
  vw: number;
  vh: number;
}

export type AgentPhase = "starting" | "thinking" | "working" | "waiting" | "done" | "failed" | "cancelled";

export interface AgentToolView {
  id: string;
  title: string;
  /** ACP kind: read | edit | delete | move | search | execute | think | fetch | other */
  kind: string;
  status: string;
  /** `path` or `path:line`. */
  locations: string[];
  command: string | null;
  content: AgentToolContent[];
  output: string | null;
}

export type AgentToolContent =
  | { type: "text"; text: string }
  | { type: "diff"; path: string; old_text: string | null; new_text: string };

/** One step of the agent panel's timeline, in arrival order. */
export type AgentStep =
  | { type: "text"; text: string }
  | { type: "thought"; text: string }
  | { type: "image"; mime: string; data: string }
  | { type: "tool"; tool: AgentToolView };

export interface AgentOptionView {
  id: string;
  label: string;
  kind: string;
}

export interface AgentPermissionView {
  request_id: number;
  title: string;
  options: AgentOptionView[];
}

export interface AgentView {
  agent_id: string;
  agent_name: string;
  instruction: string;
  phase: AgentPhase;
  /** The whole reply as text (copy, history). */
  text: string;
  entries: AgentStep[];
  /** Oldest entries dropped to keep the panel light. */
  dropped: number;
  plan: { content: string; status: string }[];
  permission: AgentPermissionView | null;
  error: string | null;
  /** Earlier turns of this session, oldest first. */
  earlier: PastTurn[];
  /** Where the pointer went while the instruction was spoken (PNG, base64). */
  attention_thumb: string | null;
}

/** A finished turn of the same session, shown above the current one. */
export interface PastTurn {
  instruction: string;
  entries: AgentStep[];
  phase: AgentPhase;
  error: string | null;
  attention_thumb: string | null;
}

export interface RewriteInfo {
  /** Characters selected. */
  chars: number;
  /** The start of the selected text, for showing what is being rewritten. */
  excerpt: string;
}

export type Platform = "windows" | "macos";

export type MicPermissionState = "authorized" | "not_determined" | "denied" | "restricted";

export interface PermissionsStatus {
  accessibility: boolean;
  microphone: MicPermissionState;
  screen_recording: boolean;
}

export interface BootstrapState {
  config: AppConfig;
  history: HistoryItem[];
  dictionary: string[];
  microphones: string[];
  active_provider_ready: boolean;
  default_prompts: Record<PolishStyle, string>;
  daily_stats: Record<string, DailyStat>;
  platform: Platform;
}

export interface ConnectionCheckResult {
  ok: boolean;
  message: string;
}

export interface BackupBundle {
  version: number;
  exported_at: string;
  config: AppConfig;
  dictionary: string[];
  history?: HistoryItem[] | null;
  daily_stats?: Record<string, DailyStat> | null;
}

export type UpdatePhase = "idle" | "checking" | "available" | "downloading" | "ready" | "error";

export interface UpdateStatus {
  current_version: string;
  latest_version: string | null;
  phase: UpdatePhase;
  progress: number | null;
  /** Bytes received and payload size while downloading. */
  downloaded: number | null;
  total: number | null;
  error: string | null;
  whats_new_from: string | null;
}

export interface ReleaseNotes {
  new: string[];
  improved: string[];
  fixed: string[];
}

export interface Release {
  version: string;
  date: string;
  notes: ReleaseNotes;
  payload: { url: string; size: number; sha256: string };
}

/** Whether an agent can run on this computer (see agents/detect.rs). */
export type AgentStatus =
  | { state: "missing" }
  | { state: "needs_node" }
  | { state: "adapter_missing" }
  | { state: "ready" };

/** One agent as the settings page shows it. */
export interface AgentInfo {
  entry: AgentEntry;
  status: AgentStatus;
  version: string | null;
  /** "user": the user's own adapter on PATH; "neatsay": prepared by NeatSay. */
  adapter_source: string | null;
  /** A built-in agent the user turned off. */
  disabled: boolean;
}

/** What the main window hears from a press in the onboarding playground. */
export interface RehearsalHeard {
  /** The playground beat, 1–3. */
  beat: number;
  text: string;
  /** The press went to the (scripted) agent rather than dictation. */
  agent: boolean;
  agent_name: string;
}

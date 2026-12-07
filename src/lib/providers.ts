import type { HotkeyBinding, PolishStyle, ProviderId } from "./types";

export interface ProviderPreset {
  id: ProviderId;
  name: string;
  tagline: string;
  badge?: string;
  badgeTone?: "brand" | "success" | "neutral";
  keyPlaceholder: string;
  keyUrl: string;
  summary: string;
}

export const PROVIDER_PRESETS: ProviderPreset[] = [
  {
    id: "openai",
    name: "OpenAI",
    tagline: "综合稳健 · 国际通用",
    keyPlaceholder: "sk-...",
    keyUrl: "https://platform.openai.com/api-keys",
    summary: "一个 Key 自动完成转写与润色，英语和代码词汇优秀。",
  },
  {
    id: "gemini",
    name: "Google Gemini",
    tagline: "原生音频一步成文 · 延迟低",
    badge: "全栈推荐",
    badgeTone: "brand",
    keyPlaceholder: "AIzaSy...",
    keyUrl: "https://aistudio.google.com/apikey",
    summary: "单个 Key 直接听音并润色，中英混说尤其准确。",
  },
  {
    id: "siliconflow",
    name: "硅基流动",
    tagline: "国内直连 · 门槛极低",
    badge: "国内推荐",
    badgeTone: "success",
    keyPlaceholder: "sk-...",
    keyUrl: "https://cloud.siliconflow.cn/account/ak",
    summary: "免代理直连，支持 SenseVoice / Qwen 语音与文本模型。",
  },
  {
    id: "dashscope",
    name: "阿里云百炼",
    tagline: "国内直连 · Qwen-ASR",
    keyPlaceholder: "sk-...",
    keyUrl: "https://bailian.console.aliyun.com/",
    summary: "单个 Key 协同千问语音识别与润色，中文口语稳健。",
  },
  {
    id: "groq",
    name: "Groq",
    tagline: "海外极速推理",
    keyPlaceholder: "gsk_...",
    keyUrl: "https://console.groq.com/keys",
    summary: "超低延迟 Whisper 与 Llama 协同，响应迅速。",
  },
];

export interface RoleProviderMeta {
  id: ProviderId;
  name: string;
  hint: string;
  keyPlaceholder: string;
  keyUrl: string;
  defaultModel: string;
}

export const ASR_PROVIDERS: RoleProviderMeta[] = [
  {
    id: "openai",
    name: "OpenAI",
    hint: "gpt-4o-mini-transcribe",
    keyPlaceholder: "sk-...",
    keyUrl: "https://platform.openai.com/api-keys",
    defaultModel: "gpt-4o-mini-transcribe",
  },
  {
    id: "gemini",
    name: "Google Gemini",
    hint: "gemini-3.5-transcribe",
    keyPlaceholder: "AIzaSy...",
    keyUrl: "https://aistudio.google.com/apikey",
    defaultModel: "gemini-3.5-transcribe",
  },
  {
    id: "siliconflow",
    name: "硅基流动",
    hint: "Qwen3-ASR-1.7B",
    keyPlaceholder: "sk-...",
    keyUrl: "https://cloud.siliconflow.cn/account/ak",
    defaultModel: "Qwen/Qwen3-ASR-1.7B",
  },
  {
    id: "dashscope",
    name: "阿里云百炼",
    hint: "qwen3-asr-flash",
    keyPlaceholder: "sk-...",
    keyUrl: "https://bailian.console.aliyun.com/",
    defaultModel: "qwen3-asr-flash",
  },
  {
    id: "groq",
    name: "Groq",
    hint: "whisper-large-v3-turbo",
    keyPlaceholder: "gsk_...",
    keyUrl: "https://console.groq.com/keys",
    defaultModel: "whisper-large-v3-turbo",
  },
  {
    id: "custom",
    name: "自定义接口",
    hint: "OpenAI 兼容语音接口",
    keyPlaceholder: "sk-...",
    keyUrl: "",
    defaultModel: "whisper-1",
  },
];

export const LLM_PROVIDERS: RoleProviderMeta[] = [
  {
    id: "openai",
    name: "OpenAI",
    hint: "gpt-4o-mini",
    keyPlaceholder: "sk-...",
    keyUrl: "https://platform.openai.com/api-keys",
    defaultModel: "gpt-4o-mini",
  },
  {
    id: "gemini",
    name: "Google Gemini",
    hint: "gemini-4-hydrogen",
    keyPlaceholder: "AIzaSy...",
    keyUrl: "https://aistudio.google.com/apikey",
    defaultModel: "gemini-4-hydrogen",
  },
  {
    id: "siliconflow",
    name: "硅基流动",
    hint: "Qwen2.5-7B-Instruct",
    keyPlaceholder: "sk-...",
    keyUrl: "https://cloud.siliconflow.cn/account/ak",
    defaultModel: "Qwen/Qwen2.5-7B-Instruct",
  },
  {
    id: "dashscope",
    name: "阿里云百炼",
    hint: "qwen-plus / qwen-turbo",
    keyPlaceholder: "sk-...",
    keyUrl: "https://bailian.console.aliyun.com/",
    defaultModel: "qwen-plus",
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    hint: "deepseek-flash",
    keyPlaceholder: "sk-...",
    keyUrl: "https://platform.deepseek.com/api_keys",
    defaultModel: "deepseek-flash",
  },
  {
    id: "groq",
    name: "Groq",
    hint: "llama-3.3-70b-versatile",
    keyPlaceholder: "gsk_...",
    keyUrl: "https://console.groq.com/keys",
    defaultModel: "llama-3.3-70b-versatile",
  },
  {
    id: "custom",
    name: "自定义接口",
    hint: "OpenAI 兼容对话接口",
    keyPlaceholder: "sk-...",
    keyUrl: "",
    defaultModel: "custom-model",
  },
];

export const DEFAULT_ASR_MODELS: Record<ProviderId, string> = {
  gemini: "gemini-3.5-transcribe",
  openai: "gpt-4o-mini-transcribe",
  siliconflow: "Qwen/Qwen3-ASR-1.7B",
  dashscope: "qwen3-asr-flash",
  deepseek: "",
  groq: "whisper-large-v3-turbo",
  custom: "",
};

export const DEFAULT_LLM_MODELS: Record<ProviderId, string> = {
  gemini: "gemini-4-hydrogen",
  openai: "gpt-4o-mini",
  siliconflow: "Qwen/Qwen2.5-7B-Instruct",
  dashscope: "qwen-plus",
  deepseek: "deepseek-flash",
  groq: "llama-3.3-70b-versatile",
  custom: "",
};

export const ALL_PROVIDER_LABELS: Record<ProviderId, string> = {
  gemini: "Google Gemini",
  siliconflow: "硅基流动",
  dashscope: "阿里云百炼",
  deepseek: "DeepSeek",
  openai: "OpenAI",
  groq: "Groq",
  custom: "自定义接口",
};

export interface PolishStyleOption {
  id: PolishStyle;
  title: string;
  description: string;
  exampleBefore: string;
  exampleAfter: string;
}

export const POLISH_STYLE_OPTIONS: PolishStyleOption[] = [
  {
    id: "light",
    title: "轻度清理",
    description: "保留原本口吻，仅去掉口头禅并加上自然标点。",
    exampleBefore: "那个…明天下午三点我们开个会吧，对，就是三点。",
    exampleAfter: "明天下午三点我们开个会吧，就是三点。",
  },
  {
    id: "natural",
    title: "自然书面",
    description: "自动修正改口与卡顿，整理成流畅得体的日常表达。",
    exampleBefore: "帮我问下小王，嗯不对，问下李姐这个方案周五能不能定。",
    exampleAfter: "帮我问一下李姐，这个方案周五能否确定。",
  },
  {
    id: "concise",
    title: "精炼要点",
    description: "提炼核心信息，多条并列内容自动梳理成清晰条理。",
    exampleBefore: "今天主要两件事，第一先把登录接口修好，第二记得发测试包。",
    exampleAfter: "今日重点：\n1. 修复登录接口\n2. 发送测试包",
  },
];

export const CUSTOM_STYLE_DEFAULT_NAME = "自定义";

/** Name shown for a style; the custom style shows the user's own name. */
export function styleTitle(style: PolishStyle, customStyleName: string): string {
  if (style === "custom") return customStyleName.trim() || CUSTOM_STYLE_DEFAULT_NAME;
  return POLISH_STYLE_OPTIONS.find((s) => s.id === style)?.title ?? "自然书面";
}

/** Every style in display order: the three presets, then the custom one. */
export const ALL_POLISH_STYLES: PolishStyle[] = [
  ...POLISH_STYLE_OPTIONS.map((o) => o.id),
  "custom",
];

export const PRESET_HOTKEYS: HotkeyBinding[] = [
  {
    keys: [0xa5],
    vk_code: 0xa5,
    ctrl: false,
    alt: false,
    shift: false,
    label: "右 Alt",
  },
  {
    keys: [0xa3, 0xa1],
    vk_code: 0,
    ctrl: false,
    alt: false,
    shift: false,
    label: "右 Ctrl + 右 Shift",
  },
  {
    keys: [0xa3],
    vk_code: 0xa3,
    ctrl: false,
    alt: false,
    shift: false,
    label: "右 Ctrl",
  },
  {
    keys: [0x71],
    vk_code: 0x71,
    ctrl: false,
    alt: false,
    shift: false,
    label: "F2",
  },
  {
    keys: [0x12, 0x20],
    vk_code: 0x20,
    ctrl: false,
    alt: true,
    shift: false,
    label: "Alt + Space",
  },
];

export interface KeyEntry {
  vk: number;
  label: string;
  order: number;
}

const CODE_MAP: Record<string, { vk: number; label: string; order: number }> = {
  ControlLeft: { vk: 0xa2, label: "左 Ctrl", order: 1 },
  ControlRight: { vk: 0xa3, label: "右 Ctrl", order: 1 },
  AltLeft: { vk: 0xa4, label: "左 Alt", order: 2 },
  AltRight: { vk: 0xa5, label: "右 Alt", order: 2 },
  ShiftLeft: { vk: 0xa0, label: "左 Shift", order: 3 },
  ShiftRight: { vk: 0xa1, label: "右 Shift", order: 3 },
  Space: { vk: 0x20, label: "Space", order: 10 },
  CapsLock: { vk: 0x14, label: "CapsLock", order: 10 },
  Backquote: { vk: 0xc0, label: "`", order: 10 },
  Insert: { vk: 0x2d, label: "Insert", order: 10 },
  Pause: { vk: 0x13, label: "Pause", order: 10 },
  Tab: { vk: 0x09, label: "Tab", order: 10 },
};

export function codeToVkAndLabel(
  code: string,
  key: string,
  keyCode?: number,
  location?: number
): KeyEntry | null {
  if (key === "Escape" || code === "Escape") return null;
  if (CODE_MAP[code]) return CODE_MAP[code];

  const isRight = location === 2;
  if (key === "Control") {
    return isRight
      ? { vk: 0xa3, label: "右 Ctrl", order: 1 }
      : { vk: 0xa2, label: "左 Ctrl", order: 1 };
  }
  if (key === "Alt") {
    return isRight
      ? { vk: 0xa5, label: "右 Alt", order: 2 }
      : { vk: 0xa4, label: "左 Alt", order: 2 };
  }
  if (key === "Shift") {
    return isRight
      ? { vk: 0xa1, label: "右 Shift", order: 3 }
      : { vk: 0xa0, label: "左 Shift", order: 3 };
  }

  if (code.startsWith("Key") && code.length === 4) {
    const ch = code.slice(3);
    return { vk: code.charCodeAt(3), label: ch, order: 10 };
  }
  if (code.startsWith("Digit") && code.length === 6) {
    const d = code.slice(5);
    return { vk: code.charCodeAt(5), label: d, order: 10 };
  }
  if (/^F([1-9]|1[0-2])$/.test(code)) {
    const num = Number(code.slice(1));
    return { vk: 0x70 + (num - 1), label: code, order: 10 };
  }
  if (keyCode && keyCode >= 8 && keyCode <= 222) {
    return { vk: keyCode, label: key.toUpperCase(), order: 10 };
  }
  return null;
}

export function buildChordBinding(entries: KeyEntry[]): HotkeyBinding | null {
  if (entries.length === 0) return null;
  const deduped: KeyEntry[] = [];
  for (const item of entries) {
    if (!deduped.some((x) => x.vk === item.vk)) {
      deduped.push(item);
    }
  }
  const sorted = [...deduped].sort((a, b) => a.order - b.order || a.vk - b.vk);
  const keys = sorted.map((s) => s.vk);
  return {
    keys,
    vk_code: keys[keys.length - 1] ?? 0,
    ctrl: false,
    alt: false,
    shift: false,
    label: sorted.map((s) => s.label).join(" + "),
  };
}

export function getBindingKeys(binding: HotkeyBinding): number[] {
  if (binding.keys && binding.keys.length > 0) return binding.keys;
  const out: number[] = [];
  if (binding.ctrl) out.push(0x11);
  if (binding.alt) out.push(0x12);
  if (binding.shift) out.push(0x10);
  if (binding.vk_code && !out.includes(binding.vk_code)) out.push(binding.vk_code);
  return out;
}

function isVkSatisfied(target: number, held: ReadonlySet<number>): boolean {
  switch (target) {
    case 0x11:
      return held.has(0x11) || held.has(0xa2) || held.has(0xa3);
    case 0x10:
      return held.has(0x10) || held.has(0xa0) || held.has(0xa1);
    case 0x12:
      return held.has(0x12) || held.has(0xa4) || held.has(0xa5);
    default:
      return held.has(target);
  }
}

export function keyBelongsToHotkey(keys: number[], vk: number): boolean {
  return keys.some((target) => {
    if (target === 0x11) return vk === 0x11 || vk === 0xa2 || vk === 0xa3;
    if (target === 0x10) return vk === 0x10 || vk === 0xa0 || vk === 0xa1;
    if (target === 0x12) return vk === 0x12 || vk === 0xa4 || vk === 0xa5;
    return vk === target;
  });
}

export function isHotkeyChordSatisfied(keys: number[], held: ReadonlySet<number>): boolean {
  return keys.length > 0 && keys.every((target) => isVkSatisfied(target, held));
}

export function sameHotkeyBinding(
  a: HotkeyBinding,
  b: HotkeyBinding
): boolean {
  const ka = [...getBindingKeys(a)].sort((x, y) => x - y);
  const kb = [...getBindingKeys(b)].sort((x, y) => x - y);
  if (ka.length !== kb.length) return false;
  return ka.every((v, idx) => v === kb[idx]);
}

import type { PolishStyle, ProviderId } from "./types";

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
    hint: "qwen3-asr-flash-realtime",
    keyPlaceholder: "sk-...",
    keyUrl: "https://bailian.console.aliyun.com/",
    defaultModel: "qwen3-asr-flash-realtime",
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
    id: "doubao",
    name: "豆包",
    hint: "Seed-ASR 2.0",
    keyPlaceholder: "xxxxxxxx-xxxx-…",
    keyUrl: "https://console.volcengine.com/speech/new/setting/apikeys",
    defaultModel: "volc.seedasr.sauc.duration",
  },
  {
    id: "deepgram",
    name: "Deepgram",
    hint: "nova-3 · 实时流式",
    keyPlaceholder: "Token ...",
    keyUrl: "https://console.deepgram.com/",
    defaultModel: "nova-3",
  },
  {
    id: "zhipu",
    name: "智谱 AI",
    hint: "glm-asr-2512",
    keyPlaceholder: "id.secret",
    keyUrl: "https://open.bigmodel.cn/usercenter/apikeys",
    defaultModel: "glm-asr-2512",
  },
  {
    id: "xfyun",
    name: "科大讯飞",
    hint: "RTASR 实时转写",
    keyPlaceholder: "APPID:APIKey",
    keyUrl: "https://console.xfyun.cn/services/rta",
    defaultModel: "rtasr",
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
    id: "zhipu",
    name: "智谱 AI",
    hint: "glm-4-plus / glm-4-flash",
    keyPlaceholder: "id.secret",
    keyUrl: "https://open.bigmodel.cn/usercenter/apikeys",
    defaultModel: "glm-4-plus",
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
  dashscope: "qwen3-asr-flash-realtime",
  deepseek: "",
  groq: "whisper-large-v3-turbo",
  custom: "",
  doubao: "volc.seedasr.sauc.duration",
  deepgram: "nova-3",
  zhipu: "glm-asr-2512",
  xfyun: "rtasr",
};

export const DEFAULT_LLM_MODELS: Record<ProviderId, string> = {
  gemini: "gemini-4-hydrogen",
  openai: "gpt-4o-mini",
  siliconflow: "Qwen/Qwen2.5-7B-Instruct",
  dashscope: "qwen-plus",
  deepseek: "deepseek-flash",
  groq: "llama-3.3-70b-versatile",
  custom: "",
  doubao: "",
  deepgram: "",
  zhipu: "glm-4-plus",
  xfyun: "",
};

export const ALL_PROVIDER_LABELS: Record<ProviderId, string> = {
  gemini: "Google Gemini",
  siliconflow: "硅基流动",
  dashscope: "阿里云百炼",
  deepseek: "DeepSeek",
  openai: "OpenAI",
  groq: "Groq",
  custom: "自定义接口",
  doubao: "豆包",
  deepgram: "Deepgram",
  zhipu: "智谱 AI",
  xfyun: "科大讯飞",
};

/** Card copy for the built-in styles. */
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

import * as React from "react";
import {
  CheckCircle,
  CircleNotch,
  Database,
  Eye,
  EyeSlash,
  Keyboard,
  Microphone,
  SlidersHorizontal,
  Sparkle,
} from "@phosphor-icons/react";
import { toast } from "sonner";
import { ModelPicker } from "@/components/ModelPicker";
import { ExternalLink } from "@/components/ExternalLink";
import { HotkeyPicker } from "@/components/HotkeyPicker";
import { ProviderIcon } from "@/components/ProviderIcon";
import { TriggerModeSwitch } from "@/components/TriggerModeSwitch";
import { AppStyleRules } from "@/components/AppStyleRules";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { CollapsibleSection } from "@/components/ui/collapsible";
import { Input } from "@/components/ui/input";
import { Select } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { SimpleTooltip } from "@/components/ui/tooltip";
import {
  ASR_PROVIDERS,
  DEFAULT_ASR_MODELS,
  DEFAULT_LLM_MODELS,
  LLM_PROVIDERS,
  CUSTOM_STYLE_DEFAULT_NAME,
  POLISH_STYLE_OPTIONS,
  styleTitle,
} from "@/lib/providers";
import {
  exportBackup,
  fetchProviderModels,
  listMicrophones,
  testProviderConnection,
} from "@/lib/tauri";
import type {
  AppConfig,
  BackupBundle,
  PolishStyle,
  ProviderCredential,
  ProviderId,
  ThemeMode,
  ThinkingMode,
} from "@/lib/types";
import { cn } from "@/lib/utils";

interface SettingsViewProps {
  config: AppConfig;
  isReady: boolean;
  microphones: string[];
  defaultPrompts: Record<PolishStyle, string>;
  historyCount: number;
  onSaveConfig: (next: AppConfig) => Promise<void>;
  onClearHistory: () => Promise<void>;
  onImportBackup: (json: string, includeHistory: boolean) => Promise<void>;
}

const RETENTION_OPTIONS: { days: number; label: string }[] = [
  { days: 7, label: "7天" },
  { days: 30, label: "30天" },
  { days: 90, label: "90天" },
  { days: 365, label: "1年" },
  { days: 0, label: "永久" },
];

async function saveJsonFile(filename: string, content: string): Promise<boolean> {
  const picker = (
    window as Window & {
      showSaveFilePicker?: (opts?: {
        suggestedName?: string;
        types?: { description?: string; accept: Record<string, string[]> }[];
      }) => Promise<{
        createWritable: () => Promise<{
          write: (data: string) => Promise<void>;
          close: () => Promise<void>;
        }>;
      }>;
    }
  ).showSaveFilePicker;

  if (typeof picker === "function") {
    try {
      const handle = await picker({
        suggestedName: filename,
        types: [{ description: "JSON", accept: { "application/json": [".json"] } }],
      });
      const writable = await handle.createWritable();
      await writable.write(content);
      await writable.close();
      return true;
    } catch (err) {
      if (err instanceof DOMException && err.name === "AbortError") {
        return false;
      }
    }
  }

  const blob = new Blob([content], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
  return true;
}

function ThinkingModeRow({
  value,
  onChange,
}: {
  value: ThinkingMode;
  onChange: (next: ThinkingMode) => void;
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
      <div>
        <div className="text-xs font-medium text-foreground">
          深度思考（推理）
        </div>
      </div>
      <div className="inline-flex gap-0.5 rounded-md bg-mod-2 p-0.5">
        {(
          [
            { id: "off", label: "关闭 · 更快" },
            { id: "auto", label: "跟随默认" },
            { id: "on", label: "开启" },
          ] as { id: ThinkingMode; label: string }[]
        ).map((item) => (
          <button
            key={item.id}
            type="button"
            onClick={() => onChange(item.id)}
            className={cn(
              "cursor-default rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
              value === item.id
                ? "bg-mod text-ink shadow-[inset_0_0_0_1px_var(--line-2)]"
                : "text-muted-foreground hover:text-foreground"
            )}
          >
            {item.label}
          </button>
        ))}
      </div>
    </div>
  );
}

interface ProviderSlotProps {
  role: "asr" | "llm";
  title: string;
  providers: typeof ASR_PROVIDERS;
  selectedProvider: ProviderId;
  config: AppConfig;
  cachedModels: string[];
  onSelectProvider: (id: ProviderId) => void;
  onSaveCredential: (provider: ProviderId, patch: Partial<ProviderCredential>) => Promise<void>;
  onModelsFetched: (provider: ProviderId, role: "asr" | "llm", list: string[]) => void;
  onChangeThinking?: (mode: ThinkingMode) => void;
  titleExtra?: React.ReactNode;
}

function ProviderSlotPanel({
  role,
  title,
  providers,
  selectedProvider,
  config,
  cachedModels,
  onSelectProvider,
  onSaveCredential,
  onModelsFetched,
  onChangeThinking,
  titleExtra,
}: ProviderSlotProps) {
  const cred = config.credentials[selectedProvider] ?? { api_key: "" };
  const [keyDraft, setKeyDraft] = React.useState(cred.api_key ?? "");
  const [urlDraft, setUrlDraft] = React.useState(cred.custom_base_url ?? "");
  const [showKey, setShowKey] = React.useState(false);
  const [testing, setTesting] = React.useState(false);

  React.useEffect(() => {
    const next = config.credentials[selectedProvider] ?? { api_key: "" };
    setKeyDraft(next.api_key ?? "");
    setUrlDraft(next.custom_base_url ?? "");
  }, [selectedProvider, config.credentials]);

  const meta = providers.find((p) => p.id === selectedProvider) ?? providers[0];
  const modelValue = role === "asr" ? cred.custom_asr_model : cred.custom_llm_model;
  const defaultModel =
    role === "asr"
      ? DEFAULT_ASR_MODELS[selectedProvider]
      : DEFAULT_LLM_MODELS[selectedProvider];

  const handleTestAndFetch = async () => {
    const trimmedKey = keyDraft.trim();
    const nextCred: ProviderCredential = {
      ...cred,
      api_key: trimmedKey,
      custom_base_url: urlDraft.trim() || null,
    };
    const nextConfig: AppConfig = {
      ...config,
      credentials: {
        ...config.credentials,
        [selectedProvider]: nextCred,
      },
    };
    setTesting(true);
    try {
      await onSaveCredential(selectedProvider, {
        api_key: trimmedKey,
        custom_base_url: urlDraft.trim() || null,
      });
      const res = await testProviderConnection(nextConfig, selectedProvider);
      if (res.ok) {
        toast.success(res.message);
        fetchProviderModels(nextConfig, selectedProvider, role)
          .then((list) => onModelsFetched(selectedProvider, role, list))
          .catch(() => {});
      } else {
        toast.error(res.message);
      }
    } finally {
      setTesting(false);
    }
  };

  return (
    <div className="space-y-3 [&:not(:first-child)]:border-t [&:not(:first-child)]:border-line [&:not(:first-child)]:pt-4">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2.5">
          <div className="text-xs font-semibold text-foreground">{title}</div>
          {titleExtra}
        </div>
        {meta.keyUrl ? (
          <ExternalLink
            href={meta.keyUrl}
          >
            获取 {meta.name} Key ↗
          </ExternalLink>
        ) : null}
      </div>

      <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
        {providers.map((p) => {
          const active = selectedProvider === p.id;
          const hasKey = Boolean(config.credentials[p.id]?.api_key?.trim());
          return (
            <button
              key={p.id}
              type="button"
              onClick={() => onSelectProvider(p.id)}
              className={cn(
                "flex cursor-default items-center gap-2 rounded-lg border p-2.5 text-left transition-all",
                active
                  ? "border-acc bg-mod-2 shadow-[inset_0_0_0_1px_var(--acc)]"
                  : "border-border bg-card/75 hover:bg-accent/45"
              )}
            >
              <ProviderIcon provider={p.id} size={13} />
              <div className="min-w-0 flex-1">
                <div className="flex items-center justify-between gap-1">
                  <span className="truncate text-xs font-medium text-foreground">
                    {p.name}
                  </span>
                  {hasKey ? (
                    <SimpleTooltip content="已填写 Key">
                      <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-ink-2" />
                    </SimpleTooltip>
                  ) : null}
                </div>
                <div className="truncate text-[10px] text-muted-foreground">
                  {p.hint}
                </div>
              </div>
            </button>
          );
        })}
      </div>

      <div className="flex items-center gap-2">
        <div className="relative flex-1">
          <Input
            type={showKey ? "text" : "password"}
            value={keyDraft}
            onChange={(e) => setKeyDraft(e.target.value)}
            onBlur={() => {
              if (keyDraft.trim() !== (cred.api_key ?? "")) {
                onSaveCredential(selectedProvider, { api_key: keyDraft.trim() });
              }
            }}
            placeholder={`填写 ${meta.name} API Key（${meta.keyPlaceholder}）`}
            className="pr-9 font-mono text-xs"
          />
          <button
            type="button"
            onClick={() => setShowKey((v) => !v)}
            aria-label={showKey ? "隐藏 Key" : "显示 Key"}
            className="absolute right-2.5 top-1/2 -translate-y-1/2 cursor-default text-muted-foreground hover:text-foreground"
          >
            {showKey ? <EyeSlash size={15} /> : <Eye size={15} />}
          </button>
        </div>
        <Button
          variant="outline"
          size="default"
          onClick={handleTestAndFetch}
          disabled={testing}
          className="shrink-0"
        >
          {testing ? (
            <>
              <CircleNotch size={14} className="animate-spin" />
              测试中
            </>
          ) : (
            "保存并测试"
          )}
        </Button>
      </div>

      {selectedProvider === "custom" ? (
        <div>
          <label className="mb-1 block text-[11px] font-medium text-muted-foreground">
            接口 Base URL
          </label>
          <Input
            value={urlDraft}
            onChange={(e) => setUrlDraft(e.target.value)}
            onBlur={() =>
              onSaveCredential("custom", {
                custom_base_url: urlDraft.trim() || null,
              })
            }
            placeholder="https://api.example.com/v1"
            className="font-mono text-xs"
          />
        </div>
      ) : null}

      <ModelPicker
        label={role === "asr" ? "语音识别模型（ASR）" : "文本润色模型（LLM）"}
        config={config}
        provider={selectedProvider}
        role={role}
        value={modelValue}
        defaultModel={defaultModel}
        models={cachedModels}
        onModelsFetched={(list) => onModelsFetched(selectedProvider, role, list)}
        onChange={(nextModel) =>
          onSaveCredential(
            selectedProvider,
            role === "asr"
              ? { custom_asr_model: nextModel }
              : { custom_llm_model: nextModel }
          )
        }
      />

      {role === "llm" && onChangeThinking ? (
        <ThinkingModeRow
          value={config.thinking_mode}
          onChange={onChangeThinking}
        />
      ) : null}
    </div>
  );
}

export function SettingsView({
  config,
  isReady,
  microphones: initialMics,
  defaultPrompts,
  historyCount,
  onSaveConfig,
  onClearHistory,
  onImportBackup,
}: SettingsViewProps) {
  const fileInputRef = React.useRef<HTMLInputElement>(null);
  const [microphones, setMicrophones] = React.useState<string[]>(initialMics);
  const [modelCache, setModelCache] = React.useState<Record<string, string[]>>({});
  const [exporting, setExporting] = React.useState(false);
  const [importing, setImporting] = React.useState(false);
  const [pendingImport, setPendingImport] = React.useState<{
    raw: string;
    historyCount: number;
  } | null>(null);
  const [confirmClearHistory, setConfirmClearHistory] = React.useState(false);

  const [styleNoteDraft, setStyleNoteDraft] = React.useState(
    config.custom_style_note
  );
  const customPromptForStyle =
    config.custom_style_prompts[config.polish_style] ?? "";
  const isPromptCustomized = customPromptForStyle.trim().length > 0;
  const activeDefaultPrompt = defaultPrompts[config.polish_style] ?? "";
  const [promptDraft, setPromptDraft] = React.useState(
    isPromptCustomized ? customPromptForStyle : activeDefaultPrompt
  );
  const isCustomStyle = config.polish_style === "custom";
  // Shown as soon as the draft differs, not only after it is saved on blur.
  const canResetPrompt =
    !isCustomStyle &&
    (isPromptCustomized || promptDraft.trim() !== activeDefaultPrompt.trim());
  const [customNameDraft, setCustomNameDraft] = React.useState(
    config.custom_style_name
  );

  React.useEffect(() => {
    setStyleNoteDraft(config.custom_style_note);
  }, [config.custom_style_note]);

  React.useEffect(() => {
    setCustomNameDraft(config.custom_style_name);
  }, [config.custom_style_name]);

  React.useEffect(() => {
    const override = config.custom_style_prompts[config.polish_style] ?? "";
    const def = defaultPrompts[config.polish_style] ?? "";
    setPromptDraft(override.trim().length > 0 ? override : def);
  }, [config.polish_style, config.custom_style_prompts, defaultPrompts]);

  React.useEffect(() => {
    listMicrophones()
      .then((list) => {
        if (list.length > 0) setMicrophones(list);
      })
      .catch(() => {});
  }, []);

  const cacheKey = (provider: ProviderId, role: "asr" | "llm") =>
    `${provider}:${role}`;

  const handleModelsFetched = (
    provider: ProviderId,
    role: "asr" | "llm",
    list: string[]
  ) => {
    setModelCache((prev) => ({ ...prev, [cacheKey(provider, role)]: list }));
  };

  const saveProviderCredential = async (
    provider: ProviderId,
    patch: Partial<ProviderCredential>
  ) => {
    const prevCred = config.credentials[provider] ?? { api_key: "" };
    await onSaveConfig({
      ...config,
      credentials: {
        ...config.credentials,
        [provider]: {
          ...prevCred,
          ...patch,
        },
      },
    });
  };

  // Every setup is "听写 + 润色"; picking the same provider for both is the old one-stop.
  const currentAsr: ProviderId = config.split_providers
    ? config.asr_provider ?? config.active_provider
    : config.active_provider;
  const asrProvider: ProviderId = currentAsr === "deepseek" ? "openai" : currentAsr;
  const llmProvider: ProviderId = config.split_providers
    ? config.llm_provider ?? config.active_provider
    : config.active_provider;
  const polishSwitch = (
    <Switch
      checked={!config.skip_polish}
      onCheckedChange={(checked) => onSaveConfig({ ...config, skip_polish: !checked })}
      aria-label="开启 AI 润色"
    />
  );
  const saveProviders = (asr: ProviderId, llm: ProviderId) =>
    onSaveConfig({
      ...config,
      split_providers: true,
      active_provider: asr,
      asr_provider: asr,
      llm_provider: llm,
    });

  const micOptions = [
    { value: "__default__", label: "系统默认麦克风" },
    ...microphones.map((name) => ({ value: name, label: name })),
  ];

  const handleExport = async (includeHistory: boolean) => {
    setExporting(true);
    try {
      const json = await exportBackup(includeHistory);
      const dateStr = new Date().toISOString().slice(0, 10);
      const filename = includeHistory
        ? `neatsay-backup-full-${dateStr}.json`
        : `neatsay-config-${dateStr}.json`;
      const saved = await saveJsonFile(filename, json);
      if (saved) {
        toast.success(includeHistory ? "已导出配置与历史记录" : "已导出配置");
      }
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setExporting(false);
    }
  };

  const handleFilePicked = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    try {
      const raw = await file.text();
      const parsed = JSON.parse(raw) as Partial<BackupBundle>;
      if (
        !parsed ||
        typeof parsed !== "object" ||
        (parsed.version ?? 0) < 1 ||
        !parsed.config
      ) {
        toast.error("备份文件格式无效");
        return;
      }
      if (Array.isArray(parsed.history) && parsed.history.length > 0) {
        setPendingImport({ raw, historyCount: parsed.history.length });
        return;
      }
      setImporting(true);
      await onImportBackup(raw, false);
      toast.success("已导入配置");
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "读取备份失败");
    } finally {
      setImporting(false);
    }
  };

  const applyPendingImport = async (includeHistory: boolean) => {
    if (!pendingImport) return;
    setImporting(true);
    try {
      await onImportBackup(pendingImport.raw, includeHistory);
      setPendingImport(null);
      toast.success(includeHistory ? "已导入配置与历史记录" : "已导入配置");
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setImporting(false);
    }
  };

  return (
    <div className="mx-auto flex w-full max-w-2xl flex-col gap-5 pb-12">
      <div className="flex h-8 items-center">
        <h1 className="text-xl font-semibold tracking-[-0.01em]">设置</h1>
      </div>

      {/* 1. AI 服务 */}
      <section className="space-y-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Sparkle size={16} className="text-ink-3" />
            <h2 className="text-sm font-semibold">AI 语音与润色服务</h2>
          </div>
          {isReady ? (
            <Badge variant="success">
              <CheckCircle size={12} />
              当前已就绪
            </Badge>
          ) : (
            <Badge variant="warning">待配置 Key</Badge>
          )}
        </div>

        <Card className="p-4 space-y-4">
          <ProviderSlotPanel
            role="asr"
            title="听写"
            providers={ASR_PROVIDERS}
            selectedProvider={asrProvider}
            config={config}
            cachedModels={modelCache[cacheKey(asrProvider, "asr")] ?? []}
            onSelectProvider={(id) => saveProviders(id, llmProvider)}
            onSaveCredential={saveProviderCredential}
            onModelsFetched={handleModelsFetched}
          />

          {config.skip_polish ? (
            <div className="flex items-center gap-2.5 [&:not(:first-child)]:border-t [&:not(:first-child)]:border-line [&:not(:first-child)]:pt-4">
              <span className="text-xs font-semibold text-muted-foreground">润色</span>
              {polishSwitch}
            </div>
          ) : (
            <ProviderSlotPanel
              role="llm"
              title="润色"
              providers={LLM_PROVIDERS}
              selectedProvider={llmProvider}
              config={config}
              cachedModels={modelCache[cacheKey(llmProvider, "llm")] ?? []}
              onSelectProvider={(id) => saveProviders(asrProvider, id)}
              onSaveCredential={saveProviderCredential}
              onModelsFetched={handleModelsFetched}
              onChangeThinking={(next) => onSaveConfig({ ...config, thinking_mode: next })}
              titleExtra={polishSwitch}
            />
          )}
        </Card>
      </section>

      {/* 2. 触发方式 */}
      <section className="space-y-3">
        <div className="flex items-center gap-2">
          <Keyboard size={16} className="text-ink-3" />
          <h2 className="text-sm font-semibold">触发方式</h2>
        </div>

        <Card className="p-4 space-y-4">
          <div className="flex items-center justify-between gap-4">
            <div>
              <div className="text-xs font-medium text-foreground">
                说话模式
              </div>
            </div>
            <TriggerModeSwitch
              value={config.trigger_mode}
              onChange={(mode) =>
                onSaveConfig({ ...config, trigger_mode: mode })
              }
            />
          </div>

          {config.skip_polish ? null : (
            <div className="flex items-center justify-between gap-4">
              <div>
                <div className="text-xs font-medium text-foreground">
                  聆听时按 1–4 切换润色风格
                </div>
                <div className="mt-0.5 text-[11px] text-muted-foreground">
                  1 轻度清理 · 2 自然书面 · 3 精炼要点 · 4 {styleTitle("custom", config.custom_style_name)}；按键不会输入到其他应用
                </div>
              </div>
              <Switch
                checked={config.style_hotkeys_enabled}
                onCheckedChange={(checked) =>
                  onSaveConfig({ ...config, style_hotkeys_enabled: checked })
                }
                aria-label="聆听时按 1–4 切换润色风格"
              />
            </div>
          )}

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-xs font-medium text-foreground">
                热键
              </span>
              <span className="text-[11px] text-muted-foreground">
                当前：
                <kbd className="ml-1 rounded border border-border bg-background px-1.5 py-0.5 font-mono text-[11px] text-foreground">
                  {config.hotkey.label}
                </kbd>
              </span>
            </div>

            <HotkeyPicker
              value={config.hotkey}
              onChange={async (binding) => {
                await onSaveConfig({ ...config, hotkey: binding });
                toast.success(`快捷键已设为「${binding.label}」`);
              }}
            />
          </div>

        </Card>
      </section>

      {/* 3. 润色风格 */}
      <section className="space-y-3">
        <div className="flex items-center gap-2">
          <SlidersHorizontal size={16} className="text-ink-3" />
          <h2 className="text-sm font-semibold">润色风格</h2>
        </div>

        <Card className="p-4 space-y-3.5">
          <div className="grid gap-2.5 sm:grid-cols-4">
            {POLISH_STYLE_OPTIONS.map((opt) => {
              const selected = config.polish_style === opt.id;
              const modified = Boolean(config.custom_style_prompts[opt.id]?.trim());
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() =>
                    onSaveConfig({ ...config, polish_style: opt.id })
                  }
                  className={cn(
                    "flex cursor-default flex-col items-start rounded-lg border p-3 text-left transition-all",
                    selected
                      ? "border-acc bg-mod-2 shadow-[inset_0_0_0_1px_var(--acc)]"
                      : "border-border bg-background/50 hover:bg-accent/45"
                  )}
                >
                  <span className="flex w-full items-baseline justify-between gap-1.5">
                    <span className="text-xs font-semibold text-foreground">
                      {opt.title}
                    </span>
                    {modified ? (
                      <span className="shrink-0 text-[10px] text-muted-foreground">
                        已修改
                      </span>
                    ) : null}
                  </span>
                  <div className="mt-2.5 w-full rounded-lg border border-border/60 bg-card/85 p-2 text-[10.5px] leading-relaxed text-foreground/85">
                    <div className="line-clamp-1 text-muted-foreground line-through decoration-muted-foreground/40">
                      {opt.exampleBefore}
                    </div>
                    <div className="mt-1 whitespace-pre-line font-medium text-foreground">
                      {opt.exampleAfter}
                    </div>
                  </div>
                </button>
              );
            })}
            <CustomStyleCard
              name={styleTitle("custom", config.custom_style_name)}
              prompt={config.custom_style_prompts.custom ?? ""}
              selected={isCustomStyle}
              onSelect={() => onSaveConfig({ ...config, polish_style: "custom" })}
            />
          </div>

          {isCustomStyle ? (
            <div className="space-y-2.5">
              <Input
                value={customNameDraft}
                maxLength={12}
                onChange={(e) => setCustomNameDraft(e.target.value)}
                onBlur={() => {
                  const name = customNameDraft.trim();
                  if (name !== config.custom_style_name) {
                    onSaveConfig({ ...config, custom_style_name: name });
                  }
                }}
                placeholder={CUSTOM_STYLE_DEFAULT_NAME}
                aria-label="自定义风格名称"
                className="h-9 text-xs"
              />
              <Textarea
                value={promptDraft}
                onChange={(e) => setPromptDraft(e.target.value)}
                onBlur={() => {
                  const nextMap = { ...config.custom_style_prompts };
                  if (promptDraft.trim()) {
                    nextMap.custom = promptDraft;
                  } else {
                    delete nextMap.custom;
                  }
                  if ((config.custom_style_prompts.custom ?? "") !== (nextMap.custom ?? "")) {
                    onSaveConfig({ ...config, custom_style_prompts: nextMap });
                  }
                }}
                placeholder="描述你想要的整理方式，比如：整理成礼貌的邮件，称呼用“您”"
                aria-label="自定义风格提示词"
                className="min-h-[120px] text-xs leading-relaxed"
              />
            </div>
          ) : (
          <CollapsibleSection
            title={`查看 / 编辑「${styleTitle(config.polish_style, config.custom_style_name)}」提示词${isPromptCustomized ? "（已修改）" : ""}`}
          >
            <div className="space-y-2.5">
              <Textarea
                value={promptDraft}
                onChange={(e) => setPromptDraft(e.target.value)}
                onBlur={() => {
                  const trimmed = promptDraft.trim();
                  const nextMap = { ...config.custom_style_prompts };
                  if (!trimmed || trimmed === activeDefaultPrompt.trim()) {
                    delete nextMap[config.polish_style];
                  } else {
                    nextMap[config.polish_style] = promptDraft;
                  }
                  onSaveConfig({
                    ...config,
                    custom_style_prompts: nextMap,
                  });
                }}
                className="min-h-[168px] font-mono text-[11.5px] leading-relaxed"
              />
              {canResetPrompt ? (
                <div className="flex justify-end">
                  <Button
                    variant="outline"
                    size="sm"
                    // Fire before the textarea's blur-save so the reset wins.
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => {
                      const nextMap = { ...config.custom_style_prompts };
                      delete nextMap[config.polish_style];
                      setPromptDraft(activeDefaultPrompt);
                      onSaveConfig({
                        ...config,
                        custom_style_prompts: nextMap,
                      });
                      toast.success("已恢复该风格默认提示词");
                    }}
                  >
                    恢复默认
                  </Button>
                </div>
              ) : null}
            </div>
          </CollapsibleSection>
          )}

          <CollapsibleSection
            title="补充偏好说明（可选）"
          >
            <Textarea
              value={styleNoteDraft}
              onChange={(e) => setStyleNoteDraft(e.target.value)}
              onBlur={() => {
                if (styleNoteDraft !== config.custom_style_note) {
                  onSaveConfig({
                    ...config,
                    custom_style_note: styleNoteDraft,
                  });
                }
              }}
              placeholder="如：中英文之间加空格"
              className="min-h-[70px] text-xs"
            />
          </CollapsibleSection>

          {config.skip_polish ? null : (
            <div className="border-t border-border/60 pt-3.5">
              <AppStyleRules config={config} onSaveConfig={onSaveConfig} />
            </div>
          )}
        </Card>
      </section>

      {/* 4. 常规 */}
      <section className="space-y-3">
        <div className="flex items-center gap-2">
          <Microphone size={16} className="text-ink-3" />
          <h2 className="text-sm font-semibold">设备与外观</h2>
        </div>

        <Card className="divide-y divide-border/70 px-4">
          <div className="flex items-center justify-between gap-4 py-3.5">
            <div>
              <div className="text-xs font-medium text-foreground">
                录音麦克风
              </div>
            </div>
            <div className="w-56">
              <Select
                value={config.microphone ?? "__default__"}
                onValueChange={(val) =>
                  onSaveConfig({
                    ...config,
                    microphone: val === "__default__" ? null : val,
                  })
                }
                options={micOptions}
              />
            </div>
          </div>

          <div className="flex items-center justify-between gap-4 py-3.5">
            <div>
              <div className="text-xs font-medium text-foreground">
                界面主题
              </div>
            </div>
            <div className="inline-flex gap-0.5 rounded-md bg-mod-2 p-0.5">
              {(
                [
                  { id: "light", label: "浅色" },
                  { id: "dark", label: "深色" },
                  { id: "system", label: "跟随系统" },
                ] as { id: ThemeMode; label: string }[]
              ).map((t) => (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => onSaveConfig({ ...config, theme: t.id })}
                  className={cn(
                    "cursor-default rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                    config.theme === t.id
                      ? "bg-mod text-ink shadow-[inset_0_0_0_1px_var(--line-2)]"
                      : "text-muted-foreground hover:text-foreground"
                  )}
                >
                  {t.label}
                </button>
              ))}
            </div>
          </div>

          <div className="flex items-center justify-between gap-4 py-3.5">
            <div>
              <div className="text-xs font-medium text-foreground">
                输入提示音
              </div>
            </div>
            <Switch
              checked={config.sound_cue}
              onCheckedChange={(checked) =>
                onSaveConfig({ ...config, sound_cue: checked })
              }
              aria-label="输入提示音"
            />
          </div>

          <div className="flex items-center justify-between gap-4 py-3.5">
            <div>
              <div className="text-xs font-medium text-foreground">
                开机自动启动
              </div>
            </div>
            <Switch
              checked={config.autostart}
              onCheckedChange={(checked) =>
                onSaveConfig({ ...config, autostart: checked })
              }
              aria-label="开机自动启动"
            />
          </div>
        </Card>
      </section>

      {/* 5. 数据管理 */}
      <section className="space-y-3">
        <div className="flex items-center gap-2">
          <Database size={16} className="text-ink-3" />
          <h2 className="text-sm font-semibold">数据管理</h2>
        </div>

        <Card className="divide-y divide-border/70 px-4">
          <div className="flex items-center justify-between gap-4 py-3.5">
            <div className="text-xs font-medium text-foreground">
              历史保留时长
            </div>
            <div className="inline-flex gap-0.5 rounded-md bg-mod-2 p-0.5">
              {RETENTION_OPTIONS.map((opt) => (
                <button
                  key={opt.days}
                  type="button"
                  onClick={() =>
                    onSaveConfig({ ...config, history_retention_days: opt.days })
                  }
                  className={cn(
                    "cursor-default rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                    config.history_retention_days === opt.days
                      ? "bg-mod text-ink shadow-[inset_0_0_0_1px_var(--line-2)]"
                      : "text-muted-foreground hover:text-foreground"
                  )}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>

          <div className="flex items-center justify-between gap-4 py-3.5">
            <div className="text-xs font-medium text-foreground">导出备份</div>
            <div className="flex items-center gap-1.5">
              <Button
                variant="outline"
                size="sm"
                disabled={exporting}
                onClick={() => handleExport(false)}
              >
                仅配置
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={exporting}
                onClick={() => handleExport(true)}
              >
                配置和历史
              </Button>
            </div>
          </div>

          <div className="flex items-center justify-between gap-4 py-3.5">
            <div className="text-xs font-medium text-foreground">导入备份</div>
            <input
              ref={fileInputRef}
              type="file"
              accept=".json,application/json"
              className="hidden"
              onChange={handleFilePicked}
            />
            {pendingImport ? (
              <div className="flex items-center gap-1.5">
                <Button
                  variant="outline"
                  size="sm"
                  disabled={importing}
                  onClick={() => applyPendingImport(false)}
                >
                  仅配置
                </Button>
                <Button
                  variant="brand"
                  size="sm"
                  disabled={importing}
                  onClick={() => applyPendingImport(true)}
                >
                  配置和历史（{pendingImport.historyCount} 条）
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={importing}
                  onClick={() => setPendingImport(null)}
                >
                  取消
                </Button>
              </div>
            ) : (
              <Button
                variant="outline"
                size="sm"
                disabled={importing}
                onClick={() => fileInputRef.current?.click()}
              >
                {importing ? "导入中" : "选择文件"}
              </Button>
            )}
          </div>

          <div className="flex items-center justify-between gap-4 py-3.5">
            <div className="flex items-baseline gap-2">
              <span className="text-xs font-medium text-foreground">
                历史记录
              </span>
              {historyCount > 0 ? (
                <span className="font-mono text-[11px] text-ink-3">
                  {historyCount} 条
                </span>
              ) : null}
            </div>
            {confirmClearHistory ? (
              <div className="flex items-center gap-1.5">
                <Button
                  variant="destructive"
                  size="sm"
                  onClick={async () => {
                    await onClearHistory();
                    setConfirmClearHistory(false);
                    toast.success("已清空全部历史记录");
                  }}
                >
                  确认清空
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => setConfirmClearHistory(false)}
                >
                  取消
                </Button>
              </div>
            ) : (
              <Button
                variant="outline"
                size="sm"
                disabled={historyCount === 0}
                onClick={() => setConfirmClearHistory(true)}
                className="border-err/40 text-err hover:border-err/60 hover:bg-err/10"
              >
                清空全部
              </Button>
            )}
          </div>
        </Card>
      </section>
    </div>
  );
}

/** The single user-written style: shows its name and the first line of its prompt. */
function CustomStyleCard({
  name,
  prompt,
  selected,
  onSelect,
}: {
  name: string;
  prompt: string;
  selected: boolean;
  onSelect: () => void;
}) {
  const firstLine = prompt.trim().split("\n")[0]?.trim() ?? "";
  return (
    <button
      type="button"
      onClick={onSelect}
      className={cn(
        "flex cursor-default flex-col items-start rounded-lg border p-3 text-left transition-all",
        selected
          ? "border-acc bg-mod-2 shadow-[inset_0_0_0_1px_var(--acc)]"
          : "border-dashed border-border bg-background/50 hover:bg-accent/45"
      )}
    >
      <span className="w-full truncate text-xs font-semibold text-foreground">{name}</span>
      <div className="mt-2.5 w-full flex-1 rounded-lg border border-border/60 bg-card/85 p-2 text-[10.5px] leading-relaxed">
        {firstLine ? (
          <div className="line-clamp-3 text-foreground/85">{firstLine}</div>
        ) : (
          <div className="text-muted-foreground">还没写，选中后在下方编辑</div>
        )}
      </div>
    </button>
  );
}

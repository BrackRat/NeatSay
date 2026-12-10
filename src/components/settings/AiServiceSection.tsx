import * as React from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import {
  CheckCircle,
  CircleNotch,
  Eye,
  EyeSlash,
  Sparkle,
} from "@phosphor-icons/react";
import { toast } from "sonner";
import { ModelPicker } from "@/components/ModelPicker";
import { ExternalLink } from "@/components/ExternalLink";
import { ProviderIcon } from "@/components/ProviderIcon";
import { DoubaoAdvanced, DoubaoModeRow } from "@/components/settings/DoubaoOptions";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { SimpleTooltip } from "@/components/ui/tooltip";
import {
  ASR_PROVIDERS,
  DEFAULT_ASR_MODELS,
  DEFAULT_LLM_MODELS,
  LLM_PROVIDERS,
} from "@/lib/providers";
import { fetchProviderModels, testProviderConnection } from "@/lib/tauri";
import type {
  AppConfig,
  ProviderCredential,
  ProviderId,
  ThinkingMode,
} from "@/lib/types";
import { cn } from "@/lib/utils";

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
  const doubao = role === "asr" && selectedProvider === "doubao";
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
            onBlur={() => {
              const nextUrl = urlDraft.trim() || null;
              if (nextUrl !== (cred.custom_base_url ?? null)) {
                onSaveCredential("custom", {
                  custom_base_url: nextUrl,
                });
              }
            }}
            placeholder="https://api.example.com/v1"
            className="font-mono text-xs"
          />
        </div>
      ) : null}

      {doubao ? (
        <DoubaoModeRow cred={cred} onSave={(patch) => onSaveCredential("doubao", patch)} />
      ) : null}

      {doubao && !cred.asr_offline_final ? null : (
      <ModelPicker
        label={doubao ? "离线识别资源" : role === "asr" ? "语音识别模型（ASR）" : "文本润色模型（LLM）"}
        config={config}
        provider={selectedProvider}
        role={role}
        value={modelValue}
        defaultModel={defaultModel}
        models={cachedModels}
        onModelsFetched={(list) => onModelsFetched(selectedProvider, role, list)}
        onChange={(nextModel) => {
          const nextVal = nextModel?.trim() || null;
          const prevVal = modelValue?.trim() || null;
          if (nextVal === prevVal) return;
          onSaveCredential(
            selectedProvider,
            role === "asr"
              ? { custom_asr_model: nextVal }
              : { custom_llm_model: nextVal }
          );
        }}
      />
      )}

      {doubao ? (
        <DoubaoAdvanced cred={cred} onSave={(patch) => onSaveCredential("doubao", patch)} />
      ) : null}

      {role === "llm" && onChangeThinking ? (
        <ThinkingModeRow
          value={config.thinking_mode}
          onChange={onChangeThinking}
        />
      ) : null}
    </div>
  );
}

function AiServiceStatusBadge({
  isReady,
  savedSeq,
  isSavedVisible,
}: {
  isReady: boolean;
  savedSeq: number;
  isSavedVisible: boolean;
}) {
  const reducedMotion = useReducedMotion();
  const stateKey = isSavedVisible ? "saved" : isReady ? "ready" : "unready";

  return (
    <span
      role="status"
      aria-live="polite"
      aria-atomic="true"
      className={cn(
        "relative inline-flex h-5 items-center gap-1 rounded-full border px-2 text-[11px] font-medium leading-none tracking-tight select-none transition-[background-color,border-color,color] duration-200",
        isSavedVisible
          ? "border-acc/40 bg-brand-soft text-ink"
          : isReady
            ? "border-line/90 bg-mod-2 text-ink"
            : "border-acc/25 bg-brand-soft text-acc"
      )}
    >
      {isSavedVisible && !reducedMotion ? (
        <motion.span
          key={`ring-${savedSeq}`}
          aria-hidden="true"
          initial={{ opacity: 0.55, scale: 1 }}
          animate={{ opacity: 0, scale: 1.12 }}
          transition={{ duration: 0.42, ease: [0.2, 0, 0, 1] }}
          className="pointer-events-none absolute -inset-px rounded-full border border-acc"
        />
      ) : null}

      <span className="relative inline-flex h-full items-center overflow-hidden">
        <AnimatePresence mode="popLayout" initial={false}>
          <motion.span
            key={stateKey}
            initial={reducedMotion ? { opacity: 0 } : { opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            exit={reducedMotion ? { opacity: 0 } : { opacity: 0, y: -4 }}
            transition={{ duration: 0.16, ease: [0.2, 0, 0, 1] }}
            className="inline-flex items-center gap-1 whitespace-nowrap"
          >
            {stateKey === "saved" ? (
              <>
                <motion.span
                  key={`icon-${savedSeq}`}
                  initial={reducedMotion ? false : { scale: 0.72, opacity: 0 }}
                  animate={{ scale: 1, opacity: 1 }}
                  transition={{ type: "spring", stiffness: 520, damping: 28 }}
                  className="inline-flex shrink-0 text-acc"
                >
                  <CheckCircle size={12} weight="fill" />
                </motion.span>
                <span key={`print-${savedSeq}`} className="print">
                  <span className="ink-in">已保存</span>
                  <span className="head" />
                </span>
              </>
            ) : stateKey === "ready" ? (
              <>
                <CheckCircle size={12} className="shrink-0" />
                <span>当前已就绪</span>
              </>
            ) : (
              <span>待配置 Key</span>
            )}
          </motion.span>
        </AnimatePresence>
      </span>
    </span>
  );
}

interface AiServiceSectionProps {
  config: AppConfig;
  isReady: boolean;
  onSaveConfig: (next: AppConfig) => Promise<{ ok: boolean; ready: boolean } | void>;
}

export function AiServiceSection({ config, isReady, onSaveConfig }: AiServiceSectionProps) {
  const [modelCache, setModelCache] = React.useState<Record<string, string[]>>({});
  const [aiSaveFeedback, setAiSaveFeedback] = React.useState<{
    visible: boolean;
    seq: number;
  }>({ visible: false, seq: 0 });
  const aiSaveFeedbackRef = React.useRef(aiSaveFeedback);
  aiSaveFeedbackRef.current = aiSaveFeedback;
  const aiDebounceTimerRef = React.useRef<number | null>(null);
  const aiHideTimerRef = React.useRef<number | null>(null);

  const clearAiTimers = React.useCallback(() => {
    if (aiDebounceTimerRef.current !== null) {
      window.clearTimeout(aiDebounceTimerRef.current);
      aiDebounceTimerRef.current = null;
    }
    if (aiHideTimerRef.current !== null) {
      window.clearTimeout(aiHideTimerRef.current);
      aiHideTimerRef.current = null;
    }
  }, []);

  React.useEffect(() => clearAiTimers, [clearAiTimers]);

  React.useEffect(() => {
    if (!isReady) {
      clearAiTimers();
      setAiSaveFeedback((prev) =>
        prev.visible ? { ...prev, visible: false } : prev
      );
    }
  }, [isReady, clearAiTimers]);

  const scheduleSavedBadge = React.useCallback(() => {
    clearAiTimers();
    const showAndScheduleHide = () => {
      setAiSaveFeedback((prev) => ({
        visible: true,
        seq: prev.visible ? prev.seq : prev.seq + 1,
      }));
      aiHideTimerRef.current = window.setTimeout(() => {
        setAiSaveFeedback((prev) => ({ ...prev, visible: false }));
        aiHideTimerRef.current = null;
      }, 1600);
    };

    if (aiSaveFeedbackRef.current.visible) {
      // Keep the pill steadily visible on follow-up edits without re-animating.
      showAndScheduleHide();
      return;
    }

    aiDebounceTimerRef.current = window.setTimeout(() => {
      aiDebounceTimerRef.current = null;
      showAndScheduleHide();
    }, 260);
  }, [clearAiTimers]);

  const saveAiConfig = async (next: AppConfig) => {
    const res = await onSaveConfig(next);
    const savedReady = res ? res.ok && res.ready : isReady;
    if (!savedReady) {
      clearAiTimers();
      setAiSaveFeedback((prev) =>
        prev.visible ? { ...prev, visible: false } : prev
      );
      return;
    }
    scheduleSavedBadge();
  };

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
    await saveAiConfig({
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
      onCheckedChange={(checked) => void saveAiConfig({ ...config, skip_polish: !checked })}
      aria-label="开启 AI 润色"
    />
  );
  const saveProviders = (asr: ProviderId, llm: ProviderId) => {
    if (asr === asrProvider && llm === llmProvider) return Promise.resolve();
    return saveAiConfig({
      ...config,
      split_providers: true,
      active_provider: asr,
      asr_provider: asr,
      llm_provider: llm,
    });
  };

  return (
    <section className="space-y-3">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Sparkle size={16} className="text-ink-3" />
          <h2 className="text-sm font-semibold">AI 语音与润色服务</h2>
        </div>
        <AiServiceStatusBadge
          isReady={isReady}
          savedSeq={aiSaveFeedback.seq}
          isSavedVisible={aiSaveFeedback.visible}
        />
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
            onChangeThinking={(next) => {
              if (next !== config.thinking_mode) {
                void saveAiConfig({ ...config, thinking_mode: next });
              }
            }}
            titleExtra={polishSwitch}
          />
        )}
      </Card>
    </section>
  );
}

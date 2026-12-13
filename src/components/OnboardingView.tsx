import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowLeft,
  ArrowRight,
  CheckCircle,
  CircleNotch,
  Eye,
  EyeSlash,
} from "@phosphor-icons/react";
import { toast } from "sonner";
import { BrandMark } from "@/components/BrandMark";
import { ExternalLink } from "@/components/ExternalLink";
import { HotkeyPicker } from "@/components/HotkeyPicker";
import { ProviderIcon } from "@/components/ProviderIcon";
import { AgentBindStep } from "@/components/onboarding/AgentBindStep";
import { PlaygroundStep } from "@/components/onboarding/PlaygroundStep";
import { ThemeHeroStep } from "@/components/onboarding/ThemeHeroStep";
import { TitleBar } from "@/components/TitleBar";
import { TriggerModeSwitch } from "@/components/TriggerModeSwitch";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { ASR_PROVIDERS, LLM_PROVIDERS, type RoleProviderMeta } from "@/lib/providers";
import { testProviderConnection } from "@/lib/tauri";
import type { HeroThemeChoice } from "@/lib/themeSplit";
import type { AppConfig, HistoryItem, ProviderCredential, ProviderId } from "@/lib/types";
import { cn } from "@/lib/utils";

interface OnboardingViewProps {
  config: AppConfig;
  isReady: boolean;
  isRecording: boolean;
  history: HistoryItem[];
  onSaveConfig: (next: AppConfig) => Promise<void>;
  /** Leave onboarding and enter the app. */
  onFinish: () => void;
  /** Opened again from Settings: start at the first step, not where setup left off. */
  replay?: boolean;
}

type Step = "theme" | "asr" | "llm" | "try" | "agent" | "playground";
type Role = "asr" | "llm";
const STEPS: Step[] = ["theme", "asr", "llm", "try", "agent", "playground"];

const SAMPLE_SENTENCE = "嗯，那个，明天上午十点我们开个会，讨论一下新版本的发布计划。";

/** First-run landing: pick a speech service, a polish service, then try the hotkey once. */
export function OnboardingView({
  config,
  isReady,
  isRecording,
  history,
  onSaveConfig,
  onFinish,
  replay = false,
}: OnboardingViewProps) {
  // Browser preview: ?playground opens the agent playground directly.
  const [step, setStep] = React.useState<Step>(() =>
    new URLSearchParams(window.location.search).has("playground") ? "playground" : isReady && !replay ? "try" : "theme"
  );
  const [selectedTheme, setSelectedTheme] = React.useState<HeroThemeChoice | null>(null);
  const stepIndex = STEPS.indexOf(step);

  const asrProvider: ProviderId = config.split_providers
    ? config.asr_provider ?? config.active_provider
    : config.active_provider;

  const saveCredential = (cfg: AppConfig, provider: ProviderId, patch: Partial<ProviderCredential>) => ({
    ...cfg,
    credentials: {
      ...cfg.credentials,
      [provider]: { ...(cfg.credentials[provider] ?? { api_key: "" }), ...patch },
    },
  });

  return (
    <div className="relative flex flex-1 flex-col overflow-hidden">
      <TitleBar
        className="absolute inset-x-0 top-0 z-50"
        tone={step === "theme" ? (selectedTheme === "dark" ? "dark" : "light") : undefined}
      />

      <AnimatePresence mode="wait" initial={false}>
        {step === "theme" ? (
          <motion.div
            key="theme-hero"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0, scale: 0.992 }}
            transition={{ duration: 0.24, ease: [0.2, 0, 0, 1] }}
            className="h-full w-full"
          >
            <ThemeHeroStep
              selectedTheme={selectedTheme}
              onSelectTheme={(theme) => {
                setSelectedTheme(theme);
                void onSaveConfig({ ...config, theme });
              }}
              onResetSplit={() => setSelectedTheme(null)}
              onContinue={() => setStep("asr")}
              stepCount={STEPS.length}
            />
          </motion.div>
        ) : step === "playground" ? (
          <motion.div
            key="playground"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.22, ease: [0.2, 0, 0, 1] }}
            className="h-full w-full"
          >
            <PlaygroundStep config={config} onFinish={onFinish} />
          </motion.div>
        ) : (
          <motion.div
            key="setup-steps"
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -6 }}
            transition={{ duration: 0.22, ease: [0.2, 0, 0, 1] }}
            className="flex flex-1 flex-col items-center justify-center overflow-y-auto px-8 pt-10 pb-12"
          >
            <div className="w-full max-w-[540px]">
              <div className="flex flex-col items-center text-center">
                <BrandMark size={44} />
                <h1 className="mt-4 text-2xl font-semibold tracking-tight">欢迎使用 NeatSay</h1>
                <div className="mt-3 flex items-center gap-1.5">
                  {STEPS.map((s, idx) => (
                    <span
                      key={s}
                      className={cn(
                        "h-1.5 rounded-[1px] transition-all duration-300",
                        idx === stepIndex
                          ? "w-6 bg-brand"
                          : idx < stepIndex
                            ? "w-1.5 bg-brand/50"
                            : "w-1.5 bg-border"
                      )}
                    />
                  ))}
                </div>
              </div>

              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={step}
                  initial={{ opacity: 0, x: 16 }}
                  animate={{ opacity: 1, x: 0 }}
                  exit={{ opacity: 0, x: -16 }}
                  transition={{ duration: 0.2, ease: "easeOut" }}
                  className="mt-8"
                >
                  {step === "asr" ? (
                    <ConnectStep
                      role="asr"
                      title="听写"
                      subtitle="把声音转成文字"
                      options={ASR_PROVIDERS}
                      initial={asrProvider === "deepseek" ? "openai" : asrProvider}
                      config={config}
                      onBack={() => setStep("theme")}
                      onConnected={async (provider, patch) => {
                        await onSaveConfig(
                          saveCredential(
                            { ...config, split_providers: true, active_provider: provider, asr_provider: provider },
                            provider,
                            patch
                          )
                        );
                        setStep("llm");
                      }}
                    />
                  ) : step === "llm" ? (
                    <ConnectStep
                      role="llm"
                      title="润色"
                      subtitle="把口语整理成书面文字"
                      options={LLM_PROVIDERS}
                      // Default to the same platform as 听写, so its key carries over.
                      initial={config.llm_provider ?? asrProvider}
                      config={config}
                      onBack={() => setStep("asr")}
                      onConnected={async (provider, patch) => {
                        await onSaveConfig(
                          saveCredential(
                            { ...config, split_providers: true, llm_provider: provider, skip_polish: false },
                            provider,
                            patch
                          )
                        );
                        setStep("try");
                      }}
                      onSkip={async () => {
                        await onSaveConfig({ ...config, skip_polish: true });
                        setStep("try");
                      }}
                    />
                  ) : step === "try" ? (
                    <TryStep
                      config={config}
                      isRecording={isRecording}
                      history={history}
                      onSaveConfig={onSaveConfig}
                      onBack={() => setStep("llm")}
                      onFinish={() => setStep("agent")}
                    />
                  ) : step === "agent" ? (
                    <AgentBindStep
                      config={config}
                      onSaveConfig={onSaveConfig}
                      onBack={() => setStep("try")}
                      onContinue={() => setStep("playground")}
                    />
                  ) : null}
                </motion.div>
              </AnimatePresence>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

function ConnectStep({
  role,
  title,
  subtitle,
  options,
  initial,
  config,
  onBack,
  onConnected,
  onSkip,
}: {
  role: Role;
  title: string;
  subtitle: string;
  options: RoleProviderMeta[];
  initial: ProviderId;
  config: AppConfig;
  onBack?: () => void;
  onConnected: (provider: ProviderId, patch: Partial<ProviderCredential>) => Promise<void>;
  onSkip?: () => Promise<void>;
}) {
  const [provider, setProvider] = React.useState<ProviderId>(
    options.some((o) => o.id === initial) ? initial : options[0].id
  );
  const cred = config.credentials[provider];
  const [apiKey, setApiKey] = React.useState(cred?.api_key ?? "");
  const [baseUrl, setBaseUrl] = React.useState(cred?.custom_base_url ?? "");
  const [model, setModel] = React.useState(
    (role === "asr" ? cred?.custom_asr_model : cred?.custom_llm_model) ?? ""
  );
  const [showKey, setShowKey] = React.useState(false);
  const [testing, setTesting] = React.useState(false);

  // Keys are stored per provider, so switching (or reusing the 听写 platform) prefills.
  React.useEffect(() => {
    const c = config.credentials[provider];
    setApiKey(c?.api_key ?? "");
    setBaseUrl(c?.custom_base_url ?? "");
    setModel((role === "asr" ? c?.custom_asr_model : c?.custom_llm_model) ?? "");
  }, [provider, role, config.credentials]);

  const option = options.find((o) => o.id === provider) ?? options[0];
  const isCustom = provider === "custom";

  const handleConnect = async () => {
    const key = apiKey.trim();
    if (!key) {
      toast.error("请先粘贴 API Key");
      return;
    }
    if (isCustom && (!baseUrl.trim() || !model.trim())) {
      toast.error("请填写接口地址和模型名称");
      return;
    }
    const patch: Partial<ProviderCredential> = isCustom
      ? {
          api_key: key,
          custom_base_url: baseUrl.trim(),
          ...(role === "asr" ? { custom_asr_model: model.trim() } : { custom_llm_model: model.trim() }),
        }
      : { api_key: key };
    setTesting(true);
    try {
      const testConfig: AppConfig = {
        ...config,
        credentials: {
          ...config.credentials,
          [provider]: { ...(config.credentials[provider] ?? { api_key: "" }), ...patch },
        },
      };
      const result = await testProviderConnection(testConfig, provider);
      if (result.ok) {
        await onConnected(provider, patch);
      } else {
        toast.error(result.message);
      }
    } finally {
      setTesting(false);
    }
  };

  return (
    <div className="space-y-3">
      <div className="flex items-baseline gap-2">
        <span className="text-sm font-medium">{title}</span>
        <span className="text-[11px] text-muted-foreground">{subtitle}</span>
      </div>
      <div className="grid grid-cols-4 gap-2">
        {options.map((o) => {
          const selected = provider === o.id;
          return (
            <button
              key={o.id}
              type="button"
              onClick={() => setProvider(o.id)}
              className={cn(
                "flex cursor-default flex-col items-center gap-1.5 rounded-xl border px-1.5 py-3 transition-all",
                selected
                  ? "border-acc bg-mod-2 shadow-[inset_0_0_0_1px_var(--acc)]"
                  : "border-border bg-card hover:bg-accent/50"
              )}
            >
              <ProviderIcon provider={o.id} size={16} />
              <span className="w-full truncate text-center text-[11.5px] font-medium">{o.name}</span>
            </button>
          );
        })}
      </div>

      {isCustom ? (
        <div className="grid grid-cols-[1fr_180px] gap-2 pt-2">
          <div className="space-y-1">
            <span className="text-[11px] font-medium text-muted-foreground">接口地址</span>
            <Input
              value={baseUrl}
              onChange={(e) => setBaseUrl(e.target.value)}
              placeholder="https://api.example.com/v1"
              className="h-10 font-mono text-xs"
            />
          </div>
          <div className="space-y-1">
            <span className="text-[11px] font-medium text-muted-foreground">模型</span>
            <Input
              value={model}
              onChange={(e) => setModel(e.target.value)}
              placeholder={role === "asr" ? "whisper-1" : "gpt-4o-mini"}
              className="h-10 font-mono text-xs"
            />
          </div>
        </div>
      ) : null}

      <div className="flex items-center justify-between pt-2">
        <span className="text-sm font-medium">{option.name} API Key</span>
        {option.keyUrl ? <ExternalLink href={option.keyUrl}>获取 Key ↗</ExternalLink> : null}
      </div>
      <div className="relative">
        <Input
          type={showKey ? "text" : "password"}
          value={apiKey}
          onChange={(e) => setApiKey(e.target.value)}
          placeholder={option.keyPlaceholder}
          className="h-10 pr-9 font-mono text-xs"
          onKeyDown={(e) => {
            if (e.key === "Enter") handleConnect();
          }}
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

      <Button variant="brand" onClick={handleConnect} disabled={testing} className="h-10 w-full">
        {testing ? (
          <>
            <CircleNotch size={15} className="animate-spin" />
            验证中
          </>
        ) : (
          <>
            连接
            <ArrowRight size={14} />
          </>
        )}
      </Button>

      <div className="flex min-h-4 items-center justify-between pt-1">
        {onBack ? <BackButton onClick={onBack} /> : <span />}
        {onSkip ? (
          <button
            type="button"
            onClick={onSkip}
            className="cursor-default text-[11px] text-muted-foreground transition-colors hover:text-foreground"
          >
            不润色，只转文字
          </button>
        ) : null}
      </div>
    </div>
  );
}

function TryStep({
  config,
  isRecording,
  history,
  onSaveConfig,
  onBack,
  onFinish,
}: {
  config: AppConfig;
  isRecording: boolean;
  history: HistoryItem[];
  onSaveConfig: (next: AppConfig) => Promise<void>;
  onBack: () => void;
  onFinish: () => void;
}) {
  const [text, setText] = React.useState("");
  const [editingHotkey, setEditingHotkey] = React.useState(false);
  const textRef = React.useRef(text);
  textRef.current = text;
  const areaRef = React.useRef<HTMLTextAreaElement | null>(null);
  const toggleMode = config.trigger_mode === "toggle";

  // Dictation pastes into whatever has focus. Keep the box focused, and if the
  // paste didn't land (e.g. focus moved), fill the result in ourselves.
  const firstSeenId = React.useRef(history[0]?.id);
  const latest = history[0];
  React.useEffect(() => {
    if (!latest || latest.id === firstSeenId.current || latest.status === "failed") return;
    firstSeenId.current = latest.id;
    const result = latest.polished_text;
    const timer = window.setTimeout(() => {
      if (!textRef.current.includes(result)) {
        setText((prev) => (prev ? `${prev}\n${result}` : result));
      }
    }, 700);
    return () => window.clearTimeout(timer);
  }, [latest]);

  React.useEffect(() => {
    const refocus = () => areaRef.current?.focus();
    window.addEventListener("focus", refocus);
    return () => window.removeEventListener("focus", refocus);
  }, []);

  const succeeded = text.trim().length > 0;

  return (
    <div className="space-y-4">
      <div className="text-center">
        <div className="text-sm font-medium">试着读出这句话</div>
        <div className="mt-3 rounded-xl border border-border bg-card px-4 py-3 text-[15px] leading-relaxed text-foreground">
          “{SAMPLE_SENTENCE}”
        </div>
      </div>

      <div className="flex flex-col items-center gap-2">
        <TriggerModeSwitch
          value={config.trigger_mode}
          onChange={async (mode) => {
            await onSaveConfig({ ...config, trigger_mode: mode });
            areaRef.current?.focus();
          }}
        />
        <div className="flex items-center justify-center gap-2 text-sm">
          <span className="text-muted-foreground">{toggleMode ? "按一下" : "按住"}</span>
          <button
            type="button"
            onClick={() => setEditingHotkey((v) => !v)}
            title="更换快捷键"
            className={cn(
              "cursor-default whitespace-nowrap rounded-lg border px-2.5 py-1 text-sm font-semibold shadow-2xs transition-colors",
              isRecording
                ? "border-brand bg-brand text-brand-foreground"
                : "border-border bg-card text-foreground hover:border-brand/50"
            )}
          >
            {config.hotkey.label}
          </button>
          <span className="text-muted-foreground">
            {isRecording
              ? toggleMode
                ? "聆听中… 再按一下结束"
                : "聆听中… 松开结束"
              : toggleMode
                ? "开始说，再按一下结束"
                : "说话，松开结束"}
          </span>
        </div>
        <button
          type="button"
          onClick={() => setEditingHotkey((v) => !v)}
          className="cursor-default text-[11px] text-muted-foreground transition-colors hover:text-foreground"
        >
          {editingHotkey ? "收起" : "更换快捷键"}
        </button>
        <AnimatePresence initial={false}>
          {editingHotkey ? (
            <motion.div
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={{ opacity: 0, height: 0 }}
              transition={{ duration: 0.18 }}
              className="overflow-hidden"
            >
              <HotkeyPicker
                value={config.hotkey}
                className="justify-center pt-1"
                onChange={async (binding) => {
                  await onSaveConfig({ ...config, hotkey: binding });
                  setEditingHotkey(false);
                  areaRef.current?.focus();
                }}
              />
            </motion.div>
          ) : null}
        </AnimatePresence>
      </div>

      <Textarea
        ref={areaRef}
        value={text}
        onChange={(e) => setText(e.target.value)}
        autoFocus
        placeholder="整理好的文字会出现在这里"
        className={cn("min-h-[88px] bg-card text-sm transition-colors", succeeded && "border-success/60")}
      />

      <Button variant={succeeded ? "brand" : "outline"} onClick={onFinish} className="h-10 w-full">
        {succeeded ? (
          <>
            <CheckCircle size={15} weight="fill" />
            好了，继续
          </>
        ) : (
          "跳过"
        )}
      </Button>

      <div className="flex justify-center">
        <BackButton onClick={onBack} label="更换服务" />
      </div>
    </div>
  );
}

function BackButton({ onClick, label = "返回" }: { onClick: () => void; label?: string }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="inline-flex cursor-default items-center gap-1 text-[11px] text-muted-foreground transition-colors hover:text-foreground"
    >
      <ArrowLeft size={11} />
      {label}
    </button>
  );
}

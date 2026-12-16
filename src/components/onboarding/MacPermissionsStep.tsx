import * as React from "react";
import {
  ArrowLeft,
  ArrowRight,
  CheckCircle,
  CursorClick,
  HandPointing,
  Microphone,
  Monitor,
  ShieldCheck,
} from "@phosphor-icons/react";
import { toast } from "sonner";
import { BrandMark } from "@/components/BrandMark";
import { Button } from "@/components/ui/button";
import { getPermissionsStatus, requestPermission } from "@/lib/tauri";
import type { PermissionsStatus } from "@/lib/types";
import { cn } from "@/lib/utils";

type FocusKind = "accessibility" | "microphone" | "screen_recording";

interface MacPermissionsStepProps {
  onBack: () => void;
  onContinue: () => void;
}

/** macOS-only onboarding step: live permission check + visual System Settings guide. */
export function MacPermissionsStep({ onBack, onContinue }: MacPermissionsStepProps) {
  const [status, setStatus] = React.useState<PermissionsStatus>({
    accessibility: false,
    microphone: "not_determined",
    screen_recording: false,
  });
  const [focused, setFocused] = React.useState<FocusKind>("accessibility");
  const [requesting, setRequesting] = React.useState<FocusKind | null>(null);

  const refresh = React.useCallback(async () => {
    try {
      const next = await getPermissionsStatus();
      setStatus(next);
    } catch {
      // Ignore transient IPC errors while polling.
    }
  }, []);

  React.useEffect(() => {
    void refresh();
    const id = window.setInterval(() => void refresh(), 1000);
    const onFocus = () => void refresh();
    window.addEventListener("focus", onFocus);
    return () => {
      window.clearInterval(id);
      window.removeEventListener("focus", onFocus);
    };
  }, [refresh]);

  const micOk = status.microphone === "authorized";
  const allGranted = status.accessibility && micOk;

  // Auto-advance the visual guide once Accessibility is granted and Microphone still needs action.
  React.useEffect(() => {
    if (status.accessibility && !micOk && focused === "accessibility") {
      setFocused("microphone");
    }
  }, [status.accessibility, micOk, focused]);

  const handleRequest = async (kind: FocusKind) => {
    setFocused(kind);
    setRequesting(kind);
    try {
      await requestPermission(kind);
      window.setTimeout(() => void refresh(), 600);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setRequesting(null);
    }
  };

  return (
    <div className="space-y-4">
      <div className="flex items-baseline justify-between">
        <div className="flex items-baseline gap-2">
          <span className="text-sm font-medium">系统权限</span>
          <span className="text-[11px] text-muted-foreground">
            开启后即可在任意应用中全局唤醒并听写
          </span>
        </div>
        {allGranted && (
          <span className="inline-flex items-center gap-1 text-[11px] font-medium text-emerald-600 dark:text-emerald-400">
            <CheckCircle size={13} weight="fill" />
            已全部就绪
          </span>
        )}
      </div>

      {/* Interactive visual guide mockup */}
      <div className="overflow-hidden rounded-xl border border-line bg-mod/60 p-3.5">
        {focused === "accessibility" ? (
          <AccessibilityMockup granted={status.accessibility} />
        ) : focused === "microphone" ? (
          <MicrophoneMockup state={status.microphone} />
        ) : (
          <ScreenRecordingMockup granted={status.screen_recording} />
        )}
      </div>

      {/* Two live permission rows */}
      <div className="space-y-2">
        <PermissionRow
          active={focused === "accessibility"}
          onSelect={() => setFocused("accessibility")}
          icon={<ShieldCheck size={16} />}
          title="辅助功能"
          detail="用于全局快捷键监听、自动粘贴与选中改写"
          granted={status.accessibility}
          statusLabel={status.accessibility ? "已开启" : "未开启"}
          actionLabel={requesting === "accessibility" ? "正在打开…" : "前往授权"}
          busy={requesting === "accessibility"}
          onAction={() => void handleRequest("accessibility")}
        />
        <PermissionRow
          active={focused === "microphone"}
          onSelect={() => setFocused("microphone")}
          icon={<Microphone size={16} />}
          title="麦克风"
          detail="用于录制语音并进行实时转写"
          granted={micOk}
          statusLabel={
            micOk
              ? "已允许"
              : status.microphone === "denied" || status.microphone === "restricted"
                ? "已拒绝"
                : "待确认"
          }
          actionLabel={
            requesting === "microphone"
              ? "请求中…"
              : status.microphone === "denied" || status.microphone === "restricted"
                ? "打开设置"
                : "允许访问"
          }
          busy={requesting === "microphone"}
          onAction={() => void handleRequest("microphone")}
        />
        <PermissionRow
          active={focused === "screen_recording"}
          onSelect={() => setFocused("screen_recording")}
          icon={<Monitor size={16} />}
          title="屏幕录制（可选）"
          detail="使用 Agent 时捕获屏幕画面，实现「指哪说哪」"
          granted={status.screen_recording}
          statusLabel={status.screen_recording ? "已开启" : "未开启"}
          actionLabel={requesting === "screen_recording" ? "正在打开…" : "前往授权"}
          busy={requesting === "screen_recording"}
          onAction={() => void handleRequest("screen_recording")}
        />
      </div>

      <div className="flex items-center justify-between pt-2">
        <Button variant="ghost" size="sm" onClick={onBack}>
          <ArrowLeft size={14} />
          上一步
        </Button>
        <div className="flex items-center gap-2">
          {!allGranted && (
            <Button variant="ghost" size="sm" onClick={onContinue}>
              稍后设置
            </Button>
          )}
          <Button
            variant={allGranted ? "brand" : "outline"}
            size="sm"
            onClick={onContinue}
          >
            下一步
            <ArrowRight size={14} />
          </Button>
        </div>
      </div>
    </div>
  );
}

function PermissionRow({
  active,
  onSelect,
  icon,
  title,
  detail,
  granted,
  statusLabel,
  actionLabel,
  busy,
  onAction,
}: {
  active: boolean;
  onSelect: () => void;
  icon: React.ReactNode;
  title: string;
  detail: string;
  granted: boolean;
  statusLabel: string;
  actionLabel: string;
  busy: boolean;
  onAction: () => void;
}) {
  return (
    <div
      onClick={onSelect}
      className={cn(
        "flex items-center justify-between gap-3 rounded-xl border px-3.5 py-2.5 transition-colors",
        active
          ? "border-brand/50 bg-card shadow-[inset_0_0_0_1px_color-mix(in_srgb,var(--brand)_25%,transparent)]"
          : "border-border bg-card/70 hover:bg-card"
      )}
    >
      <div className="flex min-w-0 items-center gap-2.5">
        <span
          className={cn(
            "flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border",
            granted
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400"
              : "border-line bg-mod text-ink-2"
          )}
        >
          {icon}
        </span>
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <span className="text-[13px] font-medium text-ink">{title}</span>
            <span
              className={cn(
                "inline-flex items-center gap-1 rounded-full px-1.5 py-0.5 text-[10px] font-medium",
                granted
                  ? "bg-emerald-500/12 text-emerald-600 dark:text-emerald-400"
                  : "bg-amber-500/12 text-amber-700 dark:text-amber-400"
              )}
            >
              <span
                className={cn(
                  "h-1.5 w-1.5 rounded-full",
                  granted ? "bg-emerald-500" : "bg-amber-500"
                )}
              />
              {statusLabel}
            </span>
          </div>
          <p className="truncate text-[11px] text-ink-3">{detail}</p>
        </div>
      </div>

      {granted ? (
        <span className="inline-flex shrink-0 items-center gap-1 text-xs font-medium text-emerald-600 dark:text-emerald-400">
          <CheckCircle size={15} weight="fill" />
          已授权
        </span>
      ) : (
        <Button
          size="sm"
          variant={active ? "brand" : "outline"}
          disabled={busy}
          onClick={(e) => {
            e.stopPropagation();
            onAction();
          }}
          className="shrink-0"
        >
          {actionLabel}
        </Button>
      )}
    </div>
  );
}

/** Crisp macOS System Settings visual guide showing exactly where to toggle NeatSay ON. */
function AccessibilityMockup({ granted }: { granted: boolean }) {
  return (
    <div className="space-y-2.5">
      <div className="flex items-center justify-between text-[11px] text-ink-3">
        <span>系统设置 → 隐私与安全性 → 辅助功能</span>
        <span className="inline-flex items-center gap-1 font-medium text-brand">
          <HandPointing size={12} />
          打开 NeatSay 右侧开关
        </span>
      </div>
      <div className="overflow-hidden rounded-lg border border-line bg-bg shadow-sm">
        {/* macOS window bar */}
        <div className="flex items-center gap-1.5 border-b border-line/70 bg-mod/80 px-2.5 py-1.5">
          <span className="h-2 w-2 rounded-full bg-[#FF5F56]" />
          <span className="h-2 w-2 rounded-full bg-[#FFBD2E]" />
          <span className="h-2 w-2 rounded-full bg-[#27C93F]" />
          <span className="ml-2 text-[10px] font-medium text-ink-3">隐私与安全性 · 辅助功能</span>
        </div>
        <div className="grid grid-cols-[118px_1fr] text-[11px]">
          {/* Left sidebar */}
          <div className="space-y-1 border-r border-line/70 bg-mod/40 p-2 text-ink-3">
            <div className="rounded px-2 py-1 opacity-55">通用</div>
            <div className="rounded px-2 py-1 opacity-55">外观</div>
            <div className="rounded bg-blue-500/15 px-2 py-1 font-medium text-blue-600 dark:text-blue-400">
              隐私与安全性
            </div>
          </div>
          {/* Right pane */}
          <div className="space-y-2 p-2.5">
            <div className="text-[10px] text-ink-3">允许下列应用程序控制你的电脑：</div>
            <div className="rounded-md border border-line/80 bg-card">
              <div className="flex items-center justify-between border-b border-line/50 px-2.5 py-1.5 opacity-45">
                <span>终端</span>
                <span className="h-3.5 w-6 rounded-full bg-border" />
              </div>
              <div className="relative flex items-center justify-between bg-brand-soft/45 px-2.5 py-1.5">
                <div className="flex items-center gap-1.5">
                  <BrandMark size={15} />
                  <span className="font-medium text-ink">NeatSay</span>
                </div>
                <div className="relative flex items-center gap-1.5">
                  <span
                    className={cn(
                      "flex h-4 w-7 items-center rounded-full p-0.5 transition-colors",
                      granted ? "justify-end bg-emerald-500" : "justify-end bg-blue-500 ring-2 ring-brand/60 ring-offset-1 ring-offset-card"
                    )}
                  >
                    <span className="h-3 w-3 rounded-full bg-white shadow-xs" />
                  </span>
                  {!granted && (
                    <CursorClick
                      size={14}
                      weight="fill"
                      className="text-brand"
                    />
                  )}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

/** Crisp macOS Microphone prompt / settings visual guide. */
function MicrophoneMockup({ state }: { state: PermissionsStatus["microphone"] }) {
  const denied = state === "denied" || state === "restricted";
  const granted = state === "authorized";

  if (denied) {
    return (
      <div className="space-y-2.5">
        <div className="flex items-center justify-between text-[11px] text-ink-3">
          <span>系统设置 → 隐私与安全性 → 麦克风</span>
          <span className="inline-flex items-center gap-1 font-medium text-brand">
            <HandPointing size={12} />
            重新开启 NeatSay 开关
          </span>
        </div>
        <div className="overflow-hidden rounded-lg border border-line bg-bg p-3 shadow-sm">
          <div className="flex items-center justify-between rounded-md border border-brand/40 bg-brand-soft/35 px-3 py-2 text-[11.5px]">
            <div className="flex items-center gap-2">
              <BrandMark size={16} />
              <span className="font-medium text-ink">NeatSay</span>
            </div>
            <span className="flex h-4 w-7 items-center justify-end rounded-full bg-blue-500 p-0.5 ring-2 ring-brand/60 ring-offset-1 ring-offset-bg">
              <span className="h-3 w-3 rounded-full bg-white" />
            </span>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="space-y-2.5">
      <div className="flex items-center justify-between text-[11px] text-ink-3">
        <span>点击下方「允许访问」后，在系统弹窗中确认</span>
        <span className="inline-flex items-center gap-1 font-medium text-brand">
          <HandPointing size={12} />
          点击「允许」
        </span>
      </div>
      <div className="mx-auto max-w-[260px] rounded-xl border border-line bg-bg px-4 py-3 text-center shadow-sm">
        <div className="mx-auto flex justify-center">
          <BrandMark size={28} />
        </div>
        <div className="mt-2 text-[12px] font-semibold text-ink">“NeatSay”想访问麦克风</div>
        <div className="mt-0.5 text-[10.5px] text-ink-3">
          NeatSay 需要访问麦克风以录制你的语音并进行语音输入。
        </div>
        <div className="mt-3 grid grid-cols-2 gap-1.5 text-[11px]">
          <div className="rounded-md border border-line bg-mod py-1 text-ink-3">不允许</div>
          <div
            className={cn(
              "flex items-center justify-center gap-1 rounded-md py-1 font-medium text-white",
              granted
                ? "bg-emerald-500"
                : "bg-blue-500 ring-2 ring-brand/70 ring-offset-1 ring-offset-bg"
            )}
          >
            允许
            {!granted && <CursorClick size={12} weight="fill" />}
          </div>
        </div>
      </div>
    </div>
  );
}

/** Crisp macOS Screen Recording System Settings visual guide. */
function ScreenRecordingMockup({ granted }: { granted: boolean }) {
  return (
    <div className="space-y-2.5">
      <div className="flex items-center justify-between text-[11px] text-ink-3">
        <span>系统设置 → 隐私与安全性 → 录屏与系统录音</span>
        <span className="inline-flex items-center gap-1 font-medium text-brand">
          <HandPointing size={12} />
          打开 NeatSay 右侧开关
        </span>
      </div>
      <div className="overflow-hidden rounded-lg border border-line bg-bg shadow-sm">
        <div className="flex items-center gap-1.5 border-b border-line/70 bg-mod/80 px-2.5 py-1.5">
          <span className="h-2 w-2 rounded-full bg-[#FF5F56]" />
          <span className="h-2 w-2 rounded-full bg-[#FFBD2E]" />
          <span className="h-2 w-2 rounded-full bg-[#27C93F]" />
          <span className="ml-2 text-[10px] font-medium text-ink-3">隐私与安全性 · 录屏与系统录音</span>
        </div>
        <div className="p-2.5 text-[11px]">
          <div className="flex items-center justify-between rounded-md border border-brand/40 bg-brand-soft/35 px-2.5 py-1.5">
            <div className="flex items-center gap-1.5">
              <BrandMark size={15} />
              <span className="font-medium text-ink">NeatSay</span>
            </div>
            <div className="flex items-center gap-1.5">
              <span
                className={cn(
                  "flex h-4 w-7 items-center justify-end rounded-full p-0.5 transition-colors",
                  granted
                    ? "bg-emerald-500"
                    : "bg-blue-500 ring-2 ring-brand/60 ring-offset-1 ring-offset-bg"
                )}
              >
                <span className="h-3 w-3 rounded-full bg-white shadow-xs" />
              </span>
              {!granted && <CursorClick size={14} weight="fill" className="text-brand" />}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

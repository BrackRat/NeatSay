import * as React from "react";
import { Microphone, ShieldWarning } from "@phosphor-icons/react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { getPermissionsStatus, requestPermission } from "@/lib/tauri";
import type { PermissionsStatus } from "@/lib/types";

/**
 * Live macOS permission banner shown in the main window whenever Accessibility
 * or Microphone permission is missing. Polls while missing and disappears as
 * soon as both permissions are granted.
 */
export function MacPermissionsBanner() {
  const [status, setStatus] = React.useState<PermissionsStatus | null>(null);
  const [busy, setBusy] = React.useState<"accessibility" | "microphone" | null>(null);

  const refresh = React.useCallback(async () => {
    try {
      const next = await getPermissionsStatus();
      setStatus(next);
    } catch {
      // Ignore transient errors.
    }
  }, []);

  const missingAx = status !== null && !status.accessibility;
  const missingMic = status !== null && status.microphone !== "authorized";
  const hasMissing = missingAx || missingMic;

  React.useEffect(() => {
    void refresh();
    const onFocus = () => void refresh();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [refresh]);

  // Poll every 2s only while a permission is missing so it auto-dismisses right after granting.
  React.useEffect(() => {
    if (!hasMissing) return;
    const id = window.setInterval(() => void refresh(), 2000);
    return () => window.clearInterval(id);
  }, [hasMissing, refresh]);

  if (!hasMissing) return null;

  const handleRequest = async (kind: "accessibility" | "microphone") => {
    setBusy(kind);
    try {
      await requestPermission(kind);
      window.setTimeout(() => void refresh(), 600);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="mx-7 mb-1 mt-1 flex flex-wrap items-center justify-between gap-2.5 rounded-xl border border-amber-500/35 bg-amber-500/[0.08] px-3.5 py-2 text-xs">
      <div className="flex min-w-0 items-center gap-2 text-amber-900 dark:text-amber-200">
        <ShieldWarning size={16} weight="fill" className="shrink-0 text-amber-500" />
        <span className="truncate font-medium">
          {missingAx && missingMic
            ? "尚未开启「辅助功能」和「麦克风」权限，全局快捷键与录音暂不可用"
            : missingAx
              ? "尚未开启「辅助功能」权限，无法在外部应用监听快捷键或自动粘贴"
              : "尚未允许「麦克风」权限，无法录制语音"}
        </span>
      </div>
      <div className="flex shrink-0 items-center gap-1.5">
        {missingAx && (
          <Button
            size="sm"
            variant="brand"
            disabled={busy === "accessibility"}
            onClick={() => void handleRequest("accessibility")}
            className="h-7 px-2.5 text-[11.5px]"
          >
            {busy === "accessibility" ? "正在打开…" : "开启辅助功能"}
          </Button>
        )}
        {missingMic && (
          <Button
            size="sm"
            variant={missingAx ? "outline" : "brand"}
            disabled={busy === "microphone"}
            onClick={() => void handleRequest("microphone")}
            className="h-7 px-2.5 text-[11.5px]"
          >
            <Microphone size={13} />
            {busy === "microphone" ? "请求中…" : "允许麦克风"}
          </Button>
        )}
      </div>
    </div>
  );
}

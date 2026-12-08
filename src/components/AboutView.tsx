import * as React from "react";
import { ArrowsClockwise, Info, ListBullets } from "@phosphor-icons/react";
import { BrandMark } from "@/components/BrandMark";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Switch } from "@/components/ui/switch";
import type { AppConfig, Release, UpdateStatus } from "@/lib/types";
import {
  downloadSpeed,
  formatProgress,
  formatSpeed,
  notesSections,
  primaryAction,
  statusLine,
} from "@/lib/updateStatus";
import { cn } from "@/lib/utils";

interface AboutViewProps {
  config: AppConfig;
  status: UpdateStatus;
  releases: Release[];
  onSaveConfig: (config: AppConfig) => Promise<void> | void;
  onCheck: () => Promise<void> | void;
  onInstall: () => Promise<void> | void;
}

/** Download speed from the progress events, over a short sliding window. */
function useDownloadSpeed(status: UpdateStatus): number | null {
  const samples = React.useRef<{ t: number; bytes: number }[]>([]);
  const [speed, setSpeed] = React.useState<number | null>(null);
  const downloading = status.phase === "downloading";
  React.useEffect(() => {
    if (!downloading || status.downloaded === null) {
      samples.current = [];
      setSpeed(null);
      return;
    }
    const now = performance.now();
    samples.current = [...samples.current.filter((x) => now - x.t <= 4000), { t: now, bytes: status.downloaded }];
    setSpeed(downloadSpeed(samples.current));
  }, [downloading, status.downloaded]);
  return speed;
}

export function AboutView({ config, status, releases, onSaveConfig, onCheck, onInstall }: AboutViewProps) {
  const [busy, setBusy] = React.useState(false);
  const action = primaryAction(status);
  const downloading = status.phase === "downloading";
  const speed = useDownloadSpeed(status);
  const size = releases.find((r) => r.version === status.latest_version)?.payload.size ?? null;

  const run = async (fn: () => Promise<void> | void) => {
    setBusy(true);
    try {
      await fn();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mx-auto max-w-2xl space-y-6 pt-1">
      <section className="space-y-3">
        <div className="flex items-center gap-2">
          <Info size={16} className="text-ink-3" />
          <h2 className="text-sm font-semibold">关于</h2>
        </div>

        <Card className="divide-y divide-border/70 px-4">
          <div className="py-4">
            <div className="flex items-center justify-between gap-4">
              <div className="flex items-center gap-3">
                <BrandMark size={34} />
                <div>
                  <div className="text-sm font-semibold tracking-[-0.01em] text-ink">
                    NeatSay {status.current_version}
                  </div>
                  <div
                    className={cn(
                      "mt-0.5 text-xs",
                      status.phase === "error" ? "text-err" : status.phase === "idle" ? "text-ink-3" : "text-acc"
                    )}
                  >
                    {statusLine(status, size)}
                  </div>
                </div>
              </div>
              {downloading ? (
                <span className="font-mono text-xs tabular-nums text-ink-3">
                  {status.downloaded !== null && status.total ? formatProgress(status.downloaded, status.total) : ""}
                  {speed !== null ? ` · ${formatSpeed(speed)}` : ""}
                </span>
              ) : (
                <Button
                  variant={action === "install" || action === "restart" ? "brand" : "outline"}
                  size="sm"
                  disabled={busy || action === null}
                  onClick={() => run(action === "check" ? onCheck : onInstall)}
                >
                  {action === "restart" ? (
                    "重启并更新"
                  ) : action === "install" ? (
                    "立即更新"
                  ) : (
                    <span className="inline-flex items-center gap-1.5">
                      <ArrowsClockwise size={13} />
                      检查更新
                    </span>
                  )}
                </Button>
              )}
            </div>
            {downloading ? (
              <div className="mt-3.5 h-1 overflow-hidden rounded-full bg-mod-2">
                <div
                  className="h-full rounded-full bg-acc transition-[width] duration-300 ease-out"
                  style={{ width: `${Math.min(100, Math.max(0, status.progress ?? 0))}%` }}
                />
              </div>
            ) : null}
          </div>

          <div className="flex items-center justify-between gap-4 py-3.5">
            <div className="text-xs font-medium text-foreground">自动更新</div>
            <Switch
              checked={config.auto_update}
              onCheckedChange={(checked) => onSaveConfig({ ...config, auto_update: checked })}
              aria-label="自动更新"
            />
          </div>
        </Card>
      </section>

      {releases.length > 0 ? (
        <section className="space-y-3">
          <div className="flex items-center gap-2">
            <ListBullets size={16} className="text-ink-3" />
            <h2 className="text-sm font-semibold">更新日志</h2>
          </div>

          <Card className="divide-y divide-border/70 px-4">
            {releases.map((r) => (
              <div key={r.version} className="space-y-2.5 py-4">
                <div className="flex items-baseline justify-between gap-3">
                  <span className="text-[13px] font-semibold text-ink">{r.version}</span>
                  <span className="text-[11px] tabular-nums text-ink-3">{r.date}</span>
                </div>
                {notesSections(r.notes).map((s) => (
                  <div key={s.title} className="space-y-1">
                    <div className="text-[11px] font-medium text-ink-3">{s.title}</div>
                    <ul className="space-y-1 text-xs leading-5 text-ink-2">
                      {s.items.map((item, i) => (
                        <li key={i} className="flex gap-2">
                          <span className="mt-2 h-1 w-1 shrink-0 rounded-full bg-ink-3" />
                          <span>{item}</span>
                        </li>
                      ))}
                    </ul>
                  </div>
                ))}
              </div>
            ))}
          </Card>
        </section>
      ) : null}
    </div>
  );
}

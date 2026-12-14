import * as React from "react";
import {
  ArrowUpRight,
  ArrowsClockwise,
  CaretRight,
  ChatsCircle,
  DiscordLogo,
  GithubLogo,
  Globe,
  ListBullets,
  Scales,
  X,
  type Icon,
} from "@phosphor-icons/react";
import { BrandMark } from "@/components/BrandMark";
import { Collapse, Swap } from "@/components/Swap";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Switch } from "@/components/ui/switch";
import { openUrl } from "@/lib/tauri";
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

const ABOUT_LINKS: { label: string; display: string; href: string; icon: Icon }[] = [
  { label: "官网", display: "neatsay.app", href: "https://neatsay.app", icon: Globe },
  { label: "GitHub", display: "BrackRat/NeatSay", href: "https://github.com/BrackRat/NeatSay", icon: GithubLogo },
  { label: "Discord", display: "discord.gg/9PUPQpCNf", href: "https://discord.gg/9PUPQpCNf", icon: DiscordLogo },
  { label: "QQ 群", display: "1140277330", href: "https://qm.qq.com/q/VDT4g4IZyO", icon: ChatsCircle },
  {
    label: "开源许可",
    display: "GPL-3.0-or-later",
    href: "https://github.com/BrackRat/NeatSay/blob/main/LICENSE",
    icon: Scales,
  },
];

interface AboutViewProps {
  config: AppConfig;
  status: UpdateStatus;
  releases: Release[];
  onSaveConfig: (config: AppConfig) => Promise<void> | void;
  onCheck: () => Promise<void> | void;
  onInstall: () => Promise<void> | void;
}

/** How long a finished bar stays full before the card moves on to "已下载". */
const FINISH_HOLD_MS = 650;

/**
 * The status the card shows: the live one, except that a download finishing
 * first fills the bar to 100% and holds there a beat, so completion is seen.
 */
function useShownStatus(status: UpdateStatus): UpdateStatus {
  const [shown, setShown] = React.useState(status);
  const shownPhase = React.useRef(status.phase);
  React.useLayoutEffect(() => {
    if (shownPhase.current === "downloading" && status.phase === "ready") {
      setShown((s) => ({ ...s, progress: 100, downloaded: s.total ?? s.downloaded }));
      const t = window.setTimeout(() => {
        shownPhase.current = status.phase;
        setShown(status);
      }, FINISH_HOLD_MS);
      return () => window.clearTimeout(t);
    }
    shownPhase.current = status.phase;
    setShown(status);
  }, [status]);
  return shown;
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

export function AboutView({ config, status: liveStatus, releases, onSaveConfig, onCheck, onInstall }: AboutViewProps) {
  const [busy, setBusy] = React.useState(false);
  const [changelogOpen, setChangelogOpen] = React.useState(false);
  const status = useShownStatus(liveStatus);
  const action = primaryAction(status);
  const downloading = status.phase === "downloading";
  const speed = useDownloadSpeed(status);
  const size = releases.find((r) => r.version === status.latest_version)?.payload.size ?? null;
  // Keep the last bar while it folds away.
  const lastProgress = React.useRef(0);
  if (downloading) lastProgress.current = status.progress ?? 0;

  const run = async (fn: () => Promise<void> | void) => {
    setBusy(true);
    try {
      await fn();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mx-auto max-w-2xl space-y-5 pb-6 pt-1">
      <Card className="flex flex-col items-center px-6 py-7 text-center">
        <BrandMark size={56} />
        <h1 className="mt-3 text-lg font-semibold tracking-[-0.02em] text-ink">NeatSay</h1>
        <div className="mt-1 font-mono text-xs tabular-nums text-ink-3">
          版本 {status.current_version}
        </div>
      </Card>

      <section className="space-y-2">
        <h2 className="px-1 text-xs font-medium text-ink-3">更新</h2>
        <Card className="divide-y divide-border/70 px-4">
          <div className="flex items-center justify-between gap-4 py-3.5">
            <div className="text-[13px] font-medium text-ink">自动更新</div>
            <Switch
              checked={config.auto_update}
              onCheckedChange={(checked) => onSaveConfig({ ...config, auto_update: checked })}
              aria-label="自动更新"
            />
          </div>

          <div className="py-3.5">
            <div className="flex items-center justify-between gap-4">
              <div className="min-w-0">
                <div className="text-[13px] font-medium text-ink">软件更新</div>
                <div
                  className={cn(
                    "mt-0.5 text-xs",
                    status.phase === "error" ? "text-err" : status.phase === "idle" ? "text-ink-3" : "text-acc"
                  )}
                >
                  <Swap swapKey={status.phase}>{statusLine(status, size)}</Swap>
                </div>
              </div>
              <Swap swapKey={downloading ? "progress" : `action-${action}`} pop={!downloading} align="end">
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
              </Swap>
            </div>
            <Collapse open={downloading}>
              <div className="pt-3.5">
                <div className="h-1 overflow-hidden rounded-full bg-mod-2">
                  <div
                    className="h-full rounded-full bg-acc transition-[width] duration-300 ease-out"
                    style={{ width: `${Math.min(100, Math.max(0, lastProgress.current))}%` }}
                  />
                </div>
              </div>
            </Collapse>
          </div>
        </Card>
      </section>

      <section className="space-y-2">
        <h2 className="px-1 text-xs font-medium text-ink-3">链接</h2>
        <Card className="divide-y divide-border/70 px-4">
          {releases.length > 0 ? (
            <div className="flex items-center justify-between gap-4 py-2.5">
              <span className="inline-flex items-center gap-2.5 text-[13px] font-medium text-ink">
                <ListBullets size={16} aria-hidden="true" className="shrink-0 text-ink-3" />
                更新日志
              </span>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setChangelogOpen(true)}
                className="-mr-2 gap-1 font-normal text-ink-3 hover:text-ink"
              >
                查看
                <CaretRight size={13} />
              </Button>
            </div>
          ) : null}

          {ABOUT_LINKS.map((link) => {
            const LinkIcon = link.icon;
            return (
              <div key={link.label} className="flex items-center justify-between gap-4 py-2.5">
                <span className="inline-flex items-center gap-2.5 text-[13px] font-medium text-ink">
                  <LinkIcon size={16} aria-hidden="true" className="shrink-0 text-ink-3" />
                  {link.label}
                </span>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => void openUrl(link.href)}
                  className="-mr-2 gap-1 font-mono font-normal text-ink-3 hover:text-ink"
                >
                  {link.display}
                  <ArrowUpRight size={13} />
                </Button>
              </div>
            );
          })}
        </Card>
      </section>

      <footer className="pt-1 text-center text-[11px] text-ink-3">
        © 2026 BrackRat
      </footer>

      {releases.length > 0 ? (
        <ChangelogDialog
          open={changelogOpen}
          releases={releases}
          onClose={() => setChangelogOpen(false)}
        />
      ) : null}
    </div>
  );
}

function ChangelogDialog({
  open,
  releases,
  onClose,
}: {
  open: boolean;
  releases: Release[];
  onClose: () => void;
}) {
  const dialogRef = React.useRef<HTMLDialogElement>(null);
  const pressedOutsideRef = React.useRef(false);

  React.useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.setAttribute("autofocus", "");
      dialog.showModal();
    }
    if (!open && dialog.open) dialog.close();
  }, [open]);

  // Fallback for engines without native <dialog closedby="any">.
  const isOutside = (e: React.PointerEvent<HTMLDialogElement>, dialog: HTMLDialogElement) => {
    const r = dialog.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  };

  return (
    <dialog
      ref={dialogRef}
      closedby="any"
      aria-labelledby="changelog-dialog-title"
      onClose={onClose}
      onPointerDown={(e) => {
        if ("closedBy" in HTMLDialogElement.prototype) return;
        pressedOutsideRef.current = isOutside(e, e.currentTarget);
      }}
      onPointerUp={(e) => {
        if ("closedBy" in HTMLDialogElement.prototype) return;
        if (pressedOutsideRef.current && isOutside(e, e.currentTarget)) e.currentTarget.close();
        pressedOutsideRef.current = false;
      }}
      className="ns-dialog m-auto hidden w-[min(480px,calc(100vw-2rem))] max-h-[calc(100vh-3rem)] flex-col overflow-hidden rounded-2xl border border-line-2/90 bg-mod text-ink shadow-[0_24px_60px_-16px_rgba(0,0,0,0.35)] dark:shadow-[0_28px_70px_-16px_rgba(0,0,0,0.85)] outline-none open:flex"
    >
      <div className="flex items-center justify-between gap-3 border-b border-line px-4 py-3">
        <div className="flex items-center gap-2.5">
          <span className="inline-flex h-7 w-7 items-center justify-center rounded-lg border border-line bg-mod-2 text-ink-2">
            <ListBullets size={15} />
          </span>
          <h1 id="changelog-dialog-title" className="text-sm font-semibold tracking-[-0.01em] text-ink">
            更新日志
          </h1>
        </div>
        <button
          type="button"
          onClick={() => dialogRef.current?.close()}
          aria-label="关闭"
          className="inline-flex h-7 w-7 cursor-default items-center justify-center rounded-md text-ink-3 transition-colors hover:bg-mod-2 hover:text-ink"
        >
          <X size={14} />
        </button>
      </div>

      <div className="min-h-0 flex-1 divide-y divide-border/70 overflow-y-auto px-4">
        {releases.map((r) => (
          <div key={r.version} className="space-y-2.5 py-4">
            <div className="flex items-baseline justify-between gap-3">
              <span className="font-mono text-[13px] font-semibold tabular-nums text-ink">
                v{r.version}
              </span>
              <span className="font-mono text-[11px] tabular-nums text-ink-3">{r.date}</span>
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
      </div>
    </dialog>
  );
}

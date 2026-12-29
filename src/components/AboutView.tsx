import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowUpRight,
  ArrowsClockwise,
  CaretRight,
  ChatsCircle,
  DiscordLogo,
  GithubLogo,
  Globe,
  Heart,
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
import { SimpleTooltip } from "@/components/ui/tooltip";
import {
  SPONSORS_FALLBACK_URL,
  fetchSponsorsData,
  loadCachedSponsors,
  type ContributorEntry,
  type SponsorEntry,
  type SponsorsData,
} from "@/lib/sponsors";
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
    label: "许可证",
    display: "MITNC-1.0",
    href: "https://github.com/BrackRat/NeatSay/blob/main/LICENSE",
    icon: Scales,
  },
];

interface AboutViewProps {
  active?: boolean;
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

export function AboutView({ active = true, config, status: liveStatus, releases, onSaveConfig, onCheck, onInstall }: AboutViewProps) {
  const [busy, setBusy] = React.useState(false);
  const [changelogOpen, setChangelogOpen] = React.useState(false);
  const [sponsorOpen, setSponsorOpen] = React.useState(false);
  const [sponsorsData, setSponsorsData] = React.useState<SponsorsData | null>(() => loadCachedSponsors());
  const [sponsorsLoading, setSponsorsLoading] = React.useState(() => sponsorsData === null);
  const sponsorsInFlight = React.useRef(false);
  const mountedRef = React.useRef(true);

  React.useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const reloadSponsors = React.useCallback(async () => {
    if (sponsorsInFlight.current) return;
    sponsorsInFlight.current = true;
    setSponsorsLoading(true);
    try {
      const data = await fetchSponsorsData();
      if (mountedRef.current && data) setSponsorsData(data);
    } finally {
      sponsorsInFlight.current = false;
      if (mountedRef.current) setSponsorsLoading(false);
    }
  }, []);

  React.useEffect(() => {
    void reloadSponsors();
  }, [reloadSponsors]);

  // Retry automatically when returning to About, opening the sponsor dialog, or regaining network.
  React.useEffect(() => {
    if (!sponsorsData && (active || sponsorOpen)) {
      void reloadSponsors();
    }
  }, [active, sponsorOpen, sponsorsData, reloadSponsors]);

  React.useEffect(() => {
    if (sponsorsData) return;
    const onOnline = () => void reloadSponsors();
    window.addEventListener("online", onOnline);
    return () => window.removeEventListener("online", onOnline);
  }, [sponsorsData, reloadSponsors]);
  const status = useShownStatus(liveStatus);
  const action = primaryAction(status);
  const downloading = status.phase === "downloading";
  const speed = useDownloadSpeed(status);
  const size = releases.find((r) => r.version === status.latest_version)?.payload.size ?? null;
  // Keep the last bar while it folds away.
  const lastProgress = React.useRef(0);
  if (downloading) lastProgress.current = status.progress ?? 0;

  React.useEffect(() => {
    if (!sponsorsData) return;
    for (const m of sponsorsData.methods) {
      if (m.type === "qr") {
        const pre = new Image();
        pre.src = m.image;
      }
    }
  }, [sponsorsData]);

  const hasCommunityContent = Boolean(
    sponsorsData && (sponsorsData.sponsors.length > 0 || sponsorsData.contributors.length > 0)
  );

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

          <div className="flex items-center justify-between gap-4 py-2.5">
            <span className="inline-flex items-center gap-2.5 text-[13px] font-medium text-ink">
              <Heart size={16} aria-hidden="true" className="shrink-0 text-acc" />
              赞赏支持
            </span>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => setSponsorOpen(true)}
              className="-mr-2 gap-1 font-normal text-ink-3 hover:text-ink"
            >
              请作者喝杯咖啡
              <CaretRight size={13} />
            </Button>
          </div>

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

      <AnimatePresence mode="wait" initial={false}>
        {sponsorsLoading && !sponsorsData ? (
          <motion.section
            key="sponsors-skeleton"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.18, ease: [0.2, 0, 0, 1] }}
            className="space-y-2"
            aria-busy="true"
            aria-label="正在加载致谢名单"
          >
            <h2 className="px-1 text-xs font-medium text-ink-3">致谢赞助者</h2>
            <Card className="divide-y divide-border/70 px-4">
              <div className="flex items-start gap-3 py-3">
                <div className="mt-0.5 h-8 w-8 shrink-0 animate-pulse rounded-full bg-mod-2" />
                <div className="min-w-0 flex-1 space-y-2 py-0.5">
                  <div className="flex items-center justify-between gap-3">
                    <div className="h-3.5 w-24 animate-pulse rounded bg-mod-2" />
                    <div className="h-3 w-16 animate-pulse rounded bg-mod-2" />
                  </div>
                  <div className="h-3 w-3/4 animate-pulse rounded bg-mod-2/80" />
                </div>
              </div>
              <div className="flex items-center gap-3 py-3">
                <div className="h-8 w-8 shrink-0 animate-pulse rounded-full bg-mod-2" />
                <div className="flex min-w-0 flex-1 items-center justify-between gap-3">
                  <div className="h-3.5 w-20 animate-pulse rounded bg-mod-2" />
                  <div className="h-3 w-16 animate-pulse rounded bg-mod-2" />
                </div>
              </div>
            </Card>
          </motion.section>
        ) : hasCommunityContent && sponsorsData ? (
          <motion.div
            key="sponsors-loaded"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.24, ease: [0.2, 0, 0, 1] }}
            className="space-y-5"
          >
            {sponsorsData.sponsors.length > 0 ? (
              <section className="space-y-2">
                <div className="flex items-center justify-between px-1">
                  <h2 className="text-xs font-medium text-ink-3">致谢赞助者</h2>
                  <span className="font-mono text-[11px] tabular-nums text-ink-3">
                    {sponsorsData.sponsors.length}
                  </span>
                </div>
                <Card className="divide-y divide-border/70 px-4">
                  {sponsorsData.sponsors.map((sponsor, idx) => (
                    <SponsorRow key={`${sponsor.name}-${sponsor.date ?? idx}`} sponsor={sponsor} />
                  ))}
                </Card>
              </section>
            ) : null}

            {sponsorsData.contributors.length > 0 ? (
              <section className="space-y-2">
                <div className="flex items-center justify-between px-1">
                  <h2 className="text-xs font-medium text-ink-3">社区贡献者</h2>
                  <span className="font-mono text-[11px] tabular-nums text-ink-3">
                    {sponsorsData.contributors.length}
                  </span>
                </div>
                <Card className="p-3.5">
                  <div className="flex flex-wrap items-center gap-2.5">
                    {sponsorsData.contributors.map((contributor) => (
                      <ContributorAvatar key={contributor.github} contributor={contributor} />
                    ))}
                  </div>
                </Card>
              </section>
            ) : null}
          </motion.div>
        ) : null}
      </AnimatePresence>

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

      <SponsorDialog
        open={sponsorOpen}
        data={sponsorsData}
        loading={sponsorsLoading}
        onRetry={() => void reloadSponsors()}
        onClose={() => setSponsorOpen(false)}
      />
    </div>
  );
}

/** Renders an image with a pulsing placeholder underneath and a smooth blur-up fade on load. */
function ProgressiveImage({
  src,
  alt,
  width,
  height,
  className,
  imgClassName,
  fallback,
}: {
  src?: string;
  alt: string;
  width?: number;
  height?: number;
  className?: string;
  imgClassName?: string;
  fallback?: React.ReactNode;
}) {
  const imgRef = React.useRef<HTMLImageElement>(null);
  const [loaded, setLoaded] = React.useState(false);
  const [failed, setFailed] = React.useState(false);

  React.useLayoutEffect(() => {
    setFailed(false);
    const el = imgRef.current;
    setLoaded(Boolean(src && el?.complete && el.naturalWidth > 0));
  }, [src]);

  if (!src || failed) {
    return <span className={className}>{fallback}</span>;
  }

  return (
    <span className={cn("relative block overflow-hidden", className)}>
      <span
        aria-hidden="true"
        className={cn(
          "pointer-events-none absolute inset-0 bg-mod-2 transition-opacity duration-300 ease-out",
          loaded ? "opacity-0" : "animate-pulse opacity-100"
        )}
      />
      <img
        ref={imgRef}
        src={src}
        alt={alt}
        width={width}
        height={height}
        loading="lazy"
        decoding="async"
        onLoad={() => setLoaded(true)}
        onError={() => setFailed(true)}
        className={cn(
          "relative h-full w-full transition-[opacity,filter,transform] duration-300 ease-out",
          loaded ? "scale-100 opacity-100 blur-0" : "scale-[1.04] opacity-0 blur-[4px]",
          imgClassName
        )}
      />
    </span>
  );
}

function SponsorRow({ sponsor }: { sponsor: SponsorEntry }) {
  const initial = Array.from(sponsor.name.trim())[0]?.toUpperCase() ?? "?";

  return (
    <div className={cn("flex gap-3 py-3", sponsor.note ? "items-start" : "items-center")}>
      <ProgressiveImage
        src={sponsor.avatar}
        alt={sponsor.name}
        width={32}
        height={32}
        className={cn(
          "flex h-8 w-8 shrink-0 items-center justify-center rounded-full border border-line bg-acc/10 text-xs font-semibold text-acc",
          sponsor.note && "mt-0.5"
        )}
        imgClassName="object-cover"
        fallback={initial}
      />
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline justify-between gap-3">
          <span className="truncate text-[13px] font-medium text-ink">{sponsor.name}</span>
          {sponsor.date ? (
            <span className="shrink-0 font-mono text-[11px] tabular-nums text-ink-3">
              {sponsor.date}
            </span>
          ) : null}
        </div>
        {sponsor.note ? (
          <p className="mt-1 text-xs leading-5 text-ink-2">{sponsor.note}</p>
        ) : null}
      </div>
    </div>
  );
}

function ContributorAvatar({ contributor }: { contributor: ContributorEntry }) {
  const initial = Array.from(contributor.name.trim())[0]?.toUpperCase() ?? "?";
  const label = contributor.note ? `@${contributor.github} · ${contributor.note}` : `@${contributor.github}`;

  return (
    <SimpleTooltip content={label}>
      <button
        type="button"
        onClick={() => void openUrl(contributor.url)}
        aria-label={label}
        className="inline-flex h-9 w-9 cursor-default items-center justify-center overflow-hidden rounded-full border border-line bg-mod-2 transition-colors hover:border-acc/60"
      >
        <ProgressiveImage
          src={contributor.avatar}
          alt={contributor.name}
          width={36}
          height={36}
          className="flex h-full w-full items-center justify-center rounded-full text-xs font-semibold text-ink-2"
          imgClassName="object-cover"
          fallback={initial}
        />
      </button>
    </SimpleTooltip>
  );
}

function SponsorDialog({
  open,
  data,
  loading,
  onRetry,
  onClose,
}: {
  open: boolean;
  data: SponsorsData | null;
  loading: boolean;
  onRetry: () => void;
  onClose: () => void;
}) {
  const dialogRef = React.useRef<HTMLDialogElement>(null);
  const pressedOutsideRef = React.useRef(false);
  const qrMethods = React.useMemo(
    () => (data?.methods ?? []).filter((m): m is Extract<typeof m, { type: "qr" }> => m.type === "qr"),
    [data]
  );
  const linkMethods = React.useMemo(
    () => (data?.methods ?? []).filter((m): m is Extract<typeof m, { type: "link" }> => m.type === "link"),
    [data]
  );
  const [activeQrId, setActiveQrId] = React.useState<string | null>(null);
  const activeQr = qrMethods.find((m) => m.id === activeQrId) ?? qrMethods[0] ?? null;

  React.useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.setAttribute("autofocus", "");
      dialog.showModal();
    }
    if (!open && dialog.open) dialog.close();
  }, [open]);

  const isOutside = (e: React.PointerEvent<HTMLDialogElement>, dialog: HTMLDialogElement) => {
    const r = dialog.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  };

  return (
    <dialog
      ref={dialogRef}
      closedby="any"
      aria-labelledby="sponsor-dialog-title"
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
      className="ns-dialog m-auto hidden w-[min(360px,calc(100vw-2rem))] max-h-[calc(100vh-3rem)] flex-col overflow-hidden rounded-2xl border border-line-2/90 bg-mod text-ink shadow-[0_24px_60px_-16px_rgba(0,0,0,0.35)] dark:shadow-[0_28px_70px_-16px_rgba(0,0,0,0.85)] outline-none open:flex"
    >
      <div className="flex items-center justify-between gap-3 border-b border-line px-4 py-3">
        <div className="flex items-center gap-2.5">
          <span className="inline-flex h-7 w-7 items-center justify-center rounded-lg border border-line bg-acc/10 text-acc">
            <Heart size={15} />
          </span>
          <h1 id="sponsor-dialog-title" className="text-sm font-semibold tracking-[-0.01em] text-ink">
            赞赏支持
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

      <div className="min-h-0 flex-1 space-y-3.5 overflow-y-auto p-4">
        <p className="text-xs leading-5 text-ink-2">
          {data?.description ?? "NeatSay 完全开源免费。如果它帮你省下了不少打字时间，欢迎请作者喝杯咖啡。"}
        </p>

        <AnimatePresence mode="wait" initial={false}>
          {loading && !data ? (
            <motion.div
              key="dialog-loading"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.16, ease: [0.2, 0, 0, 1] }}
              className="space-y-3"
              aria-busy="true"
              aria-label="正在加载赞赏方式"
            >
              <div className="aspect-square w-full animate-pulse rounded-xl border border-line bg-mod-2/70" />
              <div className="space-y-1.5">
                <div className="h-3 w-5/6 animate-pulse rounded bg-mod-2/80" />
                <div className="h-3 w-2/3 animate-pulse rounded bg-mod-2/60" />
              </div>
            </motion.div>
          ) : activeQr || linkMethods.length > 0 ? (
            <motion.div
              key="dialog-content"
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.22, ease: [0.2, 0, 0, 1] }}
              className="space-y-3.5"
            >
              {qrMethods.length > 1 ? (
                <div className="flex gap-1 rounded-lg border border-line bg-mod-2 p-0.5" role="tablist">
                  {qrMethods.map((m) => {
                    const selected = activeQr?.id === m.id;
                    return (
                      <button
                        key={m.id}
                        type="button"
                        role="tab"
                        aria-selected={selected}
                        onClick={() => setActiveQrId(m.id)}
                        className={cn(
                          "flex-1 cursor-default rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                          selected ? "bg-mod text-ink shadow-xs" : "text-ink-3 hover:text-ink"
                        )}
                      >
                        {m.label}
                      </button>
                    );
                  })}
                </div>
              ) : null}

              {activeQr ? (
                <div className="space-y-2">
                  <ProgressiveImage
                    src={activeQr.image}
                    alt={activeQr.label}
                    className="aspect-square w-full rounded-xl border border-line bg-white"
                    imgClassName="object-contain"
                  />
                  {activeQr.hint ? <p className="text-center text-[11px] text-ink-3">{activeQr.hint}</p> : null}
                </div>
              ) : null}

              {linkMethods.length > 0 ? (
                <div className="space-y-1.5">
                  {linkMethods.map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() => void openUrl(m.url)}
                      className="flex w-full cursor-default items-center justify-between rounded-xl border border-line bg-mod-2/60 px-3 py-2 text-left text-xs font-medium text-ink transition-colors hover:border-line-2 hover:bg-mod-2"
                    >
                      <span>{m.label}</span>
                      <span className="inline-flex items-center gap-1 font-mono text-[11px] text-ink-3">
                        {m.display ?? ""}
                        <ArrowUpRight size={12} />
                      </span>
                    </button>
                  ))}
                </div>
              ) : null}

              {data?.noteHint ? (
                <p className="text-[11px] leading-4 text-ink-3">{data.noteHint}</p>
              ) : null}
            </motion.div>
          ) : (
            <motion.div
              key="dialog-fallback"
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.2, ease: [0.2, 0, 0, 1] }}
              className="flex items-center gap-2"
            >
              <Button
                variant="outline"
                size="sm"
                onClick={onRetry}
                className="gap-1.5"
              >
                <ArrowsClockwise size={13} />
                重试
              </Button>
              <Button
                variant="outline"
                size="sm"
                onClick={() => void openUrl(SPONSORS_FALLBACK_URL)}
                className="flex-1 gap-1.5"
              >
                前往官网赞赏
                <ArrowUpRight size={13} />
              </Button>
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </dialog>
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

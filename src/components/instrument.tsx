/**
 * Instrument parts from the art bible: modules (tiles), mono readouts,
 * formula lines, and the four readout graphics (bars, level grid, gauge,
 * odometer). Every graphic shows the trend; the exact value is always text (C5).
 */
import * as React from "react";
import katex from "katex";
import { useOdometer } from "@/lib/countUp";
import { rollColumns } from "@/lib/rollingDigits";
import { cn } from "@/lib/utils";

/* ---------------- Numbers ---------------- */

/** Thousands-grouped, never zero-padded. */
export function fmt(n: number): string {
  return Math.round(n).toLocaleString("en-US");
}

/** Escape thousands separators for TeX math mode so commas don't add list spacing. */
export function texNum(n: number): string {
  return fmt(n).replace(/,/g, "{,}");
}

/* ---------------- Module ---------------- */

export function Tile({
  label,
  aside,
  accent,
  className,
  children,
  ...rest
}: {
  label?: React.ReactNode;
  aside?: React.ReactNode;
  accent?: boolean;
  className?: string;
  children?: React.ReactNode;
} & React.HTMLAttributes<HTMLDivElement>) {
  return (
    <section
      className={cn(
        "relative flex min-w-0 flex-col overflow-hidden rounded-xl p-4",
        accent
          ? "border border-black/10 bg-acc text-on-acc shadow-[0_2px_10px_-3px_color-mix(in_srgb,var(--acc)_38%,transparent),inset_0_1px_0_rgba(255,255,255,0.22)]"
          : "border border-line/90 bg-mod text-ink shadow-[0_1px_2px_rgba(0,0,0,0.04),inset_0_1px_0_rgba(255,255,255,0.45)] dark:shadow-[0_1px_3px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(255,255,255,0.03)]",
        className
      )}
      data-accent={accent ? "" : undefined}
      {...rest}
    >
      {label || aside ? (
        <header
          className={cn(
            "flex min-h-4 items-center gap-2 text-xs font-medium leading-4",
            accent ? "text-on-acc" : "text-ink-2"
          )}
        >
          {label ? <span className="shrink-0 whitespace-nowrap">{label}</span> : null}
          {aside ? <span className="ml-auto flex min-w-0 items-center">{aside}</span> : null}
        </header>
      ) : null}
      {children}
    </section>
  );
}

/* ---------------- Readout ---------------- */

export function Readout({
  value,
  unit,
  size = "md",
  className,
  children,
}: {
  value?: React.ReactNode;
  unit?: string;
  size?: "s" | "md" | "xl";
  className?: string;
  children?: React.ReactNode;
}) {
  return (
    <div className={cn("rd", size === "xl" && "rd-xl", size === "s" && "rd-s", className)}>
      {children ?? value}
      {unit ? <span className="u">{unit}</span> : null}
    </div>
  );
}

/* ---------------- Formula ---------------- */

/** KaTeX inline formula rendered synchronously with zero layout flash. */
export function MathTex({ tex, className }: { tex: string; className?: string }) {
  const html = React.useMemo(
    () => katex.renderToString(tex, { throwOnError: false, strict: false }),
    [tex]
  );
  return <span className={cn("ns-math", className)} dangerouslySetInnerHTML={{ __html: html }} />;
}

/** Formula line. Children: <S>Δ</S><W>今日</W><Op>▸</Op><R>+168</R><W>字</W>. */
export function Fx({ className, children }: { className?: string; children: React.ReactNode }) {
  return <div className={cn("fx", className)}>{children}</div>;
}
export const S = ({ children }: { children: React.ReactNode }) => <span className="s">{children}</span>;
export const W = ({ children }: { children: React.ReactNode }) => <span className="w">{children}</span>;
export const R = ({ children }: { children: React.ReactNode }) => <span className="r">{children}</span>;
export const Op = ({ children }: { children: React.ReactNode }) => <span className="op">{children}</span>;
/** Gap between two formulas on one line (no divider). */
export const FxGap = () => <span className="w-1.5" />;

/* ---------------- Odometer ---------------- */

/**
 * Compute forward-rolling digit strip from prev to next.
 * Ascending (e.g. 2->5) rolls through intermediate digits; wrap-around
 * (e.g. 9->0 or 5->0) rolls 1 step directly from prev to next instead of rewinding.
 */
export function buildDigitStrip(prev: string, next: string): string[] {
  if (prev === next || !/^\d$/.test(prev) || !/^\d$/.test(next)) return [next];
  const p = Number(prev);
  const n = Number(next);
  if (n > p) {
    const out: string[] = [];
    for (let d = p; d <= n; d++) out.push(String(d));
    return out;
  }
  return [prev, next];
}

function OdoDigit({ digit }: { digit: string }) {
  const [strip, setStrip] = React.useState<string[]>(() => [digit]);
  const prevRef = React.useRef(digit);
  const trackRef = React.useRef<HTMLElement>(null);

  React.useLayoutEffect(() => {
    if (digit === prevRef.current) return;
    const prev = prevRef.current;
    prevRef.current = digit;
    const reduced =
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    setStrip(reduced ? [digit] : buildDigitStrip(prev, digit));
  }, [digit]);

  React.useLayoutEffect(() => {
    const el = trackRef.current;
    if (!el) return;
    if (strip.length <= 1) {
      el.style.transition = "none";
      el.style.transform = "translateY(0)";
      return;
    }
    const steps = strip.length - 1;
    const dur = steps === 1 ? 360 : 540;
    el.style.transition = "none";
    el.style.transform = "translateY(0)";
    void el.offsetHeight;
    el.style.transition = `transform ${dur}ms var(--ease-out-quint)`;
    el.style.transform = `translateY(calc(-${steps} * var(--odo-h, 16px)))`;
    const timer = window.setTimeout(() => {
      setStrip((cur) => (cur.length > 1 ? [prevRef.current] : cur));
    }, dur + 80);
    return () => window.clearTimeout(timer);
  }, [strip]);

  return (
    <span className="d" aria-hidden="true">
      <i
        ref={trackRef}
        onTransitionEnd={(e) => {
          if (e.propertyName === "transform" && strip.length > 1) {
            setStrip([prevRef.current]);
          }
        }}
      >
        {strip.map((d, idx) => (
          <b key={`${idx}-${d}`}>{d}</b>
        ))}
      </i>
    </span>
  );
}

/** Rolls each digit to its value; only the digits that change move. */
export function Odometer({ text, className }: { text: string; className?: string }) {
  const chars = text.split("");
  return (
    <span className={cn("odo", className)} aria-label={text}>
      {chars.map((ch, i) => {
        const key = chars.length - 1 - i;
        return /\d/.test(ch) ? (
          <OdoDigit key={key} digit={ch} />
        ) : (
          <span key={key} className="sep" aria-hidden="true">
            {ch}
          </span>
        );
      })}
    </span>
  );
}

/**
 * A counter on mechanical wheels: it counts through every value to the new one
 * and each digit rolls as its figure changes, carries included, so the number
 * only gains or loses a digit when the count crosses that place. Fast wheels blur.
 */
export function RollingNumber({
  value,
  decimals = 0,
  className,
}: {
  value: number;
  decimals?: number;
  className?: string;
}) {
  const turns = useOdometer(value, decimals);
  const prevRef = React.useRef(turns);
  const prev = prevRef.current;
  React.useEffect(() => {
    prevRef.current = turns;
  });
  const cols = rollColumns(turns, decimals);
  const label = decimals > 0 ? value.toFixed(decimals) : fmt(value);
  const grow = (on: number): React.CSSProperties | undefined =>
    on >= 1 ? undefined : { width: `${on}ch`, opacity: on };

  return (
    <span className={cn("odo odo-roll", className)} aria-label={label}>
      {cols.map((c) => {
        if (c.kind === "sep") {
          return c.on > 0 ? (
            <span key={c.key} className="sep" aria-hidden="true" style={grow(c.on)}>
              {c.ch}
            </span>
          ) : null;
        }
        if (c.on <= 0) return null;
        // A settled wheel is a plain glyph: no strip offset or compositing layer to blur it
        // or nudge it off the baseline shared with its neighbours.
        if (Number.isInteger(c.pos)) {
          return (
            <span key={`d${c.place}`} className="d" aria-hidden="true" style={grow(c.on)}>
              <i>
                <b>{c.pos % 10}</b>
              </i>
            </span>
          );
        }
        // Digits per frame: a wheel spinning past several figures blurs; a stepping one stays sharp.
        const speed = Math.abs((turns[c.place] ?? 0) - (prev[c.place] ?? 0));
        const blur = Math.min(1, Math.max(0, speed - 0.5) * 0.4);
        return (
          <span key={`d${c.place}`} className="d" aria-hidden="true" style={grow(c.on)}>
            <i
              className="spin"
              style={{
                transform: `translateY(${(-c.pos / 11) * 100}%)`,
                filter: blur > 0.05 ? `blur(${blur.toFixed(2)}px)` : undefined,
              }}
            >
              {ROLL_CELLS.map((d, idx) => (
                <b key={idx}>{d}</b>
              ))}
            </i>
          </span>
        );
      })}
    </span>
  );
}

const ROLL_CELLS = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];

/* ---------------- Graphics ---------------- */

function useWidth<T extends HTMLElement>(): [React.RefObject<T | null>, number] {
  const ref = React.useRef<T>(null);
  const [w, setW] = React.useState(0);
  React.useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setW(el.clientWidth));
    ro.observe(el);
    setW(el.clientWidth);
    return () => ro.disconnect();
  }, []);
  return [ref, w];
}

/** Solid bars, evenly spaced, one highlighted in orange. Grows in from the baseline. */
export function Bars({
  data,
  highlight,
  height,
  labels = false,
  gapRatio = 0.4,
  hovered,
  onHover,
  className,
}: {
  data: number[];
  highlight?: number | null;
  height: number;
  labels?: boolean;
  gapRatio?: number;
  hovered?: number | null;
  onHover?: (i: number | null) => void;
  className?: string;
}) {
  const [ref, W] = useWidth<HTMLDivElement>();
  const [grown, setGrown] = React.useState(false);
  React.useEffect(() => {
    const id = requestAnimationFrame(() => requestAnimationFrame(() => setGrown(true)));
    return () => cancelAnimationFrame(id);
  }, []);
  const top = labels ? 16 : 0;
  const max = Math.max(1, ...data);
  const slot = W / Math.max(1, data.length);
  const bw = Math.max(2, Math.round(slot * (1 - gapRatio)));
  return (
    <div ref={ref} className={cn("w-full", className)} style={{ height }} onMouseLeave={() => onHover?.(null)}>
      {W > 0 ? (
        <svg width={W} height={height} className="block overflow-visible">
          {data.map((d, i) => {
            const x = Math.round(i * slot + (slot - bw) / 2);
            const h = d > 0 ? Math.max(2, Math.round((d / max) * (height - top))) : 1;
            const hot = i === highlight;
            const isHovered = hovered === i;
            return (
              <g key={i} onMouseEnter={() => onHover?.(i)}>
                <rect x={i * slot} y={0} width={slot} height={height} fill="transparent" />
                <rect
                  x={Math.max(0, x - 3)}
                  y={0}
                  width={bw + 6}
                  height={height}
                  rx={3}
                  fill="var(--mod-2)"
                  opacity={isHovered ? 0.85 : 0}
                  style={{ transition: "opacity .15s" }}
                />
                {/* y/height as CSS so later value changes glide instead of jumping. */}
                <rect
                  x={x}
                  width={bw}
                  fill={d > 0 ? (hot ? "var(--acc)" : "var(--ink)") : "var(--line-2)"}
                  style={{
                    y: height - h,
                    height: h,
                    transformBox: "fill-box",
                    transformOrigin: "bottom",
                    transform: grown ? undefined : "scaleY(0)",
                    transition: `transform .5s cubic-bezier(.2,0,0,1) ${i * 30}ms, y .7s cubic-bezier(.2,0,0,1), height .7s cubic-bezier(.2,0,0,1), fill .3s`,
                  }}
                />
                {labels && d > 0 ? (
                  <text
                    x={x + bw / 2}
                    y={0}
                    textAnchor="middle"
                    fontFamily="var(--font-mono)"
                    fontSize="10"
                    fontWeight="500"
                    fill={hot ? "var(--acc)" : isHovered ? "var(--ink)" : "var(--ink-3)"}
                    opacity={grown ? 1 : 0}
                    style={{
                      transform: `translateY(${height - h - 5}px)`,
                      transition: `opacity .3s ${200 + i * 30}ms, fill .15s, transform .7s cubic-bezier(.2,0,0,1)`,
                    }}
                  >
                    {fmt(d)}
                  </text>
                ) : null}
              </g>
            );
          })}
        </svg>
      ) : null}
    </div>
  );
}

/** Level grid cell colors: 0 = none … 4 = most. */
export const LEVEL_FILL = ["var(--mod-2)", "var(--l1)", "var(--l2)", "var(--l3)", "var(--l4)"] as const;

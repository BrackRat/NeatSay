import * as React from "react";
import type { DailyStat } from "./types.ts";

type Stats = Record<string, DailyStat>;

/** Pause after the dashboard is in view before new numbers roll in (the incoming amount shows meanwhile). */
const SETTLE_MS = 900;
/** How long the freshly grown deltas stay tinted. */
const FRESH_MS = 1800;
const STORAGE_KEY = "neatsay.dashboard.seen";

function loadSeen(): Stats | null {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    return raw ? (JSON.parse(raw) as Stats) : null;
  } catch {
    return null;
  }
}

function saveSeen(stats: Stats) {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(stats));
  } catch {
    /* per-viewer nicety only */
  }
}

function totalChars(stats: Stats): number {
  let n = 0;
  for (const s of Object.values(stats)) n += s.chars;
  return n;
}

// Survives tab switches (the dashboard remounts); localStorage covers app restarts.
let seen: Stats | null | undefined;

function inView(): boolean {
  return document.visibilityState === "visible" && document.hasFocus();
}

/**
 * The stats the dashboard should show: the last ones the user actually saw,
 * moved to the latest only once the window is in view and a short beat has passed,
 * so new dictations visibly land on the old figures instead of being there already.
 * `incoming` is the latest stats during that beat (null otherwise), so the amount about
 * to land can be shown; `fresh` is true for a moment after a commit that added characters.
 */
export function useSettledStats(latest: Stats): { stats: Stats; incoming: Stats | null; fresh: boolean } {
  const [shown, setShown] = React.useState<Stats>(() => {
    if (seen === undefined) seen = loadSeen();
    if (!seen) {
      seen = latest;
      saveSeen(latest);
    }
    return seen;
  });
  const [fresh, setFresh] = React.useState(false);
  const [incoming, setIncoming] = React.useState<Stats | null>(null);

  const pending = React.useMemo(
    () => shown !== latest && JSON.stringify(shown) !== JSON.stringify(latest),
    [shown, latest]
  );

  React.useEffect(() => {
    if (!pending) {
      setIncoming(null);
      if (shown !== latest) {
        seen = latest;
        setShown(latest);
      }
      return;
    }
    let timer: number | undefined;
    const commit = () => {
      const grew = totalChars(latest) > totalChars(shown);
      seen = latest;
      saveSeen(latest);
      setShown(latest);
      setIncoming(null);
      if (grew) setFresh(true);
    };
    const arm = () => {
      if (timer !== undefined || !inView()) return;
      timer = window.setTimeout(commit, SETTLE_MS);
      setIncoming(latest);
    };
    const disarm = () => {
      if (inView() || timer === undefined) return;
      window.clearTimeout(timer);
      timer = undefined;
      setIncoming(null);
    };
    const onChange = () => {
      arm();
      disarm();
    };
    arm();
    window.addEventListener("focus", onChange);
    window.addEventListener("blur", onChange);
    document.addEventListener("visibilitychange", onChange);
    return () => {
      if (timer !== undefined) window.clearTimeout(timer);
      window.removeEventListener("focus", onChange);
      window.removeEventListener("blur", onChange);
      document.removeEventListener("visibilitychange", onChange);
    };
  }, [pending, shown, latest]);

  React.useEffect(() => {
    if (!fresh) return;
    const t = window.setTimeout(() => setFresh(false), FRESH_MS);
    return () => window.clearTimeout(t);
  }, [fresh]);

  return { stats: shown, incoming, fresh };
}

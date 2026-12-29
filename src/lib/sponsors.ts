export type SponsorMethod =
  | {
      id: string;
      type: "qr";
      label: string;
      image: string;
      hint?: string;
    }
  | {
      id: string;
      type: "link";
      label: string;
      url: string;
      display?: string;
    };

export interface SponsorEntry {
  name: string;
  avatar?: string;
  note?: string;
  date?: string;
}

export interface ContributorEntry {
  github: string;
  name: string;
  avatar: string;
  url: string;
  note?: string;
}

export interface SponsorsData {
  description?: string;
  noteHint?: string;
  methods: SponsorMethod[];
  sponsors: SponsorEntry[];
  contributors: ContributorEntry[];
}

const GITHUB_LOGIN_RE = /^[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,37}[a-zA-Z0-9])?$/;

export function isValidGithubLogin(v: unknown): v is string {
  const s = asNonEmptyString(v);
  return Boolean(s && GITHUB_LOGIN_RE.test(s));
}

export const DEFAULT_SPONSORS_ORIGIN = "https://neatsay.app";
export const SPONSORS_FALLBACK_URL = "https://neatsay.app/#sponsors";
const CACHE_KEY = "neatsay:sponsors:v1";

function asNonEmptyString(v: unknown): string | undefined {
  if (typeof v !== "string") return undefined;
  const s = v.trim();
  return s.length > 0 ? s : undefined;
}

export function isSafeExternalUrl(url: unknown): url is string {
  const s = asNonEmptyString(url);
  if (!s) return false;
  try {
    return new URL(s).protocol === "https:";
  } catch {
    return false;
  }
}

/** Only allows first-party assets hosted on our own origin (relative `/...` paths). */
export function resolveSponsorAssetUrl(raw: unknown, origin = DEFAULT_SPONSORS_ORIGIN): string | undefined {
  const s = asNonEmptyString(raw);
  if (!s || !s.startsWith("/") || s.startsWith("//")) return undefined;
  try {
    const resolved = new URL(s, origin);
    if (resolved.origin !== new URL(origin).origin) return undefined;
    return resolved.toString();
  } catch {
    return undefined;
  }
}

export function parseSponsorsData(raw: unknown, origin = DEFAULT_SPONSORS_ORIGIN): SponsorsData | null {
  if (!raw || typeof raw !== "object") return null;
  const obj = raw as Record<string, unknown>;

  const methods: SponsorMethod[] = [];
  if (Array.isArray(obj.methods)) {
    for (const item of obj.methods) {
      if (!item || typeof item !== "object") continue;
      const m = item as Record<string, unknown>;
      const id = asNonEmptyString(m.id);
      const label = asNonEmptyString(m.label);
      if (!id || !label) continue;

      if (m.type === "qr") {
        const image = resolveSponsorAssetUrl(m.image, origin);
        if (!image) continue;
        methods.push({ id, type: "qr", label, image, hint: asNonEmptyString(m.hint) });
      } else if (m.type === "link") {
        if (!isSafeExternalUrl(m.url)) continue;
        methods.push({
          id,
          type: "link",
          label,
          url: m.url.trim(),
          display: asNonEmptyString(m.display),
        });
      }
    }
  }

  const sponsors: SponsorEntry[] = [];
  if (Array.isArray(obj.sponsors)) {
    for (const item of obj.sponsors) {
      if (!item || typeof item !== "object") continue;
      const s = item as Record<string, unknown>;
      const name = asNonEmptyString(s.name);
      if (!name) continue;
      sponsors.push({
        name,
        avatar: resolveSponsorAssetUrl(s.avatar, origin),
        note: asNonEmptyString(s.note),
        date: asNonEmptyString(s.date),
      });
    }
  }

  const contributors: ContributorEntry[] = [];
  if (Array.isArray(obj.contributors)) {
    for (const item of obj.contributors) {
      if (!item || typeof item !== "object") continue;
      const c = item as Record<string, unknown>;
      if (!isValidGithubLogin(c.github)) continue;
      const github = c.github.trim();
      const avatar =
        resolveSponsorAssetUrl(c.avatar, origin) ?? `https://github.com/${github}.png?size=96`;
      contributors.push({
        github,
        name: asNonEmptyString(c.name) ?? github,
        avatar,
        url: `https://github.com/${github}`,
        note: asNonEmptyString(c.note),
      });
    }
  }

  return {
    description: asNonEmptyString(obj.description),
    noteHint: asNonEmptyString(obj.noteHint),
    methods,
    sponsors,
    contributors,
  };
}

export function resolveSponsorsOrigin(): string {
  if (typeof window !== "undefined") {
    const param = new URLSearchParams(window.location.search).get("sponsors_origin");
    if (param) {
      try {
        const u = new URL(param);
        if (u.protocol === "https:" || u.hostname === "localhost" || u.hostname === "127.0.0.1") {
          return u.origin;
        }
      } catch {
        // Ignore invalid override
      }
    }
  }
  return DEFAULT_SPONSORS_ORIGIN;
}

export function loadCachedSponsors(origin = resolveSponsorsOrigin()): SponsorsData | null {
  if (typeof localStorage === "undefined") return null;
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { origin?: string; data?: unknown };
    if (parsed.origin && parsed.origin !== origin) return null;
    return parseSponsorsData(parsed.data, origin);
  } catch {
    return null;
  }
}

const FETCH_TIMEOUT_MS = 15_000;
const RETRY_DELAY_MS = 600;

async function fetchSponsorsOnce(origin: string): Promise<SponsorsData | null> {
  try {
    const res = await fetch(`${origin}/sponsors.json`, {
      cache: "no-cache",
      signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
    });
    if (!res.ok) return null;
    const json: unknown = await res.json();
    const parsed = parseSponsorsData(json, origin);
    if (parsed && typeof localStorage !== "undefined") {
      try {
        localStorage.setItem(CACHE_KEY, JSON.stringify({ origin, data: json }));
      } catch {
        // Storage quota / private mode
      }
    }
    return parsed;
  } catch {
    return null;
  }
}

export async function fetchSponsorsData(origin = resolveSponsorsOrigin()): Promise<SponsorsData | null> {
  const first = await fetchSponsorsOnce(origin);
  if (first) return first;
  await new Promise((r) => setTimeout(r, RETRY_DELAY_MS));
  return fetchSponsorsOnce(origin);
}

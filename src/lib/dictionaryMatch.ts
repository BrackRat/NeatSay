export type MatchKind = "exact" | "exact-ci" | "prefix" | "contains" | "contained";

export interface DictionaryMatch {
  word: string;
  index: number;
  kind: MatchKind;
  highlightStart: number;
  highlightEnd: number;
}

const MATCH_RANK: Record<MatchKind, number> = {
  exact: 0,
  "exact-ci": 1,
  prefix: 2,
  contains: 3,
  contained: 4,
};

const SEPARATOR_SPLIT_RE = /[,，\n、]+/;
const SEPARATOR_SINGLE_RE = /[,，\n、]/;

/** Parse comma/newline/ideographic-comma separated draft into unique trimmed words. */
export function splitDraftWords(draft: string): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const part of draft.split(SEPARATOR_SPLIT_RE)) {
    const word = part.trim();
    if (word && !seen.has(word)) {
      seen.add(word);
      result.push(word);
    }
  }
  return result;
}

/**
 * Extract the token the user is currently typing for live matching.
 * Trailing separator (e.g. "VM, ") returns "" so the full list reappears
 * while preparing to type the next word.
 */
export function activeQueryFromDraft(draft: string): string {
  const segments = draft.split(SEPARATOR_SINGLE_RE);
  return (segments[segments.length - 1] ?? "").trim();
}

/**
 * Match existing dictionary words against the active query:
 * - exact / case-insensitive exact
 * - prefix / substring (existing contains query)
 * - reverse containment (query contains existing word of length >= 2,
 *   helping users spot previously added shorter variants)
 */
export function matchDictionary(words: string[], query: string): DictionaryMatch[] {
  const q = query.trim();
  if (!q) return [];
  const qLower = q.toLowerCase();
  const matches: DictionaryMatch[] = [];

  for (let index = 0; index < words.length; index++) {
    const word = words[index];
    const wLower = word.toLowerCase();

    if (word === q) {
      matches.push({ word, index, kind: "exact", highlightStart: 0, highlightEnd: word.length });
      continue;
    }

    if (wLower === qLower) {
      matches.push({ word, index, kind: "exact-ci", highlightStart: 0, highlightEnd: word.length });
      continue;
    }

    const pos = wLower.indexOf(qLower);
    if (pos === 0) {
      matches.push({
        word,
        index,
        kind: "prefix",
        highlightStart: 0,
        highlightEnd: Math.min(q.length, word.length),
      });
      continue;
    }

    if (pos > 0) {
      matches.push({
        word,
        index,
        kind: "contains",
        highlightStart: pos,
        highlightEnd: Math.min(pos + q.length, word.length),
      });
      continue;
    }

    if (wLower.length >= 2 && qLower.includes(wLower)) {
      matches.push({ word, index, kind: "contained", highlightStart: 0, highlightEnd: word.length });
    }
  }

  matches.sort((a, b) => MATCH_RANK[a.kind] - MATCH_RANK[b.kind] || a.index - b.index);
  return matches;
}

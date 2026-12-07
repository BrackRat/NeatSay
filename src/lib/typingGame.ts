/**
 * Pure typing speed benchmark engine & bilingual passages (Chinese + English).
 * Zero React dependencies so logic can be verified directly under Node.
 */

export const DEFAULT_TYPING_CPM = 45;
export const MIN_TYPING_CPM = 10;
export const MAX_TYPING_CPM = 300;
export const MIN_SYNC_ACCURACY = 50;

export type TypingLang = "zh" | "en";
export type CharState = "pending" | "correct" | "wrong";

export interface TypingMetrics {
  states: CharState[];
  correctChars: number;
  typedChars: number;
  targetLength: number;
  accuracy: number;
  speed: number;
  rawSpeed: number;
  benchmarkCpm: number | null;
  completed: boolean;
}

export const ZH_PASSAGES: readonly string[] = [
  "清晨的阳光穿过玻璃窗，落在桌面的笔记本上，让人忍不住想先写下几句灵感。",
  "好的工具应当安静地退居幕后，只在你需要开口的那一刻，把想法准确落成文字。",
  "敲击键盘像在演奏一首节奏平稳的曲子，指尖越是从容，错字反而越少出现。",
  "傍晚下班走在林荫道上，晚风带着微凉的水汽，路灯一盏接一盏亮了起来。",
  "整理思路最快的办法，往往不是反复空想，而是先把脑海里的关键词敲在屏幕上。",
  "雨点敲打窗台的声音很有规律，泡上一杯热茶，正好适合静下心来读几页书。",
  "说话的速度通常比打字快得多，把口述整理成清晰的文字，能省下不少重复劳动。",
  "周末约上朋友去郊外骑行，沿着湖边慢慢踩着踏板，连呼吸都变得轻快了许多。",
  "写代码和写文章其实很像，都需要先理清主干结构，再去耐心打磨每一处细节。",
  "夜深时城市逐渐安静下来，屏幕上的光标轻轻闪烁，记录着今天最后一段工作。",
];

export const EN_PASSAGES: readonly string[] = [
  "Morning light spills across the wooden desk while the coffee cools beside an open notebook. A calm start makes every task feel lighter.",
  "Good tools stay quiet until you reach for them, turning fleeting thoughts into clear sentences without breaking your natural rhythm.",
  "Typing feels effortless when your fingers trust the layout. Focus on steady flow first, and speed will follow close behind.",
  "Cool evening air drifts through the half-open window as streetlamps flicker on along the quiet avenue outside.",
  "Writing down rough ideas early helps untangle complex problems faster than keeping everything spinning in your head.",
  "Rain taps softly against the glass while a warm kettle hums in the kitchen, setting an easy pace for reading.",
  "Speaking out loud often outpaces the keyboard, so capturing voice notes cleanly saves real time during busy afternoons.",
  "Weekend bike rides around the lake clear the mind, trading inbox clutter for fresh air and wide open skies.",
  "Clean code and crisp prose share the same craft. Start with a clear structure, then refine each line with patience.",
  "Late at night the city settles down, leaving only a steady cursor blinking on the screen to finish the final thought.",
];

const ZH_PUNCT_MAP: Record<string, string> = {
  ",": "，",
  ".": "。",
  "?": "？",
  "!": "！",
  ":": "：",
  ";": "；",
};

/** Clamp and normalize a saved or measured typing benchmark speed. */
export function resolveTypingCpm(value?: number | null): number {
  if (value == null || !Number.isFinite(value)) {
    return DEFAULT_TYPING_CPM;
  }
  return Math.max(MIN_TYPING_CPM, Math.min(MAX_TYPING_CPM, Math.round(value)));
}

/** Map common ASCII punctuation to full-width Chinese punctuation for forgiving IME entry. */
export function normalizeZhPunct(ch: string): string {
  return ZH_PUNCT_MAP[ch] ?? ch;
}

export function charsMatch(expected: string, actual: string, lang: TypingLang): boolean {
  if (expected === actual) return true;
  if (lang === "zh") {
    return normalizeZhPunct(expected) === normalizeZhPunct(actual);
  }
  return false;
}

/**
 * Evaluate live or completed typing progress.
 * - `zh` speed: correct characters per minute (字/分)
 * - `en` speed: standard words per minute, 5 chars = 1 word (WPM)
 */
export function evaluateTyping(
  target: string,
  typed: string,
  lang: TypingLang,
  elapsedMs: number,
  isComposing = false
): TypingMetrics {
  const targetChars = Array.from(target);
  const typedChars = Array.from(typed);
  const targetLength = targetChars.length;
  const compareLen = Math.min(targetLength, typedChars.length);

  const states: CharState[] = new Array<CharState>(targetLength).fill("pending");
  let correctChars = 0;

  for (let i = 0; i < compareLen; i++) {
    if (charsMatch(targetChars[i], typedChars[i], lang)) {
      states[i] = "correct";
      correctChars += 1;
    } else {
      states[i] = "wrong";
    }
  }

  const typedCount = typedChars.length;
  const accuracy = typedCount === 0 ? 100 : Math.round((correctChars / typedCount) * 100);

  let speed = 0;
  let rawSpeed = 0;
  if (elapsedMs >= 500) {
    const minutes = Math.max(elapsedMs, 1) / 60_000;
    if (lang === "en") {
      speed = Math.round(correctChars / 5 / minutes);
      rawSpeed = Math.round(typedCount / 5 / minutes);
    } else {
      speed = Math.round(correctChars / minutes);
      rawSpeed = Math.round(typedCount / minutes);
    }
  }

  const completed = !isComposing && targetLength > 0 && typedCount >= targetLength;
  const benchmarkCpm =
    completed && elapsedMs >= 1000 && correctChars >= 5 && accuracy >= MIN_SYNC_ACCURACY
      ? resolveTypingCpm(speed)
      : null;

  return {
    states,
    correctChars,
    typedChars: typedCount,
    targetLength,
    accuracy,
    speed,
    rawSpeed,
    benchmarkCpm,
    completed,
  };
}

/** Pick a random passage for the chosen language, avoiding the current one. */
export function pickPassage(lang: TypingLang, exclude?: string): string {
  const pool = lang === "zh" ? ZH_PASSAGES : EN_PASSAGES;
  const candidates = exclude ? pool.filter((p) => p !== exclude) : pool;
  const list = candidates.length > 0 ? candidates : pool;
  return list[Math.floor(Math.random() * list.length)];
}

const SYMBOL_KEY_CODES: Record<string, string> = {
  " ": "Space",
  ",": "Comma",
  ".": "Period",
  "'": "Quote",
  '"': "Quote",
  "-": "Minus",
  ";": "Semicolon",
  ":": "Semicolon",
  "/": "Slash",
  "?": "Slash",
};

/** Map an expected character to a KeyboardEvent.code for virtual keyboard hints. */
export function expectedKeyCode(ch: string | undefined): string | null {
  if (!ch) return null;
  if (/^[a-zA-Z]$/.test(ch)) {
    return `Key${ch.toUpperCase()}`;
  }
  if (/^[0-9]$/.test(ch)) {
    return `Digit${ch}`;
  }
  return SYMBOL_KEY_CODES[ch] ?? null;
}

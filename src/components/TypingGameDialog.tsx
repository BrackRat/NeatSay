import * as React from "react";
import {
  ArrowsClockwise,
  CheckCircle,
  Keyboard,
  Shuffle,
  WarningCircle,
  X,
} from "@phosphor-icons/react";
import { Button } from "@/components/ui/button";
import {
  charsMatch,
  evaluateTyping,
  expectedKeyCode,
  pickPassage,
  type TypingLang,
} from "@/lib/typingGame";
import { cn } from "@/lib/utils";

interface TypingGameDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  currentTypingCpm: number;
  voiceWpm: number;
  onSaveTypingCpm: (cpm: number | null) => Promise<void> | void;
}

interface KeyDef {
  code: string;
  label: string;
  wide?: boolean;
}

const KEY_ROWS: KeyDef[][] = [
  [
    { code: "Digit1", label: "1" },
    { code: "Digit2", label: "2" },
    { code: "Digit3", label: "3" },
    { code: "Digit4", label: "4" },
    { code: "Digit5", label: "5" },
    { code: "Digit6", label: "6" },
    { code: "Digit7", label: "7" },
    { code: "Digit8", label: "8" },
    { code: "Digit9", label: "9" },
    { code: "Digit0", label: "0" },
    { code: "Backspace", label: "⌫", wide: true },
  ],
  [
    { code: "KeyQ", label: "Q" },
    { code: "KeyW", label: "W" },
    { code: "KeyE", label: "E" },
    { code: "KeyR", label: "R" },
    { code: "KeyT", label: "T" },
    { code: "KeyY", label: "Y" },
    { code: "KeyU", label: "U" },
    { code: "KeyI", label: "I" },
    { code: "KeyO", label: "O" },
    { code: "KeyP", label: "P" },
  ],
  [
    { code: "KeyA", label: "A" },
    { code: "KeyS", label: "S" },
    { code: "KeyD", label: "D" },
    { code: "KeyF", label: "F" },
    { code: "KeyG", label: "G" },
    { code: "KeyH", label: "H" },
    { code: "KeyJ", label: "J" },
    { code: "KeyK", label: "K" },
    { code: "KeyL", label: "L" },
    { code: "Semicolon", label: ";" },
  ],
  [
    { code: "KeyZ", label: "Z" },
    { code: "KeyX", label: "X" },
    { code: "KeyC", label: "C" },
    { code: "KeyV", label: "V" },
    { code: "KeyB", label: "B" },
    { code: "KeyN", label: "N" },
    { code: "KeyM", label: "M" },
    { code: "Comma", label: "," },
    { code: "Period", label: "." },
    { code: "Space", label: "SPACE", wide: true },
  ],
];

function isOutsideDialog(e: React.PointerEvent<HTMLDialogElement>, dialog: HTMLDialogElement): boolean {
  const r = dialog.getBoundingClientRect();
  return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
}

export function TypingGameDialog({
  open,
  onOpenChange,
  currentTypingCpm,
  voiceWpm,
  onSaveTypingCpm,
}: TypingGameDialogProps) {
  const dialogRef = React.useRef<HTMLDialogElement>(null);
  const inputRef = React.useRef<HTMLInputElement>(null);
  const restartBtnRef = React.useRef<HTMLButtonElement>(null);
  const isComposingRef = React.useRef(false);
  const committedLenRef = React.useRef(0);
  const startedAtRef = React.useRef<number | null>(null);
  const finishedAtRef = React.useRef<number | null>(null);
  const pressedOutsideRef = React.useRef(false);

  const [lang, setLang] = React.useState<TypingLang>("zh");
  const [passage, setPassage] = React.useState<string>(() => pickPassage("zh"));
  const [inputValue, setInputValue] = React.useState("");
  const [committedText, setCommittedText] = React.useState("");
  const [startedAt, setStartedAt] = React.useState<number | null>(null);
  const [finishedAt, setFinishedAt] = React.useState<number | null>(null);
  const [now, setNow] = React.useState<number>(() => Date.now());
  const [combo, setCombo] = React.useState(0);
  const [maxCombo, setMaxCombo] = React.useState(0);
  const [syncedResult, setSyncedResult] = React.useState<{ prev: number; next: number } | null>(null);
  const [activeKeys, setActiveKeys] = React.useState<Set<string>>(() => new Set());

  const resetRound = React.useCallback((nextLang: TypingLang, shufflePassage: boolean) => {
    isComposingRef.current = false;
    committedLenRef.current = 0;
    startedAtRef.current = null;
    finishedAtRef.current = null;
    setInputValue("");
    setCommittedText("");
    setStartedAt(null);
    setFinishedAt(null);
    setNow(Date.now());
    setCombo(0);
    setMaxCombo(0);
    setSyncedResult(null);
    setPassage((prev) => (shufflePassage ? pickPassage(nextLang, prev) : prev));
    requestAnimationFrame(() => inputRef.current?.focus());
  }, []);

  React.useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open) {
      if (!dialog.open) {
        resetRound(lang, false);
        dialog.showModal();
      }
      requestAnimationFrame(() => inputRef.current?.focus());
    } else if (dialog.open) {
      dialog.close();
    }
  }, [open, lang, resetRound]);

  React.useEffect(() => {
    if (!open || startedAt === null || finishedAt !== null) return;
    const id = window.setInterval(() => setNow(Date.now()), 100);
    return () => window.clearInterval(id);
  }, [open, startedAt, finishedAt]);

  React.useEffect(() => {
    if (!open) {
      setActiveKeys(new Set());
      return;
    }
    const onKeyDown = (e: KeyboardEvent) => {
      if (!e.code) return;
      setActiveKeys((prev) => {
        if (prev.has(e.code)) return prev;
        const next = new Set(prev);
        next.add(e.code);
        return next;
      });
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (!e.code) return;
      setActiveKeys((prev) => {
        if (!prev.has(e.code)) return prev;
        const next = new Set(prev);
        next.delete(e.code);
        return next;
      });
    };
    const onBlur = () => setActiveKeys(new Set());

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, [open]);

  const elapsedMs =
    startedAt === null ? 0 : Math.max(0, (finishedAt ?? now) - startedAt);

  const metrics = React.useMemo(
    () => evaluateTyping(passage, committedText, lang, elapsedMs, false),
    [passage, committedText, lang, elapsedMs]
  );

  const targetChars = React.useMemo(() => Array.from(passage), [passage]);
  const committedChars = React.useMemo(() => Array.from(committedText), [committedText]);
  const cursorIdx = Math.min(committedChars.length, targetChars.length);
  const progressPct =
    targetChars.length > 0
      ? Math.min(100, Math.round((cursorIdx / targetChars.length) * 100))
      : 0;
  const nextExpectedCode =
    lang === "en" && finishedAt === null
      ? expectedKeyCode(targetChars[cursorIdx])
      : null;

  const ensureStarted = () => {
    if (startedAtRef.current !== null) return startedAtRef.current;
    const t = Date.now();
    startedAtRef.current = t;
    setStartedAt(t);
    setNow(t);
    return t;
  };

  const processCommitted = (value: string) => {
    if (finishedAtRef.current !== null) return;
    setCommittedText(value);
    const chars = Array.from(value);
    const prevLen = committedLenRef.current;

    if (chars.length > prevLen) {
      let nextCombo = combo;
      let nextMax = maxCombo;
      const limit = Math.min(chars.length, targetChars.length);
      for (let i = prevLen; i < limit; i++) {
        if (charsMatch(targetChars[i], chars[i], lang)) {
          nextCombo += 1;
          if (nextCombo > nextMax) nextMax = nextCombo;
        } else {
          nextCombo = 0;
        }
      }
      setCombo(nextCombo);
      setMaxCombo(nextMax);
    } else if (chars.length === 0) {
      setCombo(0);
    }
    committedLenRef.current = chars.length;

    const start = startedAtRef.current;
    if (start === null) return;
    const doneAt = Date.now();
    const res = evaluateTyping(passage, value, lang, doneAt - start, false);
    if (res.completed) {
      finishedAtRef.current = doneAt;
      setFinishedAt(doneAt);
      setNow(doneAt);
      if (res.benchmarkCpm !== null) {
        setSyncedResult({ prev: currentTypingCpm, next: res.benchmarkCpm });
        void onSaveTypingCpm(res.benchmarkCpm);
      }
      requestAnimationFrame(() => restartBtnRef.current?.focus());
    }
  };

  const handleLangChange = (nextLang: TypingLang) => {
    if (nextLang === lang) return;
    setLang(nextLang);
    resetRound(nextLang, true);
  };

  const speedUnit = lang === "en" ? "WPM" : "字/分";
  const isFinished = finishedAt !== null;
  const voiceRatio =
    isFinished && voiceWpm > 0 && metrics.speed > 0
      ? (voiceWpm / metrics.speed).toFixed(1)
      : null;

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby="typing-game-title"
      onClose={() => onOpenChange(false)}
      onCancel={(e) => {
        if (isComposingRef.current) {
          e.preventDefault();
        }
      }}
      onPointerDown={(e) => {
        const dialog = dialogRef.current;
        pressedOutsideRef.current = Boolean(
          dialog && !isComposingRef.current && isOutsideDialog(e, dialog)
        );
      }}
      onPointerUp={(e) => {
        const dialog = dialogRef.current;
        if (
          pressedOutsideRef.current &&
          dialog &&
          !isComposingRef.current &&
          isOutsideDialog(e, dialog)
        ) {
          dialog.close();
        }
        pressedOutsideRef.current = false;
      }}
      className="ns-dialog m-auto hidden w-[min(660px,calc(100vw-2rem))] max-h-[calc(100vh-2rem)] flex-col overflow-hidden rounded-2xl border border-line-2/90 bg-mod text-ink shadow-[0_24px_60px_-16px_rgba(0,0,0,0.35)] dark:shadow-[0_28px_70px_-16px_rgba(0,0,0,0.85)] outline-none open:flex"
    >
      {/* Header */}
      <div className="flex items-center justify-between gap-3 border-b border-line px-4 py-2.5">
        <div className="flex items-center gap-2.5">
          <span className="inline-flex h-7 w-7 items-center justify-center rounded-lg border border-line bg-mod-2 text-acc">
            <Keyboard size={15} weight="duotone" />
          </span>
          <h1 id="typing-game-title" className="text-sm font-semibold tracking-[-0.01em] text-ink">
            打字测速
          </h1>
        </div>

        <div className="flex items-center gap-1.5">
          <div
            role="group"
            aria-label="测速语言"
            className="inline-flex rounded-md border border-line bg-mod-2 p-0.5 text-[11px] font-medium"
          >
            {(
              [
                { id: "zh", label: "中文" },
                { id: "en", label: "English" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                type="button"
                onClick={() => handleLangChange(opt.id)}
                className={cn(
                  "h-6 rounded-[4px] px-2.5 transition-colors",
                  lang === opt.id
                    ? "bg-mod text-ink shadow-[0_1px_2px_rgba(0,0,0,0.08)]"
                    : "text-ink-3 hover:text-ink"
                )}
              >
                {opt.label}
              </button>
            ))}
          </div>

          <Button
            variant="ghost"
            size="sm"
            onClick={() => resetRound(lang, true)}
            className="h-7 gap-1 px-2 text-[11.5px]"
          >
            <Shuffle size={13} />
            换一段
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => resetRound(lang, false)}
            className="h-7 gap-1 px-2 text-[11.5px]"
          >
            <ArrowsClockwise size={13} />
            重来
          </Button>
          <button
            type="button"
            aria-label="关闭"
            onClick={() => dialogRef.current?.close()}
            className="inline-flex h-7 w-7 items-center justify-center rounded-md text-ink-3 transition-colors hover:bg-mod-2 hover:text-ink"
          >
            <X size={14} />
          </button>
        </div>
      </div>

      {/* Telemetry strip + progress */}
      <div className="relative grid grid-cols-4 border-b border-line bg-bg/60">
        <div className="px-4 py-2">
          <div className="meta">速度</div>
          <div className="mt-0.5 flex items-baseline gap-1 font-mono text-xl font-semibold leading-none text-ink">
            <span>{startedAt ? metrics.speed : "—"}</span>
            <span className="font-sans text-[11px] font-medium text-ink-3">{speedUnit}</span>
          </div>
        </div>
        <div className="border-l border-line px-4 py-2">
          <div className="meta">准确率</div>
          <div className="mt-0.5 flex items-baseline gap-0.5 font-mono text-xl font-semibold leading-none text-ink">
            <span>{committedChars.length > 0 ? metrics.accuracy : 100}</span>
            <span className="text-[11px] font-medium text-ink-3">%</span>
          </div>
        </div>
        <div className="border-l border-line px-4 py-2">
          <div className="meta">用时</div>
          <div className="mt-0.5 flex items-baseline gap-0.5 font-mono text-xl font-semibold leading-none text-ink">
            <span>{(elapsedMs / 1000).toFixed(1)}</span>
            <span className="text-[11px] font-medium text-ink-3">s</span>
          </div>
        </div>
        <div className="border-l border-line px-4 py-2">
          <div className="meta">连击</div>
          <div
            className={cn(
              "mt-0.5 font-mono text-xl font-semibold leading-none",
              combo >= 10 ? "text-acc" : "text-ink"
            )}
          >
            ×{combo}
          </div>
        </div>
        <div className="absolute inset-x-0 bottom-0 h-[2px] bg-line/60">
          <div
            className="h-full bg-acc transition-[width] duration-150 ease-out"
            style={{ width: `${progressPct}%` }}
          />
        </div>
      </div>

      {/* Body */}
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4">
        {/* Target Passage */}
        <div
          onClick={() => inputRef.current?.focus()}
          className={cn(
            "rounded-xl border border-line bg-bg/70 px-4 py-3 leading-[1.8] tracking-[0.01em] select-none",
            lang === "en" ? "font-mono text-[14.5px]" : "font-sans text-[16px]"
          )}
        >
          {targetChars.map((ch, idx) => {
            const st = metrics.states[idx];
            const isCursor = !isFinished && idx === cursorIdx;
            return (
              <span
                key={idx}
                className={cn(
                  st === "correct" && "text-ink",
                  st === "wrong" && "rounded-[2px] bg-err/15 text-err",
                  st === "pending" && "text-ink-3",
                  isCursor && "border-b-2 border-acc bg-acc/18 text-ink"
                )}
              >
                {ch}
              </span>
            );
          })}
        </div>

        {/* Input or Result Scorecard */}
        {!isFinished ? (
          <input
            ref={inputRef}
            type="text"
            value={inputValue}
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            placeholder={lang === "zh" ? "开始输入" : "Type here"}
            onCompositionStart={() => {
              isComposingRef.current = true;
              ensureStarted();
            }}
            onChange={(e) => {
              const val = e.target.value;
              const nativeComposing =
                "isComposing" in e.nativeEvent &&
                Boolean((e.nativeEvent as InputEvent).isComposing);
              setInputValue(val);
              if (val.length > 0) ensureStarted();
              if (!isComposingRef.current && !nativeComposing) {
                processCommitted(val);
              }
            }}
            onCompositionEnd={(e) => {
              isComposingRef.current = false;
              const val = e.currentTarget.value;
              setInputValue(val);
              processCommitted(val);
            }}
            className={cn(
              "h-10 w-full rounded-lg border border-line-2 bg-mod px-3.5 text-ink placeholder:text-ink-4 focus:border-acc focus:outline-none focus:ring-2 focus:ring-acc/20",
              lang === "en" ? "font-mono text-[13.5px]" : "font-sans text-[14px]"
            )}
          />
        ) : (
          <div className="flex flex-col gap-2.5 rounded-xl border border-line bg-mod-2/70 px-4 py-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-xs">
                {syncedResult ? (
                  <>
                    <CheckCircle size={15} weight="fill" className="shrink-0 text-acc" />
                    <span className="font-medium text-ink">
                      已更新基准{" "}
                      <span className="font-mono text-ink-3">{syncedResult.prev}</span>
                      {" → "}
                      <span className="font-mono font-semibold text-acc">{syncedResult.next}</span>
                    </span>
                  </>
                ) : (
                  <>
                    <WarningCircle size={15} weight="fill" className="shrink-0 text-ink-3" />
                    <span className="text-ink-2">准确率过低，未更新</span>
                  </>
                )}
              </div>
              <span className="font-mono text-[11px] text-ink-3">
                连击 ×{maxCombo}
                {voiceRatio ? ` · 语音 ${voiceRatio}×` : ""}
              </span>
            </div>

            <div className="flex items-center gap-2">
              <Button
                ref={restartBtnRef}
                variant="brand"
                size="sm"
                onClick={() => resetRound(lang, true)}
              >
                <ArrowsClockwise size={13} />
                再来一局
              </Button>
              <Button
                variant="outline"
                size="sm"
                onClick={() => handleLangChange(lang === "zh" ? "en" : "zh")}
              >
                切换{lang === "zh" ? "英文" : "中文"}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                className="ml-auto"
                onClick={() => dialogRef.current?.close()}
              >
                完成
              </Button>
            </div>
          </div>
        )}

        {/* Compact Virtual QWERTY Keyboard */}
        <div
          aria-hidden="true"
          className="flex flex-col items-center gap-1 rounded-xl border border-line bg-bg/50 px-3 py-2.5 select-none"
        >
          {KEY_ROWS.map((row, rIdx) => (
            <div key={rIdx} className="flex items-center justify-center gap-1">
              {row.map((k) => {
                const pressed = activeKeys.has(k.code);
                const isNext = nextExpectedCode === k.code;
                return (
                  <span
                    key={k.code}
                    className={cn(
                      "inline-flex h-6 items-center justify-center rounded-[4px] border font-mono text-[10px] font-medium transition-[transform,background-color,border-color,color] duration-75",
                      k.wide ? "px-2.5" : "w-7",
                      pressed
                        ? "translate-y-[1px] border-acc bg-acc text-on-acc"
                        : isNext
                          ? "border-acc bg-acc/12 text-acc"
                          : "border-line-2/90 bg-mod text-ink-3 shadow-[0_1px_0_var(--line-2)]"
                    )}
                  >
                    {k.label}
                  </span>
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </dialog>
  );
}

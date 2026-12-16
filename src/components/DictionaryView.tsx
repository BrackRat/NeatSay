import * as React from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { BookBookmark, Check, Plus, X } from "@phosphor-icons/react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import {
  activeQueryFromDraft,
  matchDictionary,
  splitDraftWords,
  type MatchKind,
} from "@/lib/dictionaryMatch";
import { cn } from "@/lib/utils";

const EASE_OUT: [number, number, number, number] = [0.2, 0, 0, 1];

interface DictionaryViewProps {
  words: string[];
  /** Hotwords the speech provider takes; words past it only help the polish. */
  hotwordLimit?: number | null;
  onAddWords: (words: string[]) => Promise<void>;
  onRemoveWord: (word: string) => Promise<void>;
}

function renderHighlightedWord(word: string, start: number, end: number) {
  if (start >= end || start < 0) return word;
  return (
    <>
      {word.slice(0, start)}
      <mark className="-mx-0.5 rounded-[3px] bg-brand-soft px-0.5 font-semibold text-acc">
        {word.slice(start, end)}
      </mark>
      {word.slice(end)}
    </>
  );
}

function chipClassName(isOverflow: boolean, matchKind?: MatchKind) {
  const base =
    "inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-[border-color,background-color,box-shadow,color] duration-150";
  const borderStyle = isOverflow ? "border-dashed" : "";

  if (matchKind === "exact") {
    return cn(
      base,
      borderStyle,
      "border-acc/60 bg-brand-soft/65 text-ink shadow-[0_0_0_1px_color-mix(in_srgb,var(--acc)_14%,transparent)]"
    );
  }
  if (matchKind === "exact-ci") {
    return cn(base, borderStyle, "border-acc/40 bg-bg/90 text-ink");
  }
  if (isOverflow) {
    return cn(base, "border-dashed border-line-2 text-ink-3 hover:border-ink-4/70");
  }
  return cn(
    base,
    "border-line/90 bg-bg/75 text-ink shadow-[0_1px_1px_rgba(0,0,0,0.03)] hover:border-line-2"
  );
}

export function DictionaryView({
  words,
  hotwordLimit = null,
  onAddWords,
  onRemoveWord,
}: DictionaryViewProps) {
  const [draft, setDraft] = React.useState("");
  const inputRef = React.useRef<HTMLInputElement>(null);
  const reducedMotion = useReducedMotion();

  const cut = hotwordLimit != null && words.length > hotwordLimit ? hotwordLimit : words.length;
  const overflow = words.length - cut;
  const animateChips = !reducedMotion && words.length <= 300;

  const parsed = React.useMemo(() => splitDraftWords(draft), [draft]);
  const existingSet = React.useMemo(() => new Set(words), [words]);
  const newWords = React.useMemo(
    () => parsed.filter((w) => !existingSet.has(w)),
    [parsed, existingSet]
  );
  const skippedCount = parsed.length - newWords.length;
  const isAllDuplicate = parsed.length > 0 && newWords.length === 0;

  const activeQuery = React.useMemo(() => activeQueryFromDraft(draft), [draft]);
  const isFiltering = words.length > 0 && activeQuery.length > 0;
  const matches = React.useMemo(
    () => (isFiltering ? matchDictionary(words, activeQuery) : []),
    [isFiltering, words, activeQuery]
  );

  const exactMatch = matches[0]?.kind === "exact" ? matches[0] : null;
  const caseMatch = !exactMatch && matches[0]?.kind === "exact-ci" ? matches[0] : null;

  const clearDraft = () => {
    setDraft("");
    inputRef.current?.focus();
  };

  const handleAdd = async () => {
    if (newWords.length === 0) return;

    await onAddWords(newWords);
    setDraft("");

    if (skippedCount > 0) {
      toast.success(
        newWords.length > 1
          ? `已添加 ${newWords.length} 个词条，跳过 ${skippedCount} 个已存在`
          : `已加入「${newWords[0]}」，跳过 ${skippedCount} 个已存在`
      );
    } else {
      toast.success(
        newWords.length > 1 ? `已添加 ${newWords.length} 个词条` : `已加入「${newWords[0]}」`
      );
    }
  };

  const renderChipContent = (word: string, label: React.ReactNode) => (
    <>
      <span>{label}</span>
      <button
        type="button"
        onClick={() => onRemoveWord(word)}
        aria-label={`移除 ${word}`}
        className="inline-flex h-4 w-4 cursor-default items-center justify-center rounded text-ink-3 transition-colors duration-150 hover:bg-err/12 hover:text-err"
      >
        <X size={11} />
      </button>
    </>
  );

  return (
    <div className="mx-auto flex w-full max-w-2xl flex-col gap-3.5 pb-10">
      <div className="flex h-8 items-center justify-between">
        <h1 className="text-xl font-semibold tracking-[-0.01em]">个人词典</h1>
        <span className="text-[11.5px] text-ink-3">
          共 <span className="font-mono text-ink-2">{words.length}</span> 个词
        </span>
      </div>

      {overflow > 0 ? (
        <div className="rounded-lg border border-err/30 bg-err/5 px-3 py-2 text-xs text-ink-2">
          {overflow} 个词超出热词上限，仅用于润色
        </div>
      ) : null}

      <Card className="p-4">
        <div className="flex items-center gap-2">
          <div className="relative flex-1">
            <Input
              ref={inputRef}
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              placeholder="搜索或添加词条，逗号分隔多个"
              className="pr-8"
              onKeyDown={(e) => {
                if (e.nativeEvent.isComposing) return;
                if (e.key === "Enter") {
                  e.preventDefault();
                  handleAdd();
                } else if (e.key === "Escape" && draft.length > 0) {
                  e.preventDefault();
                  setDraft("");
                }
              }}
            />
            <AnimatePresence>
              {draft.length > 0 ? (
                <motion.button
                  key="clear-draft"
                  type="button"
                  onClick={clearDraft}
                  aria-label="清空输入"
                  initial={reducedMotion ? false : { opacity: 0, scale: 0.8 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={reducedMotion ? { opacity: 0 } : { opacity: 0, scale: 0.8 }}
                  transition={{ duration: 0.12, ease: EASE_OUT }}
                  className="absolute right-2 top-1/2 inline-flex h-5 w-5 -translate-y-1/2 cursor-default items-center justify-center rounded-md text-ink-3 transition-colors duration-150 hover:bg-mod-2 hover:text-ink"
                >
                  <X size={12} />
                </motion.button>
              ) : null}
            </AnimatePresence>
          </div>
          <Button
            variant={isAllDuplicate ? "secondary" : "brand"}
            disabled={parsed.length === 0 || isAllDuplicate}
            onClick={handleAdd}
            className="min-w-[78px] shrink-0"
          >
            {isAllDuplicate ? (
              <>
                <Check size={14} weight="bold" />
                已存在
              </>
            ) : (
              <>
                <Plus size={15} />
                添加
              </>
            )}
          </Button>
        </div>

        <AnimatePresence initial={false}>
          {isFiltering ? (
            <motion.div
              key="filter-status"
              initial={reducedMotion ? false : { opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={reducedMotion ? { opacity: 0 } : { opacity: 0, height: 0 }}
              transition={{ duration: reducedMotion ? 0 : 0.16, ease: EASE_OUT }}
              className="overflow-hidden"
            >
              <div className="flex items-center justify-between gap-2 pt-2.5 text-[11.5px] text-ink-3">
                <div className="flex min-w-0 items-center gap-1.5 truncate">
                  {exactMatch ? (
                    <>
                      <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-acc" />
                      <span className="truncate">
                        「<span className="font-medium text-ink">{exactMatch.word}</span>」已在词典中
                      </span>
                    </>
                  ) : caseMatch ? (
                    <>
                      <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-acc/75" />
                      <span className="truncate">
                        已有大小写不同的「
                        <span className="font-medium text-ink">{caseMatch.word}</span>」
                      </span>
                    </>
                  ) : matches.length > 0 ? (
                    <span>
                      匹配到 <span className="font-mono text-ink-2">{matches.length}</span> 个相关词条
                    </span>
                  ) : (
                    <span>未匹配到已有词条，可直接添加</span>
                  )}
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  <span className="font-mono text-[11px] text-ink-4">
                    {matches.length} / {words.length}
                  </span>
                  <button
                    type="button"
                    onClick={clearDraft}
                    className="cursor-default rounded border border-line/90 bg-mod-2/70 px-1.5 py-0.5 font-mono text-[10px] leading-none text-ink-3 transition-colors duration-150 hover:border-line-2 hover:text-ink"
                  >
                    Esc
                  </button>
                </div>
              </div>
            </motion.div>
          ) : null}
        </AnimatePresence>

        <div className="mt-3.5">
          {words.length === 0 ? (
            <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-line-2/85 bg-bg/40 py-10 text-center">
              <BookBookmark size={22} className="text-muted-foreground" />
              <p className="mt-2 text-xs text-muted-foreground">还没有词条</p>
            </div>
          ) : isFiltering && matches.length === 0 ? (
            <motion.div
              key="no-match"
              initial={reducedMotion ? false : { opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ duration: 0.16, ease: EASE_OUT }}
              className="flex flex-col items-center justify-center rounded-xl border border-dashed border-line-2/85 bg-bg/40 px-4 py-7 text-center"
            >
              <p className="text-xs font-medium text-ink-2">无重复或相近词条</p>
              <p className="mt-1 text-[11.5px] text-ink-3">
                按{" "}
                <kbd className="rounded border border-line/90 bg-mod-2 px-1 py-0.5 font-mono text-[10px] text-ink-2">
                  Enter
                </kbd>{" "}
                或点击右侧添加「<span className="font-medium text-ink-2">{activeQuery}</span>」
              </p>
            </motion.div>
          ) : isFiltering ? (
            <div className="flex flex-wrap gap-2">
              {matches.map((m) => (
                <div key={m.word} className={chipClassName(m.index >= cut, m.kind)}>
                  {renderChipContent(
                    m.word,
                    renderHighlightedWord(m.word, m.highlightStart, m.highlightEnd)
                  )}
                </div>
              ))}
            </div>
          ) : (
            <div className="flex flex-wrap gap-2">
              <AnimatePresence initial={false}>
                {words
                  .map((word, i) => {
                    const cls = chipClassName(i >= cut);
                    const content = renderChipContent(word, word);
                    // Thousands of chips: no per-chip layout animation, it would stall the page.
                    return animateChips ? (
                      <motion.div
                        key={word}
                        layout
                        initial={{ opacity: 0, scale: 0.92 }}
                        animate={{ opacity: 1, scale: 1 }}
                        exit={{ opacity: 0, scale: 0.9 }}
                        transition={{ duration: 0.15, ease: EASE_OUT }}
                        className={cls}
                      >
                        {content}
                      </motion.div>
                    ) : (
                      <div key={word} className={cls}>
                        {content}
                      </div>
                    );
                  })
                  .flatMap((chip, i) =>
                    overflow > 0 && i === cut
                      ? [<div key="ns-hotword-divider" className="my-0.5 h-px basis-full bg-line" />, chip]
                      : [chip]
                  )}
              </AnimatePresence>
            </div>
          )}
        </div>
      </Card>
    </div>
  );
}

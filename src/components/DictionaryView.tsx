import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import { BookBookmark, Plus, X } from "@phosphor-icons/react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Input } from "@/components/ui/input";

interface DictionaryViewProps {
  words: string[];
  /** Hotwords the speech provider takes; words past it only help the polish. */
  hotwordLimit?: number | null;
  onAddWords: (words: string[]) => Promise<void>;
  onRemoveWord: (word: string) => Promise<void>;
}

export function DictionaryView({
  words,
  hotwordLimit = null,
  onAddWords,
  onRemoveWord,
}: DictionaryViewProps) {
  const [draft, setDraft] = React.useState("");
  const cut = hotwordLimit != null && words.length > hotwordLimit ? hotwordLimit : words.length;
  const overflow = words.length - cut;
  const animateChips = words.length <= 300;

  const handleAdd = async () => {
    const parsed = draft
      .split(/[,，\n、]+/)
      .map((w) => w.trim())
      .filter(Boolean);

    if (parsed.length === 0) return;

    await onAddWords(parsed);
    setDraft("");
    toast.success(
      parsed.length > 1 ? `已添加 ${parsed.length} 个词条` : `已加入「${parsed[0]}」`
    );
  };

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
          <Input
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            placeholder="添加词条，逗号分隔多个"
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                handleAdd();
              }
            }}
          />
          <Button variant="brand" onClick={handleAdd} className="shrink-0">
            <Plus size={15} />
            添加
          </Button>
        </div>

        <div className="mt-4">
          {words.length === 0 ? (
            <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-line-2/85 bg-bg/40 py-10 text-center">
              <BookBookmark size={22} className="text-muted-foreground" />
              <p className="mt-2 text-xs text-muted-foreground">还没有词条</p>
            </div>
          ) : (
            <div className="flex flex-wrap gap-2">
              <AnimatePresence initial={false}>
                {words
                  .map((word, i) => {
                    const className =
                      i < cut
                        ? "inline-flex items-center gap-1.5 rounded-lg border border-line/90 bg-bg/75 px-2.5 py-1.5 text-xs font-medium text-ink shadow-[0_1px_1px_rgba(0,0,0,0.03)]"
                        : "inline-flex items-center gap-1.5 rounded-lg border border-dashed border-line-2 px-2.5 py-1.5 text-xs font-medium text-ink-3";
                    const content = (
                      <>
                        <span>{word}</span>
                        <button
                          type="button"
                          onClick={() => onRemoveWord(word)}
                          aria-label={`移除 ${word}`}
                          className="inline-flex h-4 w-4 cursor-default items-center justify-center rounded text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                        >
                          <X size={11} />
                        </button>
                      </>
                    );
                    // Thousands of chips: no per-chip layout animation, it would stall the page.
                    return animateChips ? (
                      <motion.div
                        key={word}
                        layout
                        initial={{ opacity: 0, scale: 0.92 }}
                        animate={{ opacity: 1, scale: 1 }}
                        exit={{ opacity: 0, scale: 0.9 }}
                        transition={{ duration: 0.15 }}
                        className={className}
                      >
                        {content}
                      </motion.div>
                    ) : (
                      <div key={word} className={className}>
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

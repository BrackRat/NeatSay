import * as React from "react";
import { Collapsible } from "@base-ui/react/collapsible";
import { CaretDown } from "@phosphor-icons/react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { doubaoDefaultParams } from "@/lib/tauri";
import { parseAdvancedParams } from "@/lib/doubaoParams";
import type { ProviderCredential } from "@/lib/types";
import { cn } from "@/lib/utils";

type SavePatch = (patch: Partial<ProviderCredential>) => void | Promise<void>;

/** 识别方式: the stream's text is final (default), or an offline pass gives it. */
export function DoubaoModeRow({ cred, onSave }: { cred: ProviderCredential; onSave: SavePatch }) {
  const offline = Boolean(cred.asr_offline_final);
  return (
    <div className="flex flex-wrap items-center justify-between gap-3">
      <div className="text-xs font-medium text-foreground">识别方式</div>
      <div className="inline-flex gap-0.5 rounded-md bg-mod-2 p-0.5">
        {(
          [
            { off: false, label: "流式识别" },
            { off: true, label: "离线识别" },
          ] as const
        ).map((item) => (
          <button
            key={item.label}
            type="button"
            onClick={() => item.off !== offline && onSave({ asr_offline_final: item.off })}
            className={cn(
              "cursor-default rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
              offline === item.off
                ? "bg-mod text-ink shadow-[inset_0_0_0_1px_var(--line-2)]"
                : "text-muted-foreground hover:text-foreground"
            )}
          >
            {item.label}
          </button>
        ))}
      </div>
    </div>
  );
}

/** 高级参数: Doubao request parameters as JSON, folded away by default. */
export function DoubaoAdvanced({ cred, onSave }: { cred: ProviderCredential; onSave: SavePatch }) {
  const [defaults, setDefaults] = React.useState("");
  const [draft, setDraft] = React.useState(cred.asr_extra ?? "");
  const [open, setOpen] = React.useState(false);

  React.useEffect(() => {
    void doubaoDefaultParams().then(setDefaults).catch(() => {});
  }, []);
  React.useEffect(() => {
    setDraft(cred.asr_extra?.trim() ? cred.asr_extra : defaults);
  }, [cred.asr_extra, defaults]);

  const parsed = parseAdvancedParams(draft);
  const invalid = draft.trim() !== "" && parsed === null;
  const isDefault = !cred.asr_extra?.trim();

  const commit = () => {
    if (invalid) return;
    // Same as the defaults (or empty): store nothing, so future default changes still apply.
    const same = parsed !== null && parseAdvancedParams(defaults) === parsed;
    const next = draft.trim() === "" || same ? null : draft;
    if (next !== (cred.asr_extra?.trim() ? cred.asr_extra : null)) void onSave({ asr_extra: next });
  };

  return (
    <Collapsible.Root open={open} onOpenChange={setOpen}>
      <Collapsible.Trigger className="flex w-full cursor-default items-center justify-between gap-3 text-left select-none">
        <span className="text-xs font-medium text-foreground">高级参数</span>
        <CaretDown
          size={12}
          className={cn("text-muted-foreground transition-transform duration-200", open && "rotate-180")}
        />
      </Collapsible.Trigger>
      <Collapsible.Panel className="h-[var(--collapsible-panel-height)] overflow-hidden transition-[height] duration-200 ease-out data-[ending-style]:h-0 data-[starting-style]:h-0">
        <div className="space-y-2 pt-2.5">
          <Textarea
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={commit}
            spellCheck={false}
            aria-invalid={invalid}
            className={cn(
              "min-h-[180px] font-mono text-[11.5px] leading-[1.55]",
              invalid && "border-err/70 focus-visible:border-err/70 focus-visible:ring-err/20"
            )}
          />
          <div className="flex justify-end">
            <Button
              variant="ghost"
              size="sm"
              disabled={isDefault && parseAdvancedParams(draft) === parseAdvancedParams(defaults)}
              onClick={() => {
                setDraft(defaults);
                if (!isDefault) void onSave({ asr_extra: null });
              }}
            >
              恢复默认
            </Button>
          </div>
        </div>
      </Collapsible.Panel>
    </Collapsible.Root>
  );
}

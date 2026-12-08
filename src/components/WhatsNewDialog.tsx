import * as React from "react";
import { Sparkle } from "@phosphor-icons/react";
import { Button } from "@/components/ui/button";
import type { Release } from "@/lib/types";
import { notesSections } from "@/lib/updateStatus";

interface WhatsNewDialogProps {
  open: boolean;
  version: string;
  releases: Release[];
  onClose: () => void;
}

export function WhatsNewDialog({ open, version, releases, onClose }: WhatsNewDialogProps) {
  const dialogRef = React.useRef<HTMLDialogElement>(null);

  React.useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      // Focus the dialog itself, not the button: showModal() would otherwise focus
      // the button and draw its focus ring without any keyboard use.
      dialog.setAttribute("autofocus", "");
      dialog.showModal();
    }
    if (!open && dialog.open) dialog.close();
  }, [open]);

  const showVersionHeadings = releases.length > 1;

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby="whats-new-title"
      onClose={onClose}
      className="ns-dialog m-auto hidden w-[min(440px,calc(100vw-2rem))] max-h-[calc(100vh-2rem)] flex-col overflow-hidden rounded-2xl border border-line-2/90 bg-mod text-ink shadow-[0_24px_60px_-16px_rgba(0,0,0,0.35)] dark:shadow-[0_28px_70px_-16px_rgba(0,0,0,0.85)] outline-none open:flex"
    >
      <div className="flex items-center gap-2.5 border-b border-line px-4 py-3">
        <span className="inline-flex h-7 w-7 items-center justify-center rounded-lg border border-line bg-mod-2 text-acc">
          <Sparkle size={15} weight="duotone" />
        </span>
        <h1 id="whats-new-title" className="text-sm font-semibold tracking-[-0.01em] text-ink">
          已更新到 {version}
        </h1>
      </div>

      {releases.length > 0 ? (
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-4 py-4">
          {releases.map((r) => (
            <div key={r.version} className="space-y-3">
              {showVersionHeadings ? (
                <div className="text-xs font-semibold text-ink">{r.version}</div>
              ) : null}
              {notesSections(r.notes).map((s) => (
                <div key={s.title} className="space-y-1.5">
                  <div className="text-[11px] font-medium text-ink-3">{s.title}</div>
                  <ul className="space-y-1 text-[13px] leading-5 text-ink-2">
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
      ) : null}

      <div className="flex justify-end border-t border-line px-4 py-3">
        <Button variant="brand" size="sm" onClick={() => dialogRef.current?.close()}>
          知道了
        </Button>
      </div>
    </dialog>
  );
}

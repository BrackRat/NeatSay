import * as React from "react";
import { Button } from "@/components/ui/button";
import { buildChordBinding, type KeyEntry, sameHotkeyBinding } from "@/lib/hotkeys";
import { keymap } from "@/lib/platform";
import { setHotkeyCaptureMode } from "@/lib/tauri";
import type { HotkeyBinding } from "@/lib/types";
import { cn } from "@/lib/utils";

/** Preset hotkeys plus a "record your own" button that captures multi-key chords. */
export function HotkeyPicker({
  value,
  onChange,
  className,
}: {
  value: HotkeyBinding;
  onChange: (binding: HotkeyBinding) => void | Promise<void>;
  className?: string;
}) {
  const [capturing, setCapturing] = React.useState(false);
  const [liveLabel, setLiveLabel] = React.useState("");
  const heldKeysRef = React.useRef<Map<number, KeyEntry>>(new Map());
  const peakChordRef = React.useRef<KeyEntry[]>([]);
  const onChangeRef = React.useRef(onChange);
  onChangeRef.current = onChange;

  // Multi-key chord recorder: supports pure modifier chords like 右 Ctrl + 右 Shift
  React.useEffect(() => {
    heldKeysRef.current.clear();
    peakChordRef.current = [];
    setLiveLabel("");
    if (!capturing) return;

    // Pause the global hotkey so pressing it here doesn't start a dictation.
    setHotkeyCaptureMode(true);

    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setCapturing(false);
        return;
      }
      const entry = keymap().codeToVkAndLabel(e.code, e.key, e.keyCode);
      if (!entry) return;
      if (!heldKeysRef.current.has(entry.vk)) heldKeysRef.current.set(entry.vk, entry);
      const current = Array.from(heldKeysRef.current.values()).slice(0, 3);
      if (current.length >= peakChordRef.current.length) peakChordRef.current = current;
      const preview = buildChordBinding(peakChordRef.current);
      if (preview) setLiveLabel(preview.label);
    };

    const onKeyUp = async (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const entry = keymap().codeToVkAndLabel(e.code, e.key, e.keyCode);
      if (entry) heldKeysRef.current.delete(entry.vk);
      if (heldKeysRef.current.size === 0 && peakChordRef.current.length > 0) {
        const binding = buildChordBinding(peakChordRef.current);
        setCapturing(false);
        if (binding) await onChangeRef.current(binding);
      }
    };

    // Key-ups never arrive once focus leaves the window, so give up the capture.
    const onBlur = () => setCapturing(false);

    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("keyup", onKeyUp, true);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("keyup", onKeyUp, true);
      window.removeEventListener("blur", onBlur);
      setHotkeyCaptureMode(false);
    };
  }, [capturing]);

  return (
    <div className={cn("flex flex-wrap items-center gap-2", className)}>
      {keymap().presetHotkeys.map((preset) => {
        const selected = sameHotkeyBinding(value, preset);
        return (
          <button
            key={preset.label}
            type="button"
            onClick={() => onChange(preset)}
            className={cn(
              "cursor-default whitespace-nowrap rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors",
              selected
                ? "border-brand/60 bg-brand-soft/60 text-brand"
                : "border-border bg-background/60 text-foreground hover:bg-accent"
            )}
          >
            {preset.label}
          </button>
        );
      })}
      <Button
        variant={capturing ? "brand" : "outline"}
        size="sm"
        onClick={() => setCapturing((v) => !v)}
      >
        {capturing ? (liveLabel ? `${liveLabel}（松开确认）` : "按下组合键…") : "自定义"}
      </Button>
    </div>
  );
}

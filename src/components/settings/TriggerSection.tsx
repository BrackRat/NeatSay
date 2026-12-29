import * as React from "react";
import { Keyboard } from "@phosphor-icons/react";
import { toast } from "sonner";
import { HotkeyPicker } from "@/components/HotkeyPicker";
import { TriggerModeSwitch } from "@/components/TriggerModeSwitch";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Switch } from "@/components/ui/switch";
import { getBindingKeys, keyBelongsToHotkey } from "@/lib/hotkeys";
import { keymap } from "@/lib/platform";
import { setHotkeyCaptureMode } from "@/lib/tauri";
import type { AppConfig, FlipHotkey, HotkeyBinding } from "@/lib/types";
import { cn } from "@/lib/utils";

const FLIP_PRESETS: FlipHotkey[] = [
  { vk_code: 0xa1, label: "右 Shift" },
  { vk_code: 0x09, label: "Tab" },
  { vk_code: 0x14, label: "CapsLock" },
  { vk_code: 0xc0, label: "`" },
];

function validateFlipKey(vk: number, mainHotkey: HotkeyBinding): string | null {
  if (keyBelongsToHotkey(getBindingKeys(mainHotkey), vk)) {
    return "不能与主热键重复";
  }
  if (vk >= 0x31 && vk <= 0x34) {
    return "数字键 1–4 保留用于切换润色风格";
  }
  return null;
}

function FlipHotkeyPicker({
  value,
  mainHotkey,
  onChange,
}: {
  value: FlipHotkey;
  mainHotkey: HotkeyBinding;
  onChange: (next: FlipHotkey) => void | Promise<void>;
}) {
  const [capturing, setCapturing] = React.useState(false);
  const onChangeRef = React.useRef(onChange);
  onChangeRef.current = onChange;
  const mainHotkeyRef = React.useRef(mainHotkey);
  mainHotkeyRef.current = mainHotkey;

  React.useEffect(() => {
    if (!capturing) return;
    setHotkeyCaptureMode(true);

    const onKeyDown = async (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setCapturing(false);
        return;
      }
      if (e.repeat) return;
      const entry = keymap().codeToVkAndLabel(e.code, e.key, e.keyCode, e.location);
      if (!entry) return;
      setCapturing(false);
      const err = validateFlipKey(entry.vk, mainHotkeyRef.current);
      if (err) {
        toast.error(err);
        return;
      }
      await onChangeRef.current({ vk_code: entry.vk, label: entry.label });
    };

    const onBlur = () => setCapturing(false);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("blur", onBlur);
      setHotkeyCaptureMode(false);
    };
  }, [capturing]);

  return (
    <div className="flex flex-wrap items-center gap-2">
      {FLIP_PRESETS.map((preset) => {
        const selected = value.vk_code === preset.vk_code;
        return (
          <button
            key={preset.vk_code}
            type="button"
            onClick={() => {
              const err = validateFlipKey(preset.vk_code, mainHotkey);
              if (err) {
                toast.error(err);
                return;
              }
              void onChange(preset);
            }}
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
        {capturing ? "按下单个按键…" : "自定义"}
      </Button>
    </div>
  );
}

interface TriggerSectionProps {
  config: AppConfig;
  onSaveConfig: (next: AppConfig) => Promise<unknown>;
}

export function TriggerSection({ config, onSaveConfig }: TriggerSectionProps) {
  const flipHotkey = config.flip_hotkey ?? FLIP_PRESETS[0];
  return (
    <section className="space-y-3">
      <div className="flex items-center gap-2">
        <Keyboard size={16} className="text-ink-3" />
        <h2 className="text-sm font-semibold">触发方式</h2>
      </div>

      <Card className="p-4 space-y-4">
        <div className="flex items-center justify-between gap-4">
          <div>
            <div className="text-xs font-medium text-foreground">
              说话模式
            </div>
          </div>
          <TriggerModeSwitch
            value={config.trigger_mode}
            onChange={(mode) =>
              onSaveConfig({ ...config, trigger_mode: mode })
            }
          />
        </div>

        <div className="flex items-center justify-between gap-4">
          <div className="text-xs font-medium text-foreground">
            选中文字时口述修改
          </div>
          <Switch
            checked={config.rewrite_selection}
            onCheckedChange={(checked) =>
              onSaveConfig({ ...config, rewrite_selection: checked })
            }
            aria-label="选中文字时口述修改"
          />
        </div>

        {config.skip_polish ? null : (
          <div className="flex items-center justify-between gap-4">
            <div className="text-xs font-medium text-foreground">
              聆听时按 1–4 切换润色风格
            </div>
            <Switch
              checked={config.style_hotkeys_enabled}
              onCheckedChange={(checked) =>
                onSaveConfig({ ...config, style_hotkeys_enabled: checked })
              }
              aria-label="聆听时按 1–4 切换润色风格"
            />
          </div>
        )}

        <div className="space-y-2">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium text-foreground">
              热键
            </span>
            <span className="text-[11px] text-muted-foreground">
              当前：
              <kbd className="ml-1 rounded border border-border bg-background px-1.5 py-0.5 font-mono text-[11px] text-foreground">
                {config.hotkey.label}
              </kbd>
            </span>
          </div>

          <HotkeyPicker
            value={config.hotkey}
            onChange={async (binding) => {
              await onSaveConfig({ ...config, hotkey: binding });
              toast.success(`快捷键已设为「${binding.label}」`);
            }}
          />
        </div>

        <div className="space-y-2">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium text-foreground">
              听写 / Agent 切换键
            </span>
            <span className="text-[11px] text-muted-foreground">
              当前：
              <kbd className="ml-1 rounded border border-border bg-background px-1.5 py-0.5 font-mono text-[11px] text-foreground">
                {flipHotkey.label}
              </kbd>
            </span>
          </div>

          <FlipHotkeyPicker
            value={flipHotkey}
            mainHotkey={config.hotkey}
            onChange={async (next) => {
              await onSaveConfig({ ...config, flip_hotkey: next });
              toast.success(`切换键已设为「${next.label}」`);
            }}
          />
        </div>

      </Card>
    </section>
  );
}

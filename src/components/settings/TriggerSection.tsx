import { Keyboard } from "@phosphor-icons/react";
import { toast } from "sonner";
import { HotkeyPicker } from "@/components/HotkeyPicker";
import { TriggerModeSwitch } from "@/components/TriggerModeSwitch";
import { Card } from "@/components/ui/card";
import { Switch } from "@/components/ui/switch";
import type { AppConfig } from "@/lib/types";

interface TriggerSectionProps {
  config: AppConfig;
  onSaveConfig: (next: AppConfig) => Promise<unknown>;
}

export function TriggerSection({ config, onSaveConfig }: TriggerSectionProps) {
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

      </Card>
    </section>
  );
}

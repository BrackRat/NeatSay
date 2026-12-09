import * as React from "react";
import { Microphone } from "@phosphor-icons/react";
import { Card } from "@/components/ui/card";
import { Select } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { listMicrophones } from "@/lib/tauri";
import type { AppConfig, ThemeMode } from "@/lib/types";
import { cn } from "@/lib/utils";

interface DeviceSectionProps {
  config: AppConfig;
  microphones: string[];
  onSaveConfig: (next: AppConfig) => Promise<unknown>;
}

export function DeviceSection({ config, microphones: initialMics, onSaveConfig }: DeviceSectionProps) {
  const [microphones, setMicrophones] = React.useState<string[]>(initialMics);

  React.useEffect(() => {
    listMicrophones()
      .then((list) => {
        if (list.length > 0) setMicrophones(list);
      })
      .catch(() => {});
  }, []);

  const micOptions = [
    { value: "__default__", label: "系统默认麦克风" },
    ...microphones.map((name) => ({ value: name, label: name })),
  ];

  return (
    <section className="space-y-3">
      <div className="flex items-center gap-2">
        <Microphone size={16} className="text-ink-3" />
        <h2 className="text-sm font-semibold">设备与外观</h2>
      </div>

      <Card className="divide-y divide-border/70 px-4">
        <div className="flex items-center justify-between gap-4 py-3.5">
          <div>
            <div className="text-xs font-medium text-foreground">
              录音麦克风
            </div>
          </div>
          <div className="w-56">
            <Select
              value={config.microphone ?? "__default__"}
              onValueChange={(val) =>
                onSaveConfig({
                  ...config,
                  microphone: val === "__default__" ? null : val,
                })
              }
              options={micOptions}
            />
          </div>
        </div>

        <div className="flex items-center justify-between gap-4 py-3.5">
          <div>
            <div className="text-xs font-medium text-foreground">
              界面主题
            </div>
          </div>
          <div className="inline-flex gap-0.5 rounded-md bg-mod-2 p-0.5">
            {(
              [
                { id: "light", label: "浅色" },
                { id: "dark", label: "深色" },
                { id: "system", label: "跟随系统" },
              ] as { id: ThemeMode; label: string }[]
            ).map((t) => (
              <button
                key={t.id}
                type="button"
                onClick={() => onSaveConfig({ ...config, theme: t.id })}
                className={cn(
                  "cursor-default rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                  config.theme === t.id
                    ? "bg-mod text-ink shadow-[inset_0_0_0_1px_var(--line-2)]"
                    : "text-muted-foreground hover:text-foreground"
                )}
              >
                {t.label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center justify-between gap-4 py-3.5">
          <div>
            <div className="text-xs font-medium text-foreground">
              输入提示音
            </div>
          </div>
          <Switch
            checked={config.sound_cue}
            onCheckedChange={(checked) =>
              onSaveConfig({ ...config, sound_cue: checked })
            }
            aria-label="输入提示音"
          />
        </div>

        <div className="flex items-center justify-between gap-4 py-3.5">
          <div>
            <div className="text-xs font-medium text-foreground">
              开机自动启动
            </div>
          </div>
          <Switch
            checked={config.autostart}
            onCheckedChange={(checked) =>
              onSaveConfig({ ...config, autostart: checked })
            }
            aria-label="开机自动启动"
          />
        </div>
      </Card>
    </section>
  );
}

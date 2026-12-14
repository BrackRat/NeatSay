import * as React from "react";
import { Microphone } from "@phosphor-icons/react";
import { Card } from "@/components/ui/card";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Select } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { listMicrophones } from "@/lib/tauri";
import type { AppConfig, ThemeMode } from "@/lib/types";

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
          <SegmentedControl
            aria-label="界面主题"
            value={config.theme}
            onChange={(theme) => onSaveConfig({ ...config, theme })}
            options={
              [
                { value: "light", label: "浅色" },
                { value: "dark", label: "深色" },
                { value: "system", label: "跟随系统" },
              ] as { value: ThemeMode; label: string }[]
            }
          />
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
              录屏与截屏中隐藏悬浮条
            </div>
          </div>
          <Switch
            checked={config.hide_overlay_from_capture}
            onCheckedChange={(checked) =>
              onSaveConfig({ ...config, hide_overlay_from_capture: checked })
            }
            aria-label="录屏与截屏中隐藏悬浮条"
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

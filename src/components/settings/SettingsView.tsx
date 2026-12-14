import { Question } from "@phosphor-icons/react";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import type { AppConfig } from "@/lib/types";
import { AgentSection } from "./AgentSection";
import { AiServiceSection } from "./AiServiceSection";
import { DataSection } from "./DataSection";
import { DeviceSection } from "./DeviceSection";
import { TriggerSection } from "./TriggerSection";

interface SettingsViewProps {
  config: AppConfig;
  isReady: boolean;
  microphones: string[];
  historyCount: number;
  version?: string;
  hasUpdate?: boolean;
  onSaveConfig: (next: AppConfig) => Promise<{ ok: boolean; ready: boolean } | void>;
  onClearHistory: () => Promise<void>;
  onImportBackup: (json: string, includeHistory: boolean) => Promise<void>;
  /** Opens the first-run guide again, from its first step. */
  onReplayOnboarding: () => void;
  onOpenAbout: () => void;
}

export function SettingsView({
  config,
  isReady,
  microphones,
  historyCount,
  version,
  hasUpdate,
  onSaveConfig,
  onClearHistory,
  onImportBackup,
  onReplayOnboarding,
  onOpenAbout,
}: SettingsViewProps) {
  return (
    <div className="mx-auto flex w-full max-w-2xl flex-col gap-5 pb-12">
      <div className="flex h-8 items-center">
        <h1 className="text-xl font-semibold tracking-[-0.01em]">设置</h1>
      </div>

      <AiServiceSection config={config} isReady={isReady} onSaveConfig={onSaveConfig} />
      <TriggerSection config={config} onSaveConfig={onSaveConfig} />
      <AgentSection config={config} onSaveConfig={onSaveConfig} />
      <DeviceSection config={config} microphones={microphones} onSaveConfig={onSaveConfig} />
      <DataSection
        config={config}
        historyCount={historyCount}
        onSaveConfig={onSaveConfig}
        onClearHistory={onClearHistory}
        onImportBackup={onImportBackup}
      />

      <section className="space-y-3">
        <div className="flex items-center gap-2">
          <Question size={16} className="text-ink-3" />
          <h2 className="text-sm font-semibold">帮助</h2>
        </div>
        <Card className="divide-y divide-border/70 px-4">
          <div className="flex items-center justify-between gap-4 py-3.5">
            <div className="text-xs font-medium text-foreground">新手引导</div>
            <Button size="sm" variant="outline" onClick={onReplayOnboarding}>
              重新查看
            </Button>
          </div>
          <div className="flex items-center justify-between gap-4 py-3.5">
            <div className="flex items-center gap-2">
              <span className="text-xs font-medium text-foreground">关于 NeatSay</span>
              {version ? (
                <span className="font-mono text-[11px] tabular-nums text-ink-3">v{version}</span>
              ) : null}
              {hasUpdate ? <span className="h-1.5 w-1.5 rounded-full bg-acc" aria-hidden="true" /> : null}
            </div>
            <Button size="sm" variant="outline" onClick={onOpenAbout}>
              查看
            </Button>
          </div>
        </Card>
      </section>
    </div>
  );
}

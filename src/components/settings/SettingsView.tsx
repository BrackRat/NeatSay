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
  onSaveConfig: (next: AppConfig) => Promise<{ ok: boolean; ready: boolean } | void>;
  onClearHistory: () => Promise<void>;
  onImportBackup: (json: string, includeHistory: boolean) => Promise<void>;
}

export function SettingsView({
  config,
  isReady,
  microphones,
  historyCount,
  onSaveConfig,
  onClearHistory,
  onImportBackup,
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
    </div>
  );
}

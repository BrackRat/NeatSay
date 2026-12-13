import * as React from "react";
import { ArrowLeft } from "@phosphor-icons/react";
import { AgentList } from "@/components/agents/AgentList";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import type { AppConfig } from "@/lib/types";

/** First run: choose (and if needed prepare) the agent the hotkey hands tasks to. */
export function AgentBindStep({
  config,
  onSaveConfig,
  onBack,
  onContinue,
}: {
  config: AppConfig;
  onSaveConfig: (next: AppConfig) => Promise<void>;
  onBack: () => void;
  onContinue: () => void;
}) {
  const [ready, setReady] = React.useState(false);

  const next = async () => {
    // A ready default that was chosen earlier still needs agent mode on.
    if (ready && !config.agent_mode) await onSaveConfig({ ...config, agent_mode: true });
    onContinue();
  };

  return (
    <div className="space-y-4">
      <div className="text-center text-sm font-medium">Agent</div>
      <Card className="divide-y divide-border/70 px-4">
        <AgentList config={config} onSaveConfig={onSaveConfig} compact onDefaultReady={setReady} />
      </Card>
      <Button variant={ready ? "brand" : "outline"} onClick={() => void next()} className="h-10 w-full">
        {ready ? "继续" : "跳过"}
      </Button>
      <div className="flex justify-center">
        <button
          type="button"
          onClick={onBack}
          className="inline-flex items-center gap-1 text-[11px] text-muted-foreground transition-colors hover:text-foreground"
        >
          <ArrowLeft size={11} />
          返回
        </button>
      </div>
    </div>
  );
}

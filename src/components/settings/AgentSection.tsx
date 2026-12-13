import * as React from "react";
import { ChatCircleDots } from "@phosphor-icons/react";
import { AgentList } from "@/components/agents/AgentList";
import { Card } from "@/components/ui/card";
import { Switch } from "@/components/ui/switch";
import type { AppConfig } from "@/lib/types";

interface AgentSectionProps {
  config: AppConfig;
  onSaveConfig: (next: AppConfig) => Promise<unknown>;
}

export function AgentSection({ config, onSaveConfig }: AgentSectionProps) {
  const [defaultReady, setDefaultReady] = React.useState(false);

  return (
    <section className="space-y-3">
      <div className="flex items-center gap-2">
        <ChatCircleDots size={16} className="text-ink-3" />
        <h2 className="text-sm font-semibold">Agent</h2>
      </div>

      <Card className="divide-y divide-border/70 px-4">
        <div className="flex items-center justify-between gap-4 py-3.5">
          <div className="text-xs font-medium text-foreground">不在输入框时交给 Agent</div>
          <Switch
            checked={config.agent_mode}
            disabled={!config.agent_mode && !defaultReady}
            onCheckedChange={(checked) => onSaveConfig({ ...config, agent_mode: checked })}
            aria-label="不在输入框时交给 Agent"
          />
        </div>

        <div className="flex items-center justify-between gap-4 py-3.5">
          <div className="text-xs font-medium text-foreground">自动允许 Agent 的操作</div>
          <Switch
            checked={config.agent_auto_approve}
            onCheckedChange={(checked) => onSaveConfig({ ...config, agent_auto_approve: checked })}
            aria-label="自动允许 Agent 的操作"
          />
        </div>

        <AgentList config={config} onSaveConfig={onSaveConfig} onDefaultReady={setDefaultReady} />
      </Card>
    </section>
  );
}

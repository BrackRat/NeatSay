import * as React from "react";
import { setAppRule } from "@/lib/appRules";
import { ALL_POLISH_STYLES, styleTitle } from "@/lib/providers";
import { listRecentApps } from "@/lib/tauri";
import type { AppConfig, AppIdentity, PolishStyle } from "@/lib/types";
import { Select } from "@/components/ui/select";
import { AppIcon, useAppIcons } from "@/components/AppIcon";

const FOLLOW_DEFAULT = "__default__";
const ADD_PLACEHOLDER = "";

/**
 * "按应用": per-app polish style. Apps come from recent dictation history, so
 * users pick from what they actually use instead of typing exe names.
 */
export function AppStyleRules({
  config,
  onSaveConfig,
}: {
  config: AppConfig;
  onSaveConfig: (config: AppConfig) => unknown;
}) {
  const [recent, setRecent] = React.useState<AppIdentity[]>([]);
  const rules = config.app_style_rules ?? [];

  React.useEffect(() => {
    listRecentApps()
      .then(setRecent)
      .catch(() => setRecent([]));
  }, [rules.length]);

  const styleOptions = [
    { value: FOLLOW_DEFAULT, label: "跟随默认" },
    ...ALL_POLISH_STYLES.map((s) => ({ value: s, label: styleTitle(s, config.custom_style_name) })),
  ];
  const addable = recent.filter((a) => !rules.some((r) => r.exe === a.exe));
  const icons = useAppIcons([...rules.map((r) => r.exe), ...recent.map((a) => a.exe)]);

  const save = (app: AppIdentity, style: PolishStyle | null) =>
    onSaveConfig({ ...config, app_style_rules: setAppRule(rules, app, style) });

  return (
    <div className="space-y-2.5">
      <div>
        <div className="text-xs font-medium text-foreground">按应用</div>
        <div className="mt-0.5 text-[11px] text-muted-foreground">
          在这些应用里听写时自动使用对应风格
        </div>
      </div>

      {rules.map((rule) => (
        <div key={rule.exe} className="flex items-center justify-between gap-3">
          <span className="flex min-w-0 items-center gap-2 text-xs text-foreground" title={rule.exe}>
            <AppIcon src={icons[rule.exe]} name={rule.display_name} size={18} className="rounded" />
            <span className="truncate">{rule.display_name}</span>
          </span>
          <Select
            className="w-36 shrink-0"
            value={rule.style}
            onValueChange={(v) =>
              save(
                { exe: rule.exe, display_name: rule.display_name },
                v === FOLLOW_DEFAULT ? null : (v as PolishStyle)
              )
            }
            options={styleOptions}
          />
        </div>
      ))}

      {addable.length > 0 ? (
        <Select
          value={ADD_PLACEHOLDER}
          placeholder="添加应用"
          onValueChange={(exe) => {
            const app = addable.find((a) => a.exe === exe);
            if (app) save(app, config.polish_style);
          }}
          options={addable.map((a) => ({ value: a.exe, label: a.display_name }))}
        />
      ) : rules.length === 0 ? (
        <div className="text-[11px] text-muted-foreground">
          用 NeatSay 在其他应用里听写过之后，就可以在这里为它们选风格。
        </div>
      ) : null}
    </div>
  );
}

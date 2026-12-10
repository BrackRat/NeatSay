import * as React from "react";
import { Database } from "@phosphor-icons/react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { exportBackup } from "@/lib/tauri";
import type { AppConfig, BackupBundle } from "@/lib/types";
import { cn } from "@/lib/utils";

const RETENTION_OPTIONS: { days: number; label: string }[] = [
  { days: 7, label: "7天" },
  { days: 30, label: "30天" },
  { days: 90, label: "90天" },
  { days: 365, label: "1年" },
  { days: 0, label: "永久" },
];

async function saveJsonFile(filename: string, content: string): Promise<boolean> {
  const picker = (
    window as Window & {
      showSaveFilePicker?: (opts?: {
        suggestedName?: string;
        types?: { description?: string; accept: Record<string, string[]> }[];
      }) => Promise<{
        createWritable: () => Promise<{
          write: (data: string) => Promise<void>;
          close: () => Promise<void>;
        }>;
      }>;
    }
  ).showSaveFilePicker;

  if (typeof picker === "function") {
    try {
      const handle = await picker({
        suggestedName: filename,
        types: [{ description: "JSON", accept: { "application/json": [".json"] } }],
      });
      const writable = await handle.createWritable();
      await writable.write(content);
      await writable.close();
      return true;
    } catch (err) {
      if (err instanceof DOMException && err.name === "AbortError") {
        return false;
      }
    }
  }

  const blob = new Blob([content], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
  return true;
}

interface DataSectionProps {
  config: AppConfig;
  historyCount: number;
  onSaveConfig: (next: AppConfig) => Promise<unknown>;
  onClearHistory: () => Promise<void>;
  onImportBackup: (json: string, includeHistory: boolean) => Promise<void>;
}

export function DataSection({
  config,
  historyCount,
  onSaveConfig,
  onClearHistory,
  onImportBackup,
}: DataSectionProps) {
  const fileInputRef = React.useRef<HTMLInputElement>(null);
  const [exporting, setExporting] = React.useState(false);
  const [importing, setImporting] = React.useState(false);
  const [pendingImport, setPendingImport] = React.useState<{
    raw: string;
    historyCount: number;
  } | null>(null);
  const [confirmClearHistory, setConfirmClearHistory] = React.useState(false);

  const handleExport = async (includeHistory: boolean) => {
    setExporting(true);
    try {
      const json = await exportBackup(includeHistory);
      const dateStr = new Date().toISOString().slice(0, 10);
      const filename = includeHistory
        ? `neatsay-backup-full-${dateStr}.json`
        : `neatsay-config-${dateStr}.json`;
      const saved = await saveJsonFile(filename, json);
      if (saved) {
        toast.success(includeHistory ? "已导出配置与历史记录" : "已导出配置");
      }
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setExporting(false);
    }
  };

  const handleFilePicked = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    try {
      const raw = await file.text();
      const parsed = JSON.parse(raw) as Partial<BackupBundle>;
      if (
        !parsed ||
        typeof parsed !== "object" ||
        (parsed.version ?? 0) < 1 ||
        !parsed.config
      ) {
        toast.error("备份文件格式无效");
        return;
      }
      if (Array.isArray(parsed.history) && parsed.history.length > 0) {
        setPendingImport({ raw, historyCount: parsed.history.length });
        return;
      }
      setImporting(true);
      await onImportBackup(raw, false);
      toast.success("已导入配置");
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "读取备份失败");
    } finally {
      setImporting(false);
    }
  };

  const applyPendingImport = async (includeHistory: boolean) => {
    if (!pendingImport) return;
    setImporting(true);
    try {
      await onImportBackup(pendingImport.raw, includeHistory);
      setPendingImport(null);
      toast.success(includeHistory ? "已导入配置与历史记录" : "已导入配置");
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setImporting(false);
    }
  };

  return (
    <section className="space-y-3">
      <div className="flex items-center gap-2">
        <Database size={16} className="text-ink-3" />
        <h2 className="text-sm font-semibold">数据管理</h2>
      </div>

      <Card className="divide-y divide-border/70 px-4">
        <div className="flex items-center justify-between gap-4 py-3.5">
          <div className="text-xs font-medium text-foreground">
            历史保留时长
          </div>
          <div className="inline-flex gap-0.5 rounded-md bg-mod-2 p-0.5">
            {RETENTION_OPTIONS.map((opt) => (
              <button
                key={opt.days}
                type="button"
                onClick={() =>
                  onSaveConfig({ ...config, history_retention_days: opt.days })
                }
                className={cn(
                  "cursor-default rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                  config.history_retention_days === opt.days
                    ? "bg-mod text-ink shadow-[inset_0_0_0_1px_var(--line-2)]"
                    : "text-muted-foreground hover:text-foreground"
                )}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center justify-between gap-4 py-3.5">
          <div className="text-xs font-medium text-foreground">导出备份</div>
          <div className="flex items-center gap-1.5">
            <Button
              variant="outline"
              size="sm"
              disabled={exporting}
              onClick={() => handleExport(false)}
            >
              仅配置
            </Button>
            <Button
              variant="outline"
              size="sm"
              disabled={exporting}
              onClick={() => handleExport(true)}
            >
              配置和历史
            </Button>
          </div>
        </div>

        <div className="flex items-center justify-between gap-4 py-3.5">
          <div className="text-xs font-medium text-foreground">导入备份</div>
          <input
            ref={fileInputRef}
            type="file"
            accept=".json,application/json"
            className="hidden"
            onChange={handleFilePicked}
          />
          {pendingImport ? (
            <div className="flex items-center gap-1.5">
              <Button
                variant="outline"
                size="sm"
                disabled={importing}
                onClick={() => applyPendingImport(false)}
              >
                仅配置
              </Button>
              <Button
                variant="brand"
                size="sm"
                disabled={importing}
                onClick={() => applyPendingImport(true)}
              >
                配置和历史（{pendingImport.historyCount} 条）
              </Button>
              <Button
                variant="ghost"
                size="sm"
                disabled={importing}
                onClick={() => setPendingImport(null)}
              >
                取消
              </Button>
            </div>
          ) : (
            <Button
              variant="outline"
              size="sm"
              disabled={importing}
              onClick={() => fileInputRef.current?.click()}
            >
              {importing ? "导入中" : "选择文件"}
            </Button>
          )}
        </div>

        <div className="flex items-center justify-between gap-4 py-3.5">
          <div className="flex items-baseline gap-2">
            <span className="text-xs font-medium text-foreground">
              历史记录
            </span>
            {historyCount > 0 ? (
              <span className="font-mono text-[11px] text-ink-3">
                {historyCount} 条
              </span>
            ) : null}
          </div>
          {confirmClearHistory ? (
            <div className="flex items-center gap-1.5">
              <Button
                variant="destructive"
                size="sm"
                onClick={async () => {
                  await onClearHistory();
                  setConfirmClearHistory(false);
                  toast.success("已清空全部历史记录");
                }}
              >
                确认清空
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setConfirmClearHistory(false)}
              >
                取消
              </Button>
            </div>
          ) : (
            <Button
              variant="outline"
              size="sm"
              disabled={historyCount === 0}
              onClick={() => setConfirmClearHistory(true)}
              className="border-err/40 text-err hover:border-err/60 hover:bg-err/10"
            >
              清空全部
            </Button>
          )}
        </div>
      </Card>
    </section>
  );
}

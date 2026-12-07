import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  DndContext,
  PointerSensor,
  KeyboardSensor,
  closestCenter,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import {
  SortableContext,
  rectSortingStrategy,
  sortableKeyboardCoordinates,
  useSortable,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { Copy, Plus, Trash, X } from "@phosphor-icons/react";
import { toast } from "sonner";
import { AppStyleRules } from "@/components/AppStyleRules";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { POLISH_STYLE_OPTIONS } from "@/lib/providers";
import {
  QUICK_COUNT,
  addStyle,
  affectedApps,
  deleteStyle,
  duplicateStyle,
  isBuiltin,
  moveStyle,
  styleName,
  updateStyle,
} from "@/lib/styleLibrary";
import type { AppConfig, PolishStyle, StyleDef } from "@/lib/types";
import { cn } from "@/lib/utils";

interface StylesViewProps {
  config: AppConfig;
  defaultPrompts: Record<PolishStyle, string>;
  onSaveConfig: (config: AppConfig) => Promise<void> | void;
  onOpenSettings: () => void;
}

/**
 * "风格": the style library as a card wall. The framed first row is the quick
 * switch (capsule picker, keys 1–4, tray); dragging a card in or out of it is
 * how a style gets there. Clicking a card opens its editor below the wall.
 */
export function StylesView({ config, defaultPrompts, onSaveConfig, onOpenSettings }: StylesViewProps) {
  // Local copy so a drag lands at once instead of after the save round trip.
  const [styles, setStyles] = React.useState<StyleDef[]>(config.styles);
  React.useEffect(() => setStyles(config.styles), [config.styles]);
  const [openId, setOpenId] = React.useState<PolishStyle | null>(null);
  const [noteDraft, setNoteDraft] = React.useState(config.custom_style_note);
  React.useEffect(() => setNoteDraft(config.custom_style_note), [config.custom_style_note]);

  const save = (next: AppConfig) => {
    setStyles(next.styles);
    return onSaveConfig(next);
  };

  const sensors = useSensors(
    // A few pixels of travel before a drag starts, so a click still opens the editor.
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates })
  );

  const onDragEnd = ({ active, over }: DragEndEvent) => {
    if (!over || active.id === over.id) return;
    const to = styles.findIndex((s) => s.id === over.id);
    if (to < 0) return;
    void save({ ...config, styles: moveStyle(styles, String(active.id), to) });
  };

  const quick = styles.slice(0, QUICK_COUNT);
  const rest = styles.slice(QUICK_COUNT);
  const open = openId ? styles.find((s) => s.id === openId) ?? null : null;

  const handleAdd = () => {
    const { styles: next, id } = addStyle(styles, Date.now());
    void save({ ...config, styles: next });
    setOpenId(id);
  };

  const card = (s: StyleDef, index: number) => (
    <SortableStyleCard
      key={s.id}
      style={s}
      slot={index < QUICK_COUNT ? index + 1 : null}
      isDefault={s.id === config.polish_style}
      isOpen={s.id === openId}
      onClick={() => setOpenId((cur) => (cur === s.id ? null : s.id))}
    />
  );

  return (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-3.5 pb-10">
      <div className="flex h-8 items-center justify-between">
        <h1 className="text-xl font-semibold tracking-[-0.01em]">润色风格</h1>
      </div>

      {config.skip_polish ? (
        <Card className="flex items-center justify-between gap-3 px-4 py-3 text-xs">
          <span className="text-ink-2">已关闭文字整理，这里的风格暂时不会生效。</span>
          <Button variant="outline" size="sm" onClick={onOpenSettings}>
            去设置打开
          </Button>
        </Card>
      ) : null}

      <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={onDragEnd}>
        <SortableContext items={styles.map((s) => s.id)} strategy={rectSortingStrategy}>
          <div className="rounded-2xl border border-dashed border-acc/35 bg-acc-soft/30 p-2.5">
            <div className="mb-2 flex items-baseline justify-between px-1">
              <span className="text-[11.5px] font-medium text-ink-2">快捷切换</span>
              <span className="text-[11px] text-ink-3">胶囊悬停 · 聆听时按 1–4 · 托盘菜单</span>
            </div>
            <div className="grid grid-cols-4 gap-2.5">{quick.map((s, i) => card(s, i))}</div>
          </div>

          <div className="grid grid-cols-4 gap-2.5 px-2.5">
            {rest.map((s, i) => card(s, i + QUICK_COUNT))}
            <button
              type="button"
              onClick={handleAdd}
              className="flex min-h-[112px] cursor-default flex-col items-center justify-center gap-1.5 rounded-xl border border-dashed border-line-2 text-xs text-ink-3 transition-colors hover:border-acc/50 hover:bg-mod-2/50 hover:text-ink"
            >
              <Plus size={16} />
              新建风格
            </button>
          </div>
        </SortableContext>
      </DndContext>

      <p className="px-1 text-[11px] text-ink-3">拖动卡片调整顺序，拖进上面的框里就能用 1–4 快速切换。</p>

      <AnimatePresence initial={false}>
        {open ? (
          <motion.div
            key={open.id}
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.16, ease: [0.2, 0, 0, 1] }}
          >
            <StyleEditor
              key={open.id}
              style={open}
              config={{ ...config, styles }}
              defaultPrompt={defaultPrompts[open.id] ?? ""}
              onSave={save}
              onClose={() => setOpenId(null)}
              onOpen={setOpenId}
            />
          </motion.div>
        ) : null}
      </AnimatePresence>

      {config.skip_polish ? null : (
        <Card className="p-4">
          <AppStyleRules config={{ ...config, styles }} onSaveConfig={(c) => void save(c)} />
        </Card>
      )}

      <Card className="space-y-2 p-4">
        <div>
          <div className="text-xs font-medium text-foreground">补充偏好（可选）</div>
          <div className="mt-0.5 text-[11px] text-muted-foreground">对所有风格都生效</div>
        </div>
        <Textarea
          value={noteDraft}
          onChange={(e) => setNoteDraft(e.target.value)}
          onBlur={() => {
            if (noteDraft !== config.custom_style_note) {
              void save({ ...config, styles, custom_style_note: noteDraft });
            }
          }}
          placeholder="如：中英文之间加空格"
          className="min-h-[70px] text-xs"
        />
      </Card>
    </div>
  );
}

function SortableStyleCard({
  style,
  slot,
  isDefault,
  isOpen,
  onClick,
}: {
  style: StyleDef;
  slot: number | null;
  isDefault: boolean;
  isOpen: boolean;
  onClick: () => void;
}) {
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({
    id: style.id,
  });
  const builtin = isBuiltin(style.id);
  const example = POLISH_STYLE_OPTIONS.find((o) => o.id === style.id);
  const firstLine = style.prompt.trim().split("\n")[0]?.trim() ?? "";

  return (
    <button
      ref={setNodeRef}
      type="button"
      onClick={onClick}
      style={{ transform: CSS.Transform.toString(transform), transition }}
      {...attributes}
      {...listeners}
      className={cn(
        "relative flex min-h-[112px] cursor-default touch-none flex-col items-start rounded-xl border bg-mod p-2.5 text-left transition-[border-color,box-shadow,background-color]",
        isOpen
          ? "border-acc shadow-[inset_0_0_0_1px_var(--acc)]"
          : "border-line/90 shadow-[0_1px_2px_rgba(0,0,0,0.04)] hover:bg-mod-2/60",
        isDragging && "z-10 cursor-grabbing shadow-[0_8px_24px_rgba(0,0,0,0.18)]"
      )}
    >
      <span className="flex w-full items-center gap-1.5">
        {slot ? (
          <span className="inline-flex h-4 w-4 shrink-0 items-center justify-center rounded bg-line/80 text-[10px] font-semibold text-ink-2">
            {slot}
          </span>
        ) : null}
        <span className="min-w-0 flex-1 truncate text-xs font-semibold text-foreground">
          {styleName([style], style.id)}
        </span>
        {isDefault ? (
          <Badge variant="warning" className="h-4 px-1.5 text-[10px]">
            默认
          </Badge>
        ) : null}
      </span>
      <span className="mt-1 h-4 text-[10px] text-ink-3">
        {builtin ? (style.prompt.trim() ? "已修改" : "") : "自定义"}
      </span>
      <span className="mt-1 w-full flex-1 rounded-lg border border-line/60 bg-bg/60 p-1.5 text-[10.5px] leading-relaxed">
        {builtin && example ? (
          <>
            <span className="line-clamp-1 text-ink-3 line-through decoration-ink-3/40">
              {example.exampleBefore}
            </span>
            <span className="mt-0.5 line-clamp-2 whitespace-pre-line font-medium text-ink">
              {example.exampleAfter}
            </span>
          </>
        ) : firstLine ? (
          <span className="line-clamp-3 text-ink-2">{firstLine}</span>
        ) : (
          <span className="text-ink-4">还没写提示词</span>
        )}
      </span>
    </button>
  );
}

function StyleEditor({
  style,
  config,
  defaultPrompt,
  onSave,
  onClose,
  onOpen,
}: {
  style: StyleDef;
  config: AppConfig;
  defaultPrompt: string;
  onSave: (config: AppConfig) => Promise<void> | void;
  onClose: () => void;
  onOpen: (id: PolishStyle) => void;
}) {
  const builtin = isBuiltin(style.id);
  const effectivePrompt = builtin ? style.prompt.trim() || defaultPrompt : style.prompt;
  const [nameDraft, setNameDraft] = React.useState(style.name);
  const [promptDraft, setPromptDraft] = React.useState(effectivePrompt);
  const [confirmDelete, setConfirmDelete] = React.useState(false);
  const nameRef = React.useRef<HTMLInputElement>(null);

  // A style just created opens with its name ready to type over.
  React.useEffect(() => {
    if (!builtin && style.name === "新风格" && !style.prompt) nameRef.current?.select();
    // Only when this editor first opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const isDefault = config.polish_style === style.id;
  const canReset = builtin && (style.prompt.trim() !== "" || promptDraft.trim() !== defaultPrompt.trim());
  const apps = affectedApps(config, style.id);

  const savePrompt = () => {
    const trimmed = promptDraft.trim();
    const stored = builtin && (trimmed === "" || trimmed === defaultPrompt.trim()) ? "" : builtin ? promptDraft : trimmed;
    if (stored !== style.prompt) {
      void onSave({ ...config, styles: updateStyle(config.styles, style.id, { prompt: stored }) });
    }
  };

  const saveName = () => {
    const name = nameDraft.trim();
    if (name && name !== style.name) {
      void onSave({ ...config, styles: updateStyle(config.styles, style.id, { name }) });
    } else if (!name) {
      setNameDraft(style.name);
    }
  };

  return (
    <Card className="space-y-3 p-4">
      <div className="flex items-center gap-2">
        {builtin ? (
          <div className="flex-1 text-sm font-semibold">{styleName(config.styles, style.id)}</div>
        ) : (
          <Input
            ref={nameRef}
            value={nameDraft}
            maxLength={12}
            onChange={(e) => setNameDraft(e.target.value)}
            onBlur={saveName}
            onKeyDown={(e) => {
              if (e.key === "Enter") e.currentTarget.blur();
            }}
            aria-label="风格名称"
            className="h-8 max-w-[220px] text-sm font-semibold"
          />
        )}
        <div className="ml-auto flex items-center gap-1.5">
          <Button
            variant={isDefault ? "secondary" : "outline"}
            size="sm"
            disabled={isDefault}
            onClick={() => {
              void onSave({ ...config, polish_style: style.id });
              toast.success(`默认风格已设为「${styleName(config.styles, style.id)}」`);
            }}
          >
            {isDefault ? "当前默认" : "设为默认"}
          </Button>
          <Button
            variant="outline"
            size="sm"
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => {
              const { styles, id } = duplicateStyle(config.styles, style.id, promptDraft, Date.now());
              void onSave({ ...config, styles });
              onOpen(id);
            }}
          >
            <Copy size={13} />
            复制为新风格
          </Button>
          {builtin ? null : (
            <Button variant="outline" size="sm" onClick={() => setConfirmDelete(true)} aria-label="删除风格">
              <Trash size={13} />
              删除
            </Button>
          )}
          <Button variant="ghost" size="icon" onClick={onClose} aria-label="收起">
            <X size={14} />
          </Button>
        </div>
      </div>

      {confirmDelete ? (
        <div className="flex items-center justify-between gap-3 rounded-lg border border-err/30 bg-err/5 px-3 py-2 text-xs">
          <span className="text-ink-2">
            删除「{styleName(config.styles, style.id)}」？
            {isDefault ? "默认风格会改回「自然书面」。" : ""}
            {apps.length > 0 ? `${apps.join("、")} 将不再自动使用它。` : ""}
          </span>
          <span className="flex shrink-0 gap-1.5">
            <Button
              variant="destructive"
              size="sm"
              onClick={() => {
                void onSave(deleteStyle(config, style.id));
                onClose();
              }}
            >
              确认删除
            </Button>
            <Button variant="ghost" size="sm" onClick={() => setConfirmDelete(false)}>
              取消
            </Button>
          </span>
        </div>
      ) : null}

      <Textarea
        value={promptDraft}
        onChange={(e) => setPromptDraft(e.target.value)}
        onBlur={savePrompt}
        placeholder={builtin ? "" : "描述你想要的整理方式，比如：整理成礼貌的邮件，称呼用“您”"}
        aria-label="风格提示词"
        className={cn("leading-relaxed", builtin ? "min-h-[168px] font-mono text-[11.5px]" : "min-h-[120px] text-xs")}
      />
      {builtin ? (
        <div className="flex items-center justify-between text-[11px] text-ink-3">
          <span>{style.prompt.trim() ? "已修改默认提示词" : "这是默认提示词，可以直接修改"}</span>
          {canReset ? (
            <Button
              variant="outline"
              size="sm"
              // Fire before the textarea's blur-save so the reset wins.
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => {
                setPromptDraft(defaultPrompt);
                void onSave({ ...config, styles: updateStyle(config.styles, style.id, { prompt: "" }) });
                toast.success("已恢复默认提示词");
              }}
            >
              恢复默认
            </Button>
          ) : null}
        </div>
      ) : (
        <div className="text-[11px] text-ink-3">只写你想要的效果就行，NeatSay 会自动加上“只整理、不回答”的保护。</div>
      )}
    </Card>
  );
}

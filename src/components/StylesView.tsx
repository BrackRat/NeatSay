import * as React from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "motion/react";
import {
  DndContext,
  DragOverlay,
  PointerSensor,
  KeyboardSensor,
  closestCenter,
  pointerWithin,
  rectIntersection,
  useDroppable,
  useSensor,
  useSensors,
  type CollisionDetection,
  type DragEndEvent,
  type DragOverEvent,
  type DragStartEvent,
  type Modifier,
} from "@dnd-kit/core";
import {
  SortableContext,
  rectSortingStrategy,
  sortableKeyboardCoordinates,
  useSortable,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { Copy, DotsSixVertical, Plus, Trash, X } from "@phosphor-icons/react";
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
  effectiveQuickCount,
  isBuiltin,
  reorderStyle,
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

const CONTAINER_IDS = new Set(["quick", "rest"]);

/**
 * "风格": the style library as a card wall. The framed first row is the quick
 * switch (capsule picker, keys 1–4, tray); dragging a card in or out of it is
 * how a style enters or leaves quick switch. Clicking a card opens its editor below the wall.
 */
export function StylesView({ config, defaultPrompts, onSaveConfig, onOpenSettings }: StylesViewProps) {
  // Local copy so a drag lands at once instead of after the save round trip.
  const [styles, setStyles] = React.useState<StyleDef[]>(config.styles);
  const [quickCount, setQuickCount] = React.useState<number>(config.quick_count ?? QUICK_COUNT);
  React.useEffect(() => {
    setStyles(config.styles);
    setQuickCount(config.quick_count ?? QUICK_COUNT);
  }, [config.styles, config.quick_count]);
  const [openId, setOpenId] = React.useState<PolishStyle | null>(null);
  const [noteDraft, setNoteDraft] = React.useState(config.custom_style_note);
  React.useEffect(() => setNoteDraft(config.custom_style_note), [config.custom_style_note]);
  const [activeId, setActiveId] = React.useState<PolishStyle | null>(null);
  const [overId, setOverId] = React.useState<string | null>(null);
  const wallRef = React.useRef<HTMLDivElement>(null);

  const save = (next: AppConfig) => {
    setStyles(next.styles);
    setQuickCount(next.quick_count ?? QUICK_COUNT);
    return onSaveConfig(next);
  };

  const sensors = useSensors(
    // A few pixels of travel before a drag starts, so a click still opens the editor.
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates })
  );

  const qCount = effectiveQuickCount(styles, quickCount);
  const quick = styles.slice(0, qCount);
  const rest = styles.slice(qCount);
  const quickIds = quick.map((s) => s.id);
  const restIds = rest.map((s) => s.id);

  const containerOf = (id: string | null): "quick" | "rest" | null => {
    if (!id) return null;
    if (id === "quick" || quickIds.includes(id)) return "quick";
    if (id === "rest" || restIds.includes(id)) return "rest";
    return null;
  };

  const restrictDrag: Modifier = ({ draggingNodeRect, scrollableAncestorRects, windowRect, transform }) => {
    if (!draggingNodeRect) return transform;
    const boundsX = wallRef.current?.getBoundingClientRect() ?? scrollableAncestorRects[0] ?? windowRect;
    const boundsY = scrollableAncestorRects[0] ?? windowRect;
    let { x, y } = transform;
    if (boundsX) {
      const minX = boundsX.left - draggingNodeRect.left;
      const maxX = boundsX.right - draggingNodeRect.right;
      x = Math.min(Math.max(x, minX), Math.max(minX, maxX));
    }
    if (boundsY) {
      const minY = boundsY.top - draggingNodeRect.top;
      const maxY = boundsY.bottom - draggingNodeRect.bottom;
      y = Math.min(Math.max(y, minY), Math.max(minY, maxY));
    }
    return { ...transform, x, y };
  };

  const collisionDetection: CollisionDetection = (args) => {
    const pointerHits = pointerWithin(args);
    const hits = pointerHits.length > 0 ? pointerHits : rectIntersection(args);

    if (hits.length > 0) {
      const cardHits = hits.filter((h) => !CONTAINER_IDS.has(String(h.id)));
      if (cardHits.length > 0) return cardHits;

      const containerHit = hits[0];
      const containerId = String(containerHit.id);
      const ids = containerId === "quick" ? quickIds : restIds;
      if (ids.length > 0 && args.pointerCoordinates) {
        const lastRect = args.droppableRects.get(ids[ids.length - 1]);
        const { x, y } = args.pointerCoordinates;
        if (lastRect && y <= lastRect.bottom && (y < lastRect.top || x <= lastRect.right)) {
          const scoped = args.droppableContainers.filter((c) => ids.includes(String(c.id)));
          const nearest = closestCenter({ ...args, droppableContainers: scoped });
          if (nearest.length > 0) return nearest;
        }
      }
      return [containerHit];
    }

    if (args.pointerCoordinates) {
      const quickRect = args.droppableRects.get("quick");
      const restRect = args.droppableRects.get("rest");
      const { y } = args.pointerCoordinates;
      if (quickRect && y <= quickRect.bottom) {
        const scoped = args.droppableContainers.filter((c) => quickIds.includes(String(c.id)));
        return scoped.length > 0 ? closestCenter({ ...args, droppableContainers: scoped }) : [{ id: "quick" }];
      }
      if (restRect && y > (quickRect?.bottom ?? 0)) {
        if (restIds.length > 0) {
          const lastRect = args.droppableRects.get(restIds[restIds.length - 1]);
          if (lastRect && y <= lastRect.bottom) {
            const scoped = args.droppableContainers.filter((c) => restIds.includes(String(c.id)));
            const nearest = closestCenter({ ...args, droppableContainers: scoped });
            if (nearest.length > 0) return nearest;
          }
        }
        return [{ id: "rest" }];
      }
    }

    return closestCenter(args);
  };

  const onDragStart = ({ active }: DragStartEvent) => {
    const id = String(active.id);
    setActiveId(id);
    setOverId(id);
  };

  const onDragOver = ({ over }: DragOverEvent) => {
    setOverId(over ? String(over.id) : null);
  };

  const clearDrag = () => {
    setActiveId(null);
    setOverId(null);
  };

  const onDragEnd = ({ active, over }: DragEndEvent) => {
    clearDrag();
    if (!over) return;
    const actId = String(active.id);
    const ovId = String(over.id);
    const targetContainer = containerOf(ovId);
    if (!targetContainer) return;

    const overCardId = CONTAINER_IDS.has(ovId) ? undefined : ovId;
    if (overCardId === actId) return;

    const next = reorderStyle(styles, quickCount, actId, {
      container: targetContainer,
      overId: overCardId,
    });
    if (next.quick_count !== quickCount || next.styles.some((s, i) => s.id !== styles[i]?.id)) {
      void save({ ...config, styles: next.styles, quick_count: next.quick_count });
    }
  };

  const activeIndex = activeId ? styles.findIndex((s) => s.id === activeId) : -1;
  const activeStyle = activeIndex >= 0 ? styles[activeIndex] : null;
  const activeInQuick = activeId ? quickIds.includes(activeId) : false;
  const overContainer = containerOf(overId);
  const open = openId ? styles.find((s) => s.id === openId) ?? null : null;

  const handleAdd = () => {
    const { styles: next, id } = addStyle(styles, Date.now());
    void save({ ...config, styles: next, quick_count: quickCount });
    setOpenId(id);
  };

  const card = (s: StyleDef, index: number) => (
    <SortableStyleCard
      key={s.id}
      style={s}
      slot={index < qCount ? index + 1 : null}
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

      <div ref={wallRef} className="flex flex-col gap-3.5">
        <DndContext
          sensors={sensors}
          collisionDetection={collisionDetection}
          modifiers={[restrictDrag]}
          autoScroll={{ threshold: { x: 0, y: 0.2 } }}
          onDragStart={onDragStart}
          onDragOver={onDragOver}
          onDragEnd={onDragEnd}
          onDragCancel={clearDrag}
        >
          <DroppableSection
            id="quick"
            className={cn(
              "rounded-2xl border border-dashed p-2.5 transition-colors",
              activeId && !activeInQuick && overContainer === "quick"
                ? "border-acc bg-acc-soft/55"
                : "border-acc/35 bg-acc-soft/30"
            )}
          >
            <div className="mb-2 px-1 text-[11.5px] font-medium text-ink-2">快捷切换</div>
            <SortableContext id="quick" items={quickIds} strategy={rectSortingStrategy}>
              <div className="grid min-h-[112px] grid-cols-4 gap-2.5">
                {quick.map((s, i) => card(s, i))}
              </div>
            </SortableContext>
          </DroppableSection>

          <DroppableSection
            id="rest"
            className={cn(
              "rounded-2xl border border-dashed p-2.5 transition-colors",
              activeId && activeInQuick
                ? overContainer === "rest"
                  ? "border-acc/60 bg-acc-soft/20"
                  : "border-line-2/80"
                : "border-transparent"
            )}
          >
            <SortableContext id="rest" items={restIds} strategy={rectSortingStrategy}>
              <div className="grid grid-cols-4 gap-2.5">
                {rest.map((s, i) => card(s, i + qCount))}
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
          </DroppableSection>

          {createPortal(
            <DragOverlay>
              {activeStyle ? (
                <StyleCardFace
                  style={activeStyle}
                  slot={activeIndex < qCount ? activeIndex + 1 : null}
                  isDefault={activeStyle.id === config.polish_style}
                  isOpen={activeStyle.id === openId}
                  isOverlay
                  className="w-full"
                />
              ) : null}
            </DragOverlay>,
            document.body
          )}
        </DndContext>
      </div>

      <AnimatePresence initial={false}>
        {open ? (
          <motion.div
            key="editor"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.16, ease: [0.2, 0, 0, 1] }}
          >
            <StyleEditor
              key={open.id}
              style={open}
              config={{ ...config, styles, quick_count: quickCount }}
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
          <AppStyleRules
            config={{ ...config, styles, quick_count: quickCount }}
            onSaveConfig={(c) => void save(c)}
          />
        </Card>
      )}

      <Card className="space-y-2 p-4">
        <div className="text-xs font-medium text-foreground">补充偏好（可选）</div>
        <Textarea
          value={noteDraft}
          onChange={(e) => setNoteDraft(e.target.value)}
          onBlur={() => {
            if (noteDraft !== config.custom_style_note) {
              void save({ ...config, styles, quick_count: quickCount, custom_style_note: noteDraft });
            }
          }}
          placeholder="如：中英文之间加空格"
          className="min-h-[70px] text-xs"
        />
      </Card>
    </div>
  );
}

function DroppableSection({
  id,
  className,
  children,
}: {
  id: "quick" | "rest";
  className?: string;
  children: React.ReactNode;
}) {
  const { setNodeRef } = useDroppable({ id });
  return (
    <div ref={setNodeRef} className={className}>
      {children}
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

  return (
    <StyleCardFace
      ref={setNodeRef}
      style={style}
      slot={slot}
      isDefault={isDefault}
      isOpen={isOpen}
      isDragging={isDragging}
      onClick={onClick}
      inlineStyle={{ transform: CSS.Transform.toString(transform), transition }}
      {...attributes}
      {...listeners}
    />
  );
}

const StyleCardFace = React.forwardRef<
  HTMLButtonElement,
  {
    style: StyleDef;
    slot: number | null;
    isDefault: boolean;
    isOpen: boolean;
    isDragging?: boolean;
    isOverlay?: boolean;
    onClick?: () => void;
    inlineStyle?: React.CSSProperties;
    className?: string;
  } & Omit<React.ButtonHTMLAttributes<HTMLButtonElement>, "style" | "onClick" | "slot">
>(function StyleCardFace(
  { style, slot, isDefault, isOpen, isDragging, isOverlay, onClick, inlineStyle, className, ...rest },
  ref
) {
  const builtin = isBuiltin(style.id);
  const example = POLISH_STYLE_OPTIONS.find((o) => o.id === style.id);
  const firstLine = style.prompt.trim().split("\n")[0]?.trim() ?? "";

  return (
    <button
      ref={ref}
      type="button"
      onClick={onClick}
      style={inlineStyle}
      {...rest}
      className={cn(
        // The grip says "draggable"; the cursor stays the system arrow, as in a native app.
        // Hover only lifts the card, so its text stays crisp.
        "group relative flex min-h-[112px] cursor-default touch-none flex-col items-start rounded-xl border bg-mod p-2.5 text-left transition-[border-color,box-shadow]",
        isOpen
          ? "border-acc shadow-[inset_0_0_0_1px_var(--acc)]"
          : "border-line/90 shadow-[0_1px_2px_rgba(0,0,0,0.04)] hover:border-line-2 hover:shadow-[0_3px_10px_rgba(0,0,0,0.08)]",
        isDragging && "opacity-35",
        isOverlay && "z-10 shadow-[0_10px_28px_rgba(0,0,0,0.2)]",
        className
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
        <DotsSixVertical
          size={14}
          weight="bold"
          aria-hidden
          className={cn(
            "-mr-1 shrink-0 transition-colors",
            isDragging || isOverlay ? "text-ink-2" : "text-ink-4 group-hover:text-ink-2"
          )}
        />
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
});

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
          <div className="flex h-8 flex-1 items-center text-sm font-semibold">{styleName(config.styles, style.id)}</div>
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
        className={cn("h-[200px] resize-none leading-relaxed", builtin ? "font-mono text-[11.5px]" : "text-xs")}
      />
    </Card>
  );
}

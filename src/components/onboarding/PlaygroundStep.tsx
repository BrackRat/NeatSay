import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import { ArrowRight, CaretRight, Check } from "@phosphor-icons/react";
import { HotkeyPicker } from "@/components/HotkeyPicker";
import { TriggerModeSwitch } from "@/components/TriggerModeSwitch";
import { ChatStage, type Bubble } from "@/components/onboarding/playground/ChatStage";
import { FILES_START, FilesStage, type FilesState } from "@/components/onboarding/playground/FilesStage";
import { PlantStage } from "@/components/onboarding/playground/PlantStage";
import { ALU_CARD } from "@/lib/agentCard";
import {
  afterHeard,
  rewriteReady,
  AGENT_REPLY,
  beatId,
  EXAMPLES,
  frames,
  FRIEND_ASK,
  FRIEND_FIRST,
  FRIEND_TOM,
  matchExample,
  NEXT_BEAT_MS,
  PANEL_CLOSE_MS,
  pickPlant,
  SAY,
  scriptFor,
  STAGES,
  type Beat,
  type Stage,
} from "@/lib/rehearsal";
import { listenEvent, rehearsalClose, rehearsalShow, setRehearsal } from "@/lib/tauri";
import type { AppConfig, RehearsalHeard } from "@/lib/types";
import { cn } from "@/lib/utils";

/** Listens to a backend event; a listener that resolves after cleanup is removed at once. */
function useBackendEvent<T>(event: string, handler: (payload: T) => void) {
  const ref = React.useRef(handler);
  ref.current = handler;
  React.useEffect(() => {
    let live = true;
    let unlisten: (() => void) | undefined;
    void listenEvent<T>(event, (p) => ref.current(p)).then((u) => {
      if (live) unlisten = u;
      else u();
    });
    return () => {
      live = false;
      unlisten?.();
    };
  }, [event]);
}

function Key({ live, children }: { live?: boolean; children: React.ReactNode }) {
  return (
    <span
      className={cn(
        "mx-1 inline-flex h-6 items-center rounded-md border border-b-2 px-[7px] align-middle font-mono text-xs font-semibold transition-colors",
        live ? "border-acc bg-acc text-white" : "border-border bg-card text-foreground"
      )}
    >
      {children}
    </span>
  );
}

function Say({ children }: { children: React.ReactNode }) {
  return <span className="text-acc">「{children}」</span>;
}

/** A task as numbered steps: done ones are ticked, the current one is lit. */
function Steps({ steps, active }: { steps: React.ReactNode[]; active: number[] }) {
  const first = Math.min(...active);
  return (
    <div className="flex flex-wrap items-center justify-center gap-x-1.5 gap-y-1.5">
      {steps.map((step, i) => {
        const done = i < first;
        const on = active.includes(i);
        return (
          <React.Fragment key={i}>
            {i > 0 ? <CaretRight size={11} className="mx-0.5 text-muted-foreground/60" /> : null}
            <span
              className={cn(
                "flex items-center gap-1.5 rounded-lg px-2 py-1 transition-colors duration-200",
                on ? "bg-acc/10 text-foreground" : done ? "text-muted-foreground" : "text-muted-foreground/80"
              )}
            >
              <span
                className={cn(
                  "grid h-[18px] w-[18px] shrink-0 place-items-center rounded-full text-[10.5px] font-semibold transition-colors",
                  on ? "bg-acc text-white" : done ? "bg-acc/15 text-acc" : "border border-border text-muted-foreground"
                )}
              >
                {done ? <Check size={10} weight="bold" /> : i + 1}
              </span>
              <span className="flex items-center whitespace-nowrap">{step}</span>
            </span>
          </React.Fragment>
        );
      })}
    </div>
  );
}

/** The dictation capsule in miniature: black. */
function CapsuleGlyph() {
  return (
    <span className="inline-flex h-[18px] w-[34px] shrink-0 items-center justify-center gap-[3px] rounded-full bg-[#141517] shadow-[0_2px_6px_-2px_rgba(0,0,0,.5)]">
      {[0, 1, 2].map((i) => (
        <span key={i} className="h-[3px] w-[3px] rounded-full bg-white/85" />
      ))}
    </span>
  );
}

/** The agent card in miniature: white. */
function CardGlyph() {
  return (
    <span
      className="inline-flex h-[20px] w-[28px] shrink-0 flex-col justify-center gap-[3px] rounded-[5px] px-[5px]"
      style={{ background: ALU_CARD.bg, boxShadow: ALU_CARD.ring }}
    >
      <span className="h-[2px] w-3/4 rounded-full bg-[#141517]/70" />
      <span className="h-[2px] w-1/2 rounded-full bg-[#141517]/30" />
    </span>
  );
}

const MODE_GLYPH: Record<"dictate" | "flip" | "agent", React.ReactNode> = {
  dictate: <CapsuleGlyph />,
  flip: (
    <span className="flex items-center gap-1.5">
      <CapsuleGlyph />
      <ArrowRight size={12} className="text-muted-foreground" />
      <CardGlyph />
    </span>
  ),
  agent: <CardGlyph />,
};

/**
 * The onboarding playground, acted with the real hotkey. The chat teaches dictation,
 * rewriting a selection and handing a question to the agent (black capsule, then white
 * card); then pointing at a plant, then work in a file window. Presses are rehearsals
 * (see `dictation/rehearsal.rs`): nothing is pasted, and the agent's work is scripted.
 */
export function PlaygroundStep({
  config,
  onSaveConfig,
  onFinish,
}: {
  config: AppConfig;
  onSaveConfig: (next: AppConfig) => Promise<void>;
  onFinish: () => void;
}) {
  const [beat, setBeat] = React.useState<Beat>({ stage: "chat", phase: 0, done: [] });
  const [leaving, setLeaving] = React.useState(false);
  const [recording, setRecording] = React.useState(false);
  const [demo, setDemo] = React.useState(false);
  const [demoKey, setDemoKey] = React.useState(false);
  const [check, setCheck] = React.useState(false);
  const [files, setFiles] = React.useState<FilesState>(FILES_START);
  const [picked, setPicked] = React.useState<number | null>(null);
  const [bubbles, setBubbles] = React.useState<Bubble[]>([{ me: false, text: FRIEND_FIRST }]);
  const [box, setBox] = React.useState("");
  const [highlight, setHighlight] = React.useState(false);
  const [source, setSource] = React.useState<string | null>(null);
  const [editingHotkey, setEditingHotkey] = React.useState(false);
  /** The press being recorded has been flipped to the agent. */
  const [flipped, setFlipped] = React.useState(false);
  /** Bumped to show how to select the reply (the rewrite step). */
  const [selectDemo, setSelectDemo] = React.useState(0);
  const replaySelect = () => setSelectDemo((n) => n + 1);

  const beatRef = React.useRef(beat);
  beatRef.current = beat;
  const leavingRef = React.useRef(leaving);
  leavingRef.current = leaving;
  const demoRef = React.useRef(demo);
  demoRef.current = demo;
  const boxText = React.useRef(box);
  boxText.current = box;
  const boxRef = React.useRef<HTMLTextAreaElement | null>(null);
  /** The box's selection now, and as it was when the press started. */
  const selection = React.useRef<[number, number]>([0, 0]);
  const pressSelection = React.useRef<[number, number] | null>(null);
  const dwell = React.useRef([0, 0, 0]);
  const timers = React.useRef<number[]>([]);

  const clearTimers = () => {
    endRun(false);
    timers.current.forEach((t) => window.clearTimeout(t));
    timers.current = [];
  };
  const later = (ms: number, fn: () => void) => {
    timers.current.push(window.setTimeout(fn, ms));
  };
  /** The scripted run playing, if any: its frames, and how to finish it at once. */
  const run = React.useRef<{ timers: number[]; finish: () => void } | null>(null);
  /** A new press ends the run playing: its result lands now and its panel closes. */
  const endRun = (finish: boolean) => {
    const r = run.current;
    if (!r) return;
    run.current = null;
    r.timers.forEach((t) => window.clearTimeout(t));
    if (finish) r.finish();
    void rehearsalClose();
  };

  const id = beatId(beat);
  const rewriting = beat.stage === "chat" && beat.phase === 1;
  const sentSource = rewriting ? source : null;

  // The backend routes presses for the beat showing; nothing once the playground is left.
  React.useEffect(() => {
    void setRehearsal(leaving ? null : id, sentSource);
  }, [leaving, id, sentSource]);

  const live = React.useRef({ id, sentSource });
  live.current = { id, sentSource };
  React.useEffect(() => {
    const onVisibility = () =>
      void setRehearsal(document.hidden || leavingRef.current ? null : live.current.id, live.current.sentSource);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      clearTimers();
      void setRehearsal(null);
      void rehearsalClose();
    };
  }, []);

  // In the chat the reply box keeps focus, as a real chat app's would.
  React.useEffect(() => {
    if (beat.stage !== "chat") return;
    boxRef.current?.focus();
    const refocus = () => boxRef.current?.focus();
    window.addEventListener("focus", refocus);
    return () => window.removeEventListener("focus", refocus);
  }, [beat.stage]);

  useBackendEvent<boolean>("recording-state", (on) => {
    setRecording(on);
    if (!on) return;
    endRun(true);
    setFlipped(false);
    dwell.current = [0, 0, 0];
    const [s, e] = selection.current;
    pressSelection.current = rewriting && boxText.current.slice(s, e).trim() ? [s, e] : null;
  });

  const finish = () => {
    clearTimers();
    void rehearsalClose();
    setLeaving(true);
    onFinish();
  };

  const enter = (stage: Stage) => {
    clearTimers();
    void rehearsalClose();
    setCheck(false);
    setPicked(null);
    setBeat({ stage, phase: 0, done: [] });
    setDemo(stage === "plant");
  };

  const advance = () => {
    const next = STAGES[STAGES.indexOf(beatRef.current.stage) + 1];
    if (next) enter(next);
    else finish();
  };

  const onSelection = (start: number, end: number) => {
    selection.current = [start, end];
    const text = boxText.current.slice(start, end);
    setSource(text.trim() ? text : null);
  };

  const insertAtCursor = (text: string) => {
    const [s, e] = selection.current;
    const cur = boxText.current;
    const at = s === e && e <= cur.length ? e : cur.length;
    const next = cur.slice(0, at) + text + cur.slice(at);
    setBox(next);
    selection.current = [at + text.length, at + text.length];
    setSource(null);
  };

  /** What the agent's steps do to the scene. */
  const applyStage = (stage: Stage, example: number, step: number) => {
    if (stage === "chat" && step >= 1) setBox(AGENT_REPLY);
    if (stage !== "files") return;
    if (example === 0 && step >= 1) setFiles((f) => ({ ...f, converted: true, selected: f.moved ? f.selected : "shots" }));
    if (example === 1 && step >= 2) setFiles((f) => ({ ...f, long: true, selected: "long" }));
    if (example === 2 && step >= 1) setFiles((f) => ({ ...f, folder: true, moved: f.moved || step >= 2, selected: "folder" }));
  };

  const onHeard = (h: RehearsalHeard) => {
    const b = beatRef.current;
    if (leavingRef.current || h.beat !== beatId(b)) return;
    if (b.stage === "plant" && demoRef.current) return;
    const example = b.stage === "files" ? matchExample(h.text) : -1;
    const range = pressSelection.current;
    const canRewrite = rewriteReady(config);
    const r = afterHeard(b, h, { example, rewrote: range !== null, canRewrite });

    if (b.stage === "chat" && !r.run) {
      if (b.phase === 0 && !canRewrite) {
        // No text model to rewrite with: the reply is sent as it is, then the question.
        insertAtCursor(h.text);
        later(1100, () => {
          setBubbles((x) => [...x, { me: true, text: boxText.current }]);
          setBox("");
          selection.current = [0, 0];
        });
        later(2000, () => {
          setBubbles((x) => [...x, { me: false, text: FRIEND_ASK }]);
          setBeat(r.next);
        });
      } else if (b.phase === 0) {
        // The dictated reply lands in the box; then a reason to rewrite it.
        insertAtCursor(h.text);
        later(900, () => {
          setBubbles((x) => [...x, { me: false, text: FRIEND_TOM }]);
          setBeat(r.next);
        });
        // Then the move itself: the reply gets selected, as the user will do.
        later(2000, replaySelect);
      } else if (b.phase === 1 && range) {
        const [s, e] = range;
        const cur = boxText.current;
        const next = cur.slice(0, s) + h.text + cur.slice(e);
        setBox(next);
        selection.current = [s + h.text.length, s + h.text.length];
        setSource(null);
        setHighlight(true);
        later(900, () => setHighlight(false));
        // Sent, then a question the user can't answer from memory.
        later(1400, () => {
          setBubbles((x) => [...x, { me: true, text: next }]);
          setBox("");
          selection.current = [0, 0];
        });
        later(2300, () => {
          setBubbles((x) => [...x, { me: false, text: FRIEND_ASK }]);
          setBeat(r.next);
        });
      } else if (b.phase === 1) {
        // Said without a selection: nothing to rewrite, so show the selecting again.
        replaySelect();
      } else {
        insertAtCursor(h.text);
      }
      return;
    }
    if (!r.run) return;

    endRun(true);
    const plant = pickPlant(dwell.current);
    const fr = frames(scriptFor(b.stage, { example, plant }), h.text, h.agent_name);
    // Ticked as soon as it is heard, so a quick next press can't lose it.
    setBeat(r.next);
    const end = fr[fr.length - 1].at;
    const landed = () => {
      applyStage(b.stage, example, fr[fr.length - 1].stageStep);
      if (b.stage === "plant") setPicked(plant);
      if (r.advance) setCheck(true);
    };
    const timers = fr.map((f, i) =>
      window.setTimeout(() => {
        void rehearsalShow(f.view, i === 0);
        applyStage(b.stage, example, f.stageStep);
      }, f.at)
    );
    timers.push(window.setTimeout(landed, end));
    timers.push(window.setTimeout(() => endRun(false), end + PANEL_CLOSE_MS));
    run.current = { timers, finish: landed };
    if (r.advance) later(end + NEXT_BEAT_MS, advance);
  };
  useBackendEvent<RehearsalHeard>("rehearsal-heard", onHeard);
  useBackendEvent<boolean>("rehearsal-flipped", setFlipped);

  const hold = config.trigger_mode === "hold";
  const auto = config.trigger_mode === "auto";
  const press = (
    <>
      {hold ? "按住" : auto ? "短按或按住" : "按一下"}
      <Key live={recording || demoKey}>{config.hotkey.label}</Key>
    </>
  );
  const end = (
    <>
      {hold ? "松开" : auto ? "松开或再按" : "再按一下"}
      <Key>{config.hotkey.label}</Key>
    </>
  );
  const say = (text: string) => (
    <>
      说<Say>{text}</Say>
    </>
  );

  // The task as numbered steps; `active` lights up as the press goes.
  const task: { mode: keyof typeof MODE_GLYPH; steps: React.ReactNode[]; active: number[] } =
    beat.stage === "chat"
      ? beat.phase === 0
        ? { mode: "dictate", steps: [press, say(SAY.reply), end], active: recording ? [1] : [0] }
        : beat.phase === 1
          ? {
              mode: "dictate",
              steps: [<>选中输入框里的话</>, press, say(SAY.rewrite), end],
              active: recording ? [2] : source ? [1] : [0],
            }
          : {
              mode: "flip",
              steps: [
                press,
                <>
                  {hold ? "不松手，" : ""}轻点<Key live={recording && flipped}>{config.flip_hotkey?.label || "右 Shift"}</Key>
                </>,
                say(SAY.agent),
                end,
              ],
              active: recording ? (flipped ? [2] : [1]) : [0],
            }
      : beat.stage === "plant"
        ? { mode: "agent", steps: [press, <>指着一盆植物</>, say(SAY.plant), end], active: recording || demoKey ? [1, 2] : [0] }
        : { mode: "agent", steps: [press, <>说下面任意一句</>, end], active: recording ? [1] : [0] };

  const stageIndex = STAGES.indexOf(beat.stage);
  const last = beat.stage === "files";

  return (
    <div className="flex h-full w-full flex-col pt-10">
      <div className="flex h-8 items-center justify-between px-6">
        <div className="flex items-center gap-1.5">
          {STAGES.map((s, i) => (
            <span
              key={s}
              className={cn(
                "h-1.5 rounded-[1px] transition-all duration-300",
                i === stageIndex ? "w-6 bg-brand" : i < stageIndex ? "w-1.5 bg-brand/50" : "w-1.5 bg-border"
              )}
            />
          ))}
        </div>
        <button
          type="button"
          onClick={advance}
          className="text-xs text-muted-foreground transition-colors hover:text-foreground"
        >
          {last && beat.done.length > 0 ? "完成" : "跳过"}
        </button>
      </div>

      <div className="flex min-h-[62px] flex-col items-center justify-center gap-2.5 py-3">
        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            key={`${beat.stage}-${beat.phase}`}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.25 }}
            className="flex items-center gap-3 text-[14.5px] font-medium"
          >
            {MODE_GLYPH[task.mode]}
            <Steps steps={task.steps} active={task.active} />
          </motion.div>
        </AnimatePresence>
        {beat.stage === "chat" && beat.phase === 0 ? (
          <div className="flex flex-col items-center gap-2">
            <div className="flex items-center gap-3">
              <TriggerModeSwitch
                value={config.trigger_mode}
                onChange={async (mode) => {
                  await onSaveConfig({ ...config, trigger_mode: mode });
                  boxRef.current?.focus();
                }}
              />
              <button
                type="button"
                onClick={() => setEditingHotkey((v) => !v)}
                className="text-[11px] text-muted-foreground transition-colors hover:text-foreground"
              >
                {editingHotkey ? "收起" : "更换快捷键"}
              </button>
            </div>
            <AnimatePresence initial={false}>
              {editingHotkey ? (
                <motion.div
                  initial={{ opacity: 0, height: 0 }}
                  animate={{ opacity: 1, height: "auto" }}
                  exit={{ opacity: 0, height: 0 }}
                  transition={{ duration: 0.18 }}
                  className="overflow-hidden"
                >
                  <HotkeyPicker
                    value={config.hotkey}
                    className="justify-center"
                    onChange={async (binding) => {
                      await onSaveConfig({ ...config, hotkey: binding });
                      setEditingHotkey(false);
                      boxRef.current?.focus();
                    }}
                  />
                </motion.div>
              ) : null}
            </AnimatePresence>
          </div>
        ) : null}
        {last ? (
          <div className="flex flex-wrap justify-center gap-2">
            {EXAMPLES.map((e, i) => {
              const done = beat.done.includes(i);
              return (
                <span
                  key={e.say}
                  className={cn(
                    "inline-flex items-center gap-1 rounded-full border px-[11px] py-[3px] text-[12.5px] font-medium transition-colors",
                    done ? "border-acc/40 text-acc" : "border-border text-muted-foreground"
                  )}
                >
                  {done ? <Check size={12} weight="bold" /> : null}「{e.say}」
                </span>
              );
            })}
          </div>
        ) : null}
      </div>

      <div className="relative mx-6 mb-6 flex-1 overflow-hidden rounded-[10px] border border-border">
        {beat.stage === "chat" ? (
          <ChatStage
            bubbles={bubbles}
            box={box}
            onBox={(t) => {
              setBox(t);
              boxText.current = t;
            }}
            onSelection={onSelection}
            boxRef={boxRef}
            highlight={highlight}
            selectDemo={selectDemo}
          />
        ) : beat.stage === "plant" ? (
          <PlantStage
            agentName="Agent"
            picked={picked}
            demo={demo}
            tracking={recording}
            onDemoKey={setDemoKey}
            onDemoDone={() => setDemo(false)}
            onDwell={(i, ms) => {
              dwell.current[i] += ms;
            }}
          />
        ) : (
          <FilesStage files={files} />
        )}
        <AnimatePresence>
          {check ? (
            <motion.div
              initial={{ opacity: 0, scale: 0.6 }}
              animate={{ opacity: 1, scale: 1 }}
              exit={{ opacity: 0 }}
              transition={{ type: "spring", stiffness: 420, damping: 18 }}
              className="pointer-events-none absolute inset-0 flex items-center justify-center"
            >
              <span className="grid h-14 w-14 place-items-center rounded-full bg-acc text-white shadow-[0_10px_30px_-10px_var(--acc)]">
                <Check size={26} weight="bold" />
              </span>
            </motion.div>
          ) : null}
        </AnimatePresence>
      </div>
    </div>
  );
}

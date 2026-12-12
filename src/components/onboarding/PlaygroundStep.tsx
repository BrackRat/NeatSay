import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check } from "@phosphor-icons/react";
import { Button } from "@/components/ui/button";
import { ChatStage, type Bubble } from "@/components/onboarding/playground/ChatStage";
import { DESK_START, DesktopStage, type DeskState } from "@/components/onboarding/playground/DesktopStage";
import { PlantStage } from "@/components/onboarding/playground/PlantStage";
import {
  afterHeard,
  BEAT3_REPLY,
  EXAMPLES,
  frames,
  matchExample,
  NEXT_BEAT_MS,
  PANEL_CLOSE_MS,
  pickPlant,
  scriptFor,
  type Beat,
} from "@/lib/rehearsal";
import { listenEvent, rehearsalClose, rehearsalShow, setRehearsal } from "@/lib/tauri";
import type { AppConfig, RehearsalHeard } from "@/lib/types";
import { cn } from "@/lib/utils";

const FRIEND_FIRST = "周六爬山还去吗？几点出发？";
const FRIEND_ASK = "太好了！那天会下雨吗？要带外套吗？";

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
        "inline-flex h-6 items-center rounded-md border border-b-2 px-[7px] font-mono text-xs font-semibold transition-colors",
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

/**
 * The onboarding playground: three staged beats the user acts in with the real hotkey.
 * Presses are rehearsals (see `dictation/rehearsal.rs`); the agent's work is scripted.
 */
export function PlaygroundStep({ config, onFinish }: { config: AppConfig; onFinish: () => void }) {
  const [beat, setBeat] = React.useState<Beat>({ beat: 1, phase: 0, done: [] });
  const [ended, setEnded] = React.useState(false);
  const [recording, setRecording] = React.useState(false);
  const [demo, setDemo] = React.useState(false);
  const [demoKey, setDemoKey] = React.useState(false);
  const [check, setCheck] = React.useState(false);
  const [desk, setDesk] = React.useState<DeskState>(DESK_START);
  const [picked, setPicked] = React.useState<number | null>(null);
  const [bubbles, setBubbles] = React.useState<Bubble[]>([{ me: false, text: FRIEND_FIRST }]);
  const [box, setBox] = React.useState("");
  const [agentName, setAgentName] = React.useState("Agent");

  const beatRef = React.useRef(beat);
  beatRef.current = beat;
  const endedRef = React.useRef(ended);
  endedRef.current = ended;
  const demoRef = React.useRef(demo);
  demoRef.current = demo;
  const dwell = React.useRef([0, 0, 0]);
  const timers = React.useRef<number[]>([]);

  const clearTimers = () => {
    timers.current.forEach((t) => window.clearTimeout(t));
    timers.current = [];
  };
  const later = (ms: number, fn: () => void) => {
    timers.current.push(window.setTimeout(fn, ms));
  };

  // The backend routes presses for the beat showing; nothing once the playground is left.
  React.useEffect(() => {
    void setRehearsal(ended ? null : beat.beat);
  }, [ended, beat.beat]);

  React.useEffect(() => {
    const onVisibility = () => void setRehearsal(document.hidden || endedRef.current ? null : beatRef.current.beat);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      clearTimers();
      void setRehearsal(null);
      void rehearsalClose();
    };
  }, []);

  useBackendEvent<boolean>("recording-state", (on) => {
    setRecording(on);
    if (on) dwell.current = [0, 0, 0];
  });

  const enter = (b: 1 | 2 | 3) => {
    clearTimers();
    void rehearsalClose();
    setCheck(false);
    setPicked(null);
    setBeat({ beat: b, phase: 0, done: [] });
    setDemo(b === 2);
  };

  const advance = () => {
    const b = beatRef.current.beat;
    if (b < 3) {
      enter((b + 1) as 2 | 3);
    } else {
      clearTimers();
      void rehearsalClose();
      setEnded(true);
    }
  };

  /** What the agent's steps do to the scene. */
  const applyStage = (b: 1 | 2 | 3, example: number, step: number) => {
    if (b === 1 && example === 0) setDesk((d) => ({ ...d, folder: d.folder || step >= 1, moved: d.moved || step >= 2 }));
    if (b === 1 && example === 1 && step >= 0) setDesk((d) => ({ ...d, weekly: true }));
    if (b === 1 && example === 2 && step >= 1) setDesk((d) => ({ ...d, mail: true }));
    if (b === 3 && step >= 1) setBox(BEAT3_REPLY);
  };

  const onHeard = (h: RehearsalHeard) => {
    const b = beatRef.current;
    if (endedRef.current || h.beat !== b.beat) return;
    if (b.beat === 2 && demoRef.current) return;
    setAgentName(h.agent_name);
    const example = b.beat === 1 ? matchExample(h.text) : -1;
    const r = afterHeard(b, h, example);

    if (b.beat === 3 && !r.run) {
      if (b.phase === 0) {
        // 3a: a reply worth dictating; then a question the user can't answer.
        setBox(h.text);
        later(500, () => {
          setBubbles((x) => [...x, { me: true, text: h.text }]);
          setBox("");
        });
        later(1300, () => {
          setBubbles((x) => [...x, { me: false, text: FRIEND_ASK }]);
          setBeat(r.next);
        });
      } else {
        setBox((x) => x + h.text);
      }
      return;
    }
    if (!r.run) return;

    clearTimers();
    const plant = pickPlant(dwell.current);
    const fr = frames(scriptFor(b.beat, { example, plant }), h.text, h.agent_name);
    // Ticked as soon as it is heard, so a quick next press can't lose it.
    setBeat(r.next);
    fr.forEach((f, i) => {
      later(f.at, () => {
        void rehearsalShow(f.view, i === 0);
        applyStage(b.beat, example, f.stageStep);
      });
    });
    const end = fr[fr.length - 1].at;
    later(end, () => {
      if (b.beat === 2) setPicked(plant);
      if (r.advance) setCheck(true);
    });
    later(end + PANEL_CLOSE_MS, () => void rehearsalClose());
    if (r.advance) later(end + NEXT_BEAT_MS, advance);
  };
  useBackendEvent<RehearsalHeard>("rehearsal-heard", onHeard);

  const verb = config.trigger_mode === "toggle" ? "按一下" : "按住";
  const key = <Key live={recording || demoKey}>{config.hotkey.label}</Key>;

  const task =
    beat.beat === 1 ? (
      <>{verb} {key}，让 Agent 做点什么</>
    ) : beat.beat === 2 ? (
      <>{verb} {key}，指着一盆植物问 <Say>这是什么</Say></>
    ) : beat.phase === 0 ? (
      <>{verb} {key} 回复他：你开车，八点去接他们</>
    ) : (
      <>
        再{verb} {key}，轻点{" "}
        <span className={cn("rounded-md", recording && "animate-pulse")}>
          <Key>右 Shift</Key>
        </span>
        ，让 Agent 查好帮你回
      </>
    );

  if (ended) {
    return (
      <div className="flex h-full w-full flex-col items-center justify-center gap-5 px-8">
        <h2 className="text-xl font-semibold tracking-tight">Agent 准备好了</h2>
        <div className="flex flex-wrap justify-center gap-2.5 text-[12.5px]">
          <div className="flex items-center gap-2 rounded-[10px] border border-border px-3.5 py-2.5">
            <Key>{config.hotkey.label}</Key>不在输入框时
          </div>
          <div className="flex items-center gap-2 rounded-[10px] border border-border px-3.5 py-2.5">边说边指</div>
          <div className="flex items-center gap-2 rounded-[10px] border border-border px-3.5 py-2.5">
            <Key>右 Shift</Key>随时切换
          </div>
        </div>
        <Button variant="brand" onClick={onFinish} className="h-10 px-6">
          开始使用
        </Button>
      </div>
    );
  }

  return (
    <div className="flex h-full w-full flex-col pt-10">
      <div className="flex h-8 items-center justify-between px-6">
        <div className="flex items-center gap-1.5">
          {[1, 2, 3].map((b) => (
            <span
              key={b}
              className={cn(
                "h-1.5 rounded-[1px] transition-all duration-300",
                b === beat.beat ? "w-6 bg-brand" : b < beat.beat ? "w-1.5 bg-brand/50" : "w-1.5 bg-border"
              )}
            />
          ))}
        </div>
        <button
          type="button"
          onClick={advance}
          className="text-xs text-muted-foreground transition-colors hover:text-foreground"
        >
          {beat.beat === 1 && beat.done.length > 0 ? "下一步" : "跳过"}
        </button>
      </div>

      <div className="flex min-h-[62px] flex-col items-center justify-center gap-2.5 py-3">
        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            key={`${beat.beat}-${beat.phase}`}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.25 }}
            className="flex items-center gap-2 text-[15px] font-medium"
          >
            {task}
          </motion.div>
        </AnimatePresence>
        {beat.beat === 1 ? (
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
        {beat.beat === 1 ? (
          <DesktopStage desk={desk} />
        ) : beat.beat === 2 ? (
          <PlantStage
            agentName={agentName}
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
          <ChatStage bubbles={bubbles} box={box} />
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

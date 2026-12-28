import { CaretLeft, CaretRight, Pause, Play } from "@phosphor-icons/react";
import type { AsrMotionVariant } from "@/lib/capsuleMotion";
import { cn } from "@/lib/utils";
import type { DevBackdrop, DevLoopController } from "./useDevCapsuleLoop";

const BACKDROPS: Array<{ id: DevBackdrop; label: string }> = [
  { id: "dark", label: "深色" },
  { id: "light", label: "浅色" },
  { id: "checker", label: "透明" },
];

const ASR_VARIANTS: Array<{ id: AsrMotionVariant; label: string; hint: string }> = [
  { id: "decode", label: "A · 声纹读头", hint: "高斯光头扫过定格声柱，逐列轻抬" },
  { id: "condense", label: "B · 中心脉动", hint: "声波收敛成对称音带，柔和呼吸 shimmer" },
  { id: "transcribe", label: "C · 声波转字", hint: "从左到右逐列把真实声波点垂直收拢/分裂到三行草稿位，无遮罩、无缝接润色" },
];

/**
 * Dev-only floating state-machine switcher shown at the top of `/overlay.html`
 * outside Tauri so every capsule state and transition can be stepped manually.
 */
export function DevStateSwitcher({ dev }: { dev: DevLoopController }) {
  const step = dev.steps[dev.stepIndex];
  const stage = step.payload.live_stage ?? null;

  return (
    <div
      className="fixed top-4 left-1/2 z-50 flex w-[min(92vw,760px)] -translate-x-1/2 flex-col gap-2 rounded-xl bg-[#161619]/92 p-2.5 text-[#F2F2F0] backdrop-blur-md"
      style={{
        boxShadow: "0 0 0 1px rgba(255,255,255,.1), 0 16px 36px -14px rgba(0,0,0,.65)",
      }}
    >
      <div className="flex flex-wrap items-center gap-1.5">
        <div className="flex items-center gap-0.5 rounded-lg bg-[#222226] p-0.5">
          {dev.scenarios.map((s) => {
            const active = s.id === dev.scenarioId;
            return (
              <button
                key={s.id}
                type="button"
                onClick={() => dev.setScenario(s.id)}
                className={cn(
                  "cursor-pointer rounded-md px-2.5 py-1 text-[11.5px] font-medium transition-colors",
                  active ? "bg-[#3A3A40] text-white" : "text-[#9A9AA0] hover:text-[#F2F2F0]",
                )}
              >
                {s.label}
              </button>
            );
          })}
        </div>

        <div className="ml-auto flex items-center gap-1">
          <button
            type="button"
            onClick={() => dev.stepBy(-1)}
            title="上一步 (←)"
            className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md bg-[#222226] text-[#C8C8CE] transition-colors hover:bg-[#2E2E34] hover:text-white"
          >
            <CaretLeft size={14} />
          </button>
          <button
            type="button"
            onClick={dev.togglePlay}
            title="播放/暂停 (Space)"
            className={cn(
              "inline-flex h-7 cursor-pointer items-center gap-1 rounded-md px-2.5 text-[11.5px] font-medium transition-colors",
              dev.playing
                ? "bg-[#FF6A2B]/18 text-[#FF8A55] hover:bg-[#FF6A2B]/26"
                : "bg-[#222226] text-[#C8C8CE] hover:bg-[#2E2E34] hover:text-white",
            )}
          >
            {dev.playing ? <Pause size={12} weight="fill" /> : <Play size={12} weight="fill" />}
            {dev.playing ? "循环中" : "已暂停"}
          </button>
          <button
            type="button"
            onClick={() => dev.stepBy(1)}
            title="下一步 (→)"
            className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md bg-[#222226] text-[#C8C8CE] transition-colors hover:bg-[#2E2E34] hover:text-white"
          >
            <CaretRight size={14} />
          </button>

          <div className="ml-1 flex items-center gap-0.5 rounded-lg bg-[#222226] p-0.5">
            {BACKDROPS.map((b) => (
              <button
                key={b.id}
                type="button"
                onClick={() => dev.setBackdrop(b.id)}
                className={cn(
                  "cursor-pointer rounded-md px-2 py-1 text-[11px] transition-colors",
                  dev.backdrop === b.id ? "bg-[#3A3A40] text-white" : "text-[#8A8A90] hover:text-[#F2F2F0]",
                )}
              >
                {b.label}
              </button>
            ))}
          </div>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-1">
        {dev.steps.map((s, i) => {
          const active = i === dev.stepIndex;
          return (
            <button
              key={`${dev.scenarioId}-${i}-${s.label}`}
              type="button"
              onClick={() => dev.jumpTo(i)}
              className={cn(
                "cursor-pointer rounded-md px-2 py-1 text-[11.5px] transition-colors",
                active
                  ? "bg-[#FF6A2B] font-medium text-white"
                  : "bg-[#222226] text-[#B4B4BC] hover:bg-[#2E2E34] hover:text-white",
              )}
            >
              {s.label}
            </button>
          );
        })}
        <span className="ml-auto font-mono text-[10.5px] text-[#8A8A90]">
          state={step.payload.state}
          {stage ? ` · stage=${stage}` : ""}
          {" · "}
          {dev.stepIndex + 1}/{dev.steps.length}
        </span>
      </div>

      <div className="flex flex-wrap items-center gap-1.5 border-t border-white/8 pt-2">
        <span className="text-[11px] text-[#8A8A90]">转录动效</span>
        <div className="flex items-center gap-0.5 rounded-lg bg-[#222226] p-0.5">
          {ASR_VARIANTS.map((v) => {
            const active = dev.asrVariant === v.id;
            return (
              <button
                key={v.id}
                type="button"
                title={v.hint}
                onClick={() => dev.setAsrVariant(v.id)}
                className={cn(
                  "cursor-pointer rounded-md px-2.5 py-1 text-[11px] transition-colors",
                  active ? "bg-[#F2F2F0] font-medium text-[#161619]" : "text-[#9A9AA0] hover:text-[#F2F2F0]",
                )}
              >
                {v.label}
              </button>
            );
          })}
        </div>
        <span className="ml-auto text-[11px] text-[#7A7A82]">
          {ASR_VARIANTS.find((v) => v.id === dev.asrVariant)?.hint}
        </span>
      </div>
    </div>
  );
}

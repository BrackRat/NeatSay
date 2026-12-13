import * as React from "react";
import { ChatCircleDots } from "@phosphor-icons/react";
import { ALU_CARD } from "@/lib/agentCard";
import { cn } from "@/lib/utils";
import monstera from "@/assets/playground/monstera.webp";
import snakePlant from "@/assets/playground/snake-plant.webp";
import spiderPlant from "@/assets/playground/spider-plant.webp";

/** Wikimedia Commons photos (CC0 / public domain, see CREDITS.md), in PLANTS order. */
const PHOTOS = [monstera, spiderPlant, snakePlant];

/** Demo timeline (ms): key down and card, glide, circle while the caption forms, key up. */
const DOWN = 500;
const GLIDE_AT = 900;
const GLIDE = 800;
const CIRCLE = 1600;
const UP = GLIDE_AT + GLIDE + CIRCLE;
const DONE = UP + 500;
const DEMO_SAY = "这是什么";

/**
 * The plant scene: three potted plants. `demo` plays the move once in its real order (key down,
 * card, point and circle, key up); `tracking` reports pointer dwell per plant.
 */
export function PlantStage({
  agentName,
  picked,
  demo,
  tracking,
  onDemoKey,
  onDemoDone,
  onDwell,
}: {
  agentName: string;
  picked: number | null;
  demo: boolean;
  tracking: boolean;
  onDemoKey: (down: boolean) => void;
  onDemoDone: () => void;
  onDwell: (plant: number, ms: number) => void;
}) {
  const stageRef = React.useRef<HTMLDivElement | null>(null);
  const middleRef = React.useRef<HTMLDivElement | null>(null);
  const canvasRef = React.useRef<HTMLCanvasElement | null>(null);
  const cursorRef = React.useRef<HTMLDivElement | null>(null);
  const [card, setCard] = React.useState<string | null>(null);
  const pointer = React.useRef<{ x: number; y: number } | null>(null);
  const dwellRef = React.useRef(onDwell);
  dwellRef.current = onDwell;
  const callbacks = React.useRef({ onDemoKey, onDemoDone });
  callbacks.current = { onDemoKey, onDemoDone };

  React.useEffect(() => {
    if (!demo) return;
    const stage = stageRef.current, plant = middleRef.current, cv = canvasRef.current, cur = cursorRef.current;
    if (!stage || !plant || !cv || !cur) return;
    cv.width = stage.clientWidth;
    cv.height = stage.clientHeight;
    const ctx = cv.getContext("2d")!;
    const sr = stage.getBoundingClientRect(), r = plant.getBoundingClientRect();
    const cx = r.left - sr.left + r.width / 2, cy = r.top - sr.top + r.height / 2, rad = Math.min(r.width, r.height) * 0.32;
    const sx = stage.clientWidth - 60, sy = stage.clientHeight - 40;
    const pts: { x: number; y: number; t: number }[] = [];
    const t0 = performance.now();
    let pressed = false, released = false, raf = 0;
    const step = (now: number) => {
      const t = now - t0;
      let x = sx, y = sy;
      if (t >= DOWN && !pressed) {
        pressed = true;
        callbacks.current.onDemoKey(true);
        setCard("");
      }
      if (pressed && !released) setCard(DEMO_SAY.slice(0, Math.max(0, Math.floor((t - DOWN - 300) / 260))));
      if (t >= GLIDE_AT && t < GLIDE_AT + GLIDE) {
        const k = (t - GLIDE_AT) / GLIDE, e = k < 0.5 ? 2 * k * k : 1 - Math.pow(-2 * k + 2, 2) / 2;
        x = sx + (cx + rad - sx) * e;
        y = sy + (cy - sy) * e;
      } else if (t >= GLIDE_AT + GLIDE) {
        const a = (Math.min(t, UP) - GLIDE_AT - GLIDE) / CIRCLE * Math.PI * 2.15;
        x = cx + Math.cos(a) * rad;
        y = cy + Math.sin(a) * rad * 0.85;
        if (t < UP) pts.push({ x, y, t: now });
      }
      if (t >= UP && !released) {
        released = true;
        callbacks.current.onDemoKey(false);
        setCard(null);
      }
      cur.style.transform = `translate(${x - 2}px, ${y - 1}px)`;
      cur.style.opacity = t < DONE - 300 ? "1" : "0";
      ctx.clearRect(0, 0, cv.width, cv.height);
      const live = pts.filter((p) => now - p.t < 900);
      for (let i = 1; i < live.length; i++) {
        const k = 1 - (now - live[i].t) / 900;
        ctx.strokeStyle = `rgba(255,90,31,${k * 0.9})`;
        ctx.lineWidth = 4 * k + 1;
        ctx.lineCap = "round";
        ctx.beginPath();
        ctx.moveTo(live[i - 1].x, live[i - 1].y);
        ctx.lineTo(live[i].x, live[i].y);
        ctx.stroke();
      }
      if (t < DONE) raf = requestAnimationFrame(step);
      else {
        ctx.clearRect(0, 0, cv.width, cv.height);
        callbacks.current.onDemoDone();
      }
    };
    raf = requestAnimationFrame(step);
    return () => {
      cancelAnimationFrame(raf);
      ctx.clearRect(0, 0, cv.width, cv.height);
      setCard(null);
      if (pressed && !released) callbacks.current.onDemoKey(false);
    };
  }, [demo]);

  // While the key is held, the plant under the pointer gains time, moving or not.
  React.useEffect(() => {
    if (!tracking) return;
    const TICK = 50;
    const id = window.setInterval(() => {
      const p = pointer.current;
      if (!p) return;
      const hit = document.elementFromPoint(p.x, p.y)?.closest<HTMLElement>("[data-plant]");
      if (hit) dwellRef.current(Number(hit.dataset.plant), TICK);
    }, TICK);
    return () => window.clearInterval(id);
  }, [tracking]);

  return (
    <div
      ref={stageRef}
      onMouseMove={(e) => (pointer.current = { x: e.clientX, y: e.clientY })}
      onMouseLeave={() => (pointer.current = null)}
      className="absolute inset-0 bg-[#F4F3F0]"
    >
      <div className="absolute inset-0 flex items-stretch justify-center gap-3.5 p-[22px]">
        {PHOTOS.map((src, i) => (
          <div
            key={src}
            ref={i === 1 ? middleRef : undefined}
            data-plant={i}
            className={cn(
              "relative aspect-[3/4] max-w-[32%] overflow-hidden rounded-[10px] shadow-[0_6px_18px_-10px_rgba(0,0,0,.35)] transition-shadow duration-300",
              picked === i && "shadow-[0_0_0_3px_var(--acc)]"
            )}
          >
            <img src={src} alt="" draggable={false} className="h-full w-full object-cover" />
          </div>
        ))}
      </div>
      <canvas ref={canvasRef} className="pointer-events-none absolute inset-0" />
      <div ref={cursorRef} className="pointer-events-none absolute top-0 left-0 opacity-0 drop-shadow-[0_2px_3px_rgba(0,0,0,.25)]">
        <svg width="20" height="22" viewBox="0 0 20 22">
          <path d="M2 1.5 L2 17 L6.2 13.2 L9 19.6 L11.8 18.4 L9.1 12.2 L14.8 12.2 Z" fill="#141517" stroke="#fff" strokeWidth="1.4" strokeLinejoin="round" />
        </svg>
      </div>
      {card !== null ? (
        <div
          className="pointer-events-none absolute bottom-3 left-1/2 w-60 -translate-x-1/2 overflow-hidden rounded-2xl opacity-80"
          style={{ background: ALU_CARD.bg, boxShadow: ALU_CARD.ring, color: ALU_CARD.text }}
        >
          <div className="flex h-[30px] items-center gap-1.5 px-3 text-[11px] font-semibold">
            <ChatCircleDots size={13} />
            {agentName}
          </div>
          <div className="min-h-5 px-3.5 pb-2 text-[12px]">{card}</div>
          <div className="flex h-8 items-center gap-[3px] border-t px-3" style={{ borderColor: ALU_CARD.line }}>
            {Array.from({ length: 24 }, (_, i) => (
              <span key={i} className="h-[3px] flex-1 rounded-full" style={{ background: ALU_CARD.wave, opacity: 0.6 }} />
            ))}
          </div>
        </div>
      ) : null}
    </div>
  );
}

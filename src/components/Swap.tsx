import * as React from "react";
import { cn } from "@/lib/utils";

/**
 * Cross-fades content when `swapKey` changes: the old content lifts out while the
 * new rises in, stacked in one grid cell so nothing around them jumps. Same key,
 * new children (a percentage ticking) just updates in place. `pop` adds a slight
 * scale on entry, for buttons.
 */
export function Swap({
  swapKey,
  pop,
  align = "start",
  className,
  children,
}: {
  swapKey: string;
  pop?: boolean;
  align?: "start" | "end";
  className?: string;
  children: React.ReactNode;
}) {
  const [current, setCurrent] = React.useState({ key: swapKey, changed: false });
  const [leaving, setLeaving] = React.useState<{ key: string; node: React.ReactNode } | null>(null);
  const lastNode = React.useRef<React.ReactNode>(children);

  if (swapKey !== current.key) {
    setLeaving({ key: current.key, node: lastNode.current });
    setCurrent({ key: swapKey, changed: true });
  }
  React.useEffect(() => {
    lastNode.current = children;
  });

  return (
    <span className={cn("ns-swap", align === "end" && "justify-items-end", pop && "ns-swap-pop", className)}>
      {leaving ? (
        <span
          key={`out-${leaving.key}`}
          className="ns-swap-out"
          aria-hidden="true"
          onAnimationEnd={(e) => {
            if (e.target === e.currentTarget) setLeaving(null);
          }}
        >
          {leaving.node}
        </span>
      ) : null}
      <span key={`in-${current.key}`} className={current.changed ? "ns-swap-in" : undefined}>
        {children}
      </span>
    </span>
  );
}

/** Folds its content open and shut by height, fading with it. */
export function Collapse({ open, children }: { open: boolean; children: React.ReactNode }) {
  return (
    <div className={cn("ns-collapse", open && "is-open")} aria-hidden={!open}>
      <div className="min-h-0 overflow-hidden">{children}</div>
    </div>
  );
}

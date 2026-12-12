import { motion } from "motion/react";
import { cn } from "@/lib/utils";

export interface Bubble {
  me: boolean;
  text: string;
}

/** Beat 3's scene: a chat with a friend, the reply box focused. */
export function ChatStage({ bubbles, box }: { bubbles: Bubble[]; box: string }) {
  return (
    <div className="absolute inset-0 flex flex-col bg-[#F5F6F8] text-[#141517]">
      <div className="flex h-[38px] items-center border-b border-black/[.07] bg-white px-3.5 text-[13px] font-semibold">阿杰</div>
      <div className="flex flex-1 flex-col gap-2 overflow-hidden p-3.5">
        {bubbles.map((b, i) => (
          <motion.div
            key={i}
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.2 }}
            className={cn(
              "max-w-[70%] rounded-xl px-[11px] py-[7px] text-[13px] shadow-[0_1px_2px_rgba(0,0,0,.05)]",
              b.me ? "self-end bg-[#95EC69]" : "bg-white"
            )}
          >
            {b.text}
          </motion.div>
        ))}
      </div>
      <div className="mx-3 mb-3 min-h-10 rounded-lg border border-[#8AB4F8] bg-white px-3 py-[9px] text-[13px] shadow-[0_0_0_3px_rgba(138,180,248,.25)]">
        {box}
        <span className="ml-px inline-block h-[15px] w-px animate-pulse bg-[#141517] align-[-3px]" />
      </div>
    </div>
  );
}

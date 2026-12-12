import { cn } from "@/lib/utils";

/** What the agent has done on the desktop so far (beat 1). */
export interface DeskState {
  folder: boolean;
  /** The screenshots have flown into the folder. */
  moved: boolean;
  weekly: boolean;
  mail: boolean;
}

export const DESK_START: DeskState = { folder: false, moved: false, weekly: false, mail: false };

/** Positions in % of the stage, as in the mockup. */
const FILES: { name: string; x: number; y: number; doc?: boolean; id?: "weekly" }[] = [
  { name: "截图 12-01.png", x: 6, y: 10 },
  { name: "周报.docx", x: 22, y: 13, doc: true, id: "weekly" },
  { name: "截图 12-03.png", x: 39, y: 7 },
  { name: "截图 12-05.png", x: 10, y: 52 },
  { name: "会议纪要.docx", x: 56, y: 20, doc: true },
  { name: "截图 12-08.png", x: 31, y: 52 },
  { name: "截图 12-11.png", x: 48, y: 58 },
];
const FOLDER = { x: 74, y: 52 };
const MAIL = { x: 76, y: 10 };

function FileIcon({ doc, selected }: { doc?: boolean; selected?: boolean }) {
  return (
    <div
      className={cn(
        "relative mx-auto mb-1 h-12 w-10 overflow-hidden rounded-[5px] bg-white shadow-[0_2px_6px_rgba(0,0,0,.12)] transition-shadow",
        selected && "ring-2 ring-acc"
      )}
    >
      {doc ? (
        <div className="absolute inset-x-[5px] top-[10px] bottom-[6px] bg-[repeating-linear-gradient(#CBD5E1_0_2px,transparent_2px_6px)]" />
      ) : (
        <div className="absolute inset-x-[5px] top-[14px] bottom-[6px] rounded-[2px] bg-gradient-to-br from-[#93C5FD] to-[#A78BFA]" />
      )}
    </div>
  );
}

/** Beat 1's scene: a desktop with screenshots and two documents. */
export function DesktopStage({ desk }: { desk: DeskState }) {
  return (
    <div className="absolute inset-0 bg-gradient-to-br from-[#DCE6F2] via-[#C9D6E6] to-[#BCCADD]">
      {FILES.map((f) => {
        const shot = !f.doc;
        const gone = shot && desk.moved;
        return (
          <div
            key={f.name}
            className="absolute w-[74px] text-center text-[11px] text-[#1F2937] transition-all duration-700 ease-[cubic-bezier(.5,0,.2,1)]"
            style={{
              left: `${gone ? FOLDER.x + 1 : f.x}%`,
              top: `${gone ? FOLDER.y + 2 : f.y}%`,
              opacity: gone ? 0 : 1,
              transform: gone ? "scale(.4)" : undefined,
            }}
          >
            <FileIcon doc={f.doc} selected={f.id === "weekly" && desk.weekly} />
            {f.name}
          </div>
        );
      })}
      <div
        className={cn(
          "absolute w-20 text-center text-[11px] text-[#1F2937] transition-all duration-300 ease-[cubic-bezier(.2,1.3,.4,1)]",
          desk.folder ? "scale-100 opacity-100" : "scale-60 opacity-0"
        )}
        style={{ left: `${FOLDER.x}%`, top: `${FOLDER.y}%` }}
      >
        <div className="relative mx-auto mt-1 mb-1.5 h-10 w-13 rounded-[4px_4px_6px_6px] bg-gradient-to-b from-[#FBBF24] to-[#F59E0B] before:absolute before:-top-1.5 before:left-0 before:h-2 before:w-5.5 before:rounded-t-[3px] before:bg-[#F59E0B]" />
        截图
      </div>
      <div
        className={cn(
          "absolute w-20 text-center text-[11px] text-[#1F2937] transition-all duration-300",
          desk.mail ? "scale-100 opacity-100" : "scale-60 opacity-0"
        )}
        style={{ left: `${MAIL.x}%`, top: `${MAIL.y}%` }}
      >
        <FileIcon doc />
        请假邮件.txt
      </div>
    </div>
  );
}

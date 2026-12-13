import { AnimatePresence, motion } from "motion/react";
import {
  ArrowClockwise,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  CaretRight,
  Copy,
  Desktop,
  DotsThree,
  DownloadSimple,
  FileDoc,
  FileImage,
  FileTxt,
  FileXls,
  Folder,
  House,
  Images,
  MagnifyingGlass,
  Monitor,
  Plus,
  Scissors,
  SortAscending,
  SquaresFour,
  Trash,
  X,
  type Icon,
} from "@phosphor-icons/react";
import { cn } from "@/lib/utils";

/** What the agent has done in the folder so far, and what it last touched (selected). */
export interface FilesState {
  /** The screenshots are JPGs now. */
  converted: boolean;
  /** 截图长图.png exists. */
  long: boolean;
  folder: boolean;
  /** The screenshots are in the new folder. */
  moved: boolean;
  selected: "shots" | "long" | "folder" | null;
}

export const FILES_START: FilesState = { converted: false, long: false, folder: false, moved: false, selected: null };

type Row = { id: string; name: string; date: string; type: string; size: string; icon: Icon; color: string; shot?: boolean };

const STAMPS = ["2026-12-01 093012", "2026-12-03 141547", "2026-12-05 102233", "2026-12-08 170409", "2026-12-11 112856"];
const PNG_KB = [812, 1204, 645, 973, 1388];
const JPG_KB = [168, 251, 137, 204, 290];

const shots = (jpg: boolean): Row[] =>
  STAMPS.map((t, i) => ({
    id: `shot-${i}`,
    name: `屏幕截图 ${t}.${jpg ? "jpg" : "png"}`,
    date: jpg ? "2026/12/13 10:05" : `2026/12/${Number(t.slice(8, 10))} ${Number(t.slice(11, 13))}:${t.slice(13, 15)}`,
    type: jpg ? "JPG 文件" : "PNG 文件",
    size: `${(jpg ? JPG_KB : PNG_KB)[i]} KB`,
    icon: FileImage,
    color: "#7C6FD6",
    shot: true,
  }));

const DOCS: Row[] = [
  { id: "weekly", name: "周报.docx", date: "2026/12/12 18:20", type: "Microsoft Word 文档", size: "24 KB", icon: FileDoc, color: "#2B6CC4" },
  { id: "budget", name: "预算.xlsx", date: "2026/12/9 15:02", type: "Microsoft Excel 工作表", size: "18 KB", icon: FileXls, color: "#1F7A45" },
  { id: "notes", name: "会议纪要.txt", date: "2026/12/10 11:41", type: "文本文档", size: "3 KB", icon: FileTxt, color: "#5F6773" },
];

const FOLDER_ROW: Row = { id: "folder", name: "截图", date: "2026/12/13 10:05", type: "文件夹", size: "", icon: Folder, color: "#E8B23A" };
const LONG_ROW: Row = { id: "long", name: "截图长图.png", date: "2026/12/13 10:06", type: "PNG 文件", size: "3.9 MB", icon: FileImage, color: "#7C6FD6" };

const NAV: { label: string; icon: Icon; active?: boolean }[] = [
  { label: "主文件夹", icon: House },
  { label: "图库", icon: Images },
  { label: "桌面", icon: Desktop },
  { label: "下载", icon: DownloadSimple },
  { label: "文档", icon: FileDoc, active: true },
  { label: "此电脑", icon: Monitor },
];

/** The five screenshots' look, as tiles: a stitched long image stacks them. */
const SHOT_TINTS = ["#DCE6F5", "#E7E0F5", "#DDF0E6", "#F5E8DA", "#E2EAF0"];

function ShotTile({ tint }: { tint: string }) {
  return (
    <div className="space-y-[3px] p-1.5" style={{ background: tint }}>
      <div className="h-[3px] w-1/2 rounded-full bg-black/25" />
      <div className="h-[3px] w-5/6 rounded-full bg-black/12" />
      <div className="h-[3px] w-2/3 rounded-full bg-black/12" />
    </div>
  );
}

/** The file scene: a File Explorer window showing a demo folder; the agent works on it. */
export function FilesStage({ files }: { files: FilesState }) {
  const rows: Row[] = [
    ...(files.folder ? [FOLDER_ROW] : []),
    ...(files.moved ? [] : shots(files.converted)),
    ...(files.long ? [LONG_ROW] : []),
    ...DOCS,
  ];
  const isSelected = (r: Row) => (files.selected === "shots" ? !!r.shot : r.id === files.selected);
  const selectedCount = rows.filter(isSelected).length;
  const preview = files.selected === "long";

  return (
    <div className="absolute inset-0 flex flex-col bg-white text-[12px] text-[#1B1B1B] select-none">
      {/* Tabs and window buttons */}
      <div className="flex h-[34px] shrink-0 items-end bg-[#EEF2F7] pl-2">
        <div className="flex h-[28px] w-[188px] items-center gap-1.5 rounded-t-lg bg-white px-2.5">
          <Folder size={14} weight="fill" color="#E8B23A" />
          <span className="flex-1 truncate">演示文件夹</span>
          <X size={11} className="text-[#5F6773]" />
        </div>
        <Plus size={13} className="mb-[7px] ml-2.5 text-[#5F6773]" />
        <div className="ml-auto flex h-full items-start text-[#1B1B1B]">
          {["—", "▢", "✕"].map((g) => (
            <span key={g} className="grid h-[30px] w-[42px] place-items-center text-[11px]">
              {g}
            </span>
          ))}
        </div>
      </div>
      {/* Address bar */}
      <div className="flex h-[38px] shrink-0 items-center gap-2.5 border-b border-black/[.06] px-3 text-[#5F6773]">
        <ArrowLeft size={14} />
        <ArrowRight size={14} className="opacity-40" />
        <ArrowUp size={14} />
        <ArrowClockwise size={14} />
        <div className="flex h-[26px] flex-1 items-center gap-1 rounded-md border border-black/[.08] bg-[#F7F9FB] px-2 text-[#1B1B1B]">
          <Monitor size={13} className="text-[#5F6773]" />
          <CaretRight size={10} className="text-[#5F6773]" />
          文档
          <CaretRight size={10} className="text-[#5F6773]" />
          演示文件夹
        </div>
        <div className="flex h-[26px] w-[150px] items-center gap-1.5 rounded-md border border-black/[.08] bg-[#F7F9FB] px-2">
          <MagnifyingGlass size={12} />
          <span className="truncate">搜索 演示文件夹</span>
        </div>
      </div>
      {/* Command bar */}
      <div className="flex h-[36px] shrink-0 items-center gap-4 border-b border-black/[.06] px-3 text-[#1B1B1B]">
        <span className="flex items-center gap-1">
          <Plus size={14} className="text-[#2B6CC4]" />
          新建
        </span>
        <span className="h-4 w-px bg-black/10" />
        <Scissors size={14} className="text-[#5F6773]" />
        <Copy size={14} className="text-[#5F6773]" />
        <Trash size={14} className="text-[#5F6773]" />
        <span className="h-4 w-px bg-black/10" />
        <span className="flex items-center gap-1">
          <SortAscending size={14} />
          排序
        </span>
        <span className="flex items-center gap-1">
          <SquaresFour size={14} />
          查看
        </span>
        <DotsThree size={16} />
      </div>
      <div className="flex min-h-0 flex-1">
        {/* Navigation pane */}
        <div className="w-[128px] shrink-0 space-y-px border-r border-black/[.06] px-1.5 py-2">
          {NAV.map((n) => (
            <div
              key={n.label}
              className={cn("flex h-[26px] items-center gap-2 rounded px-2", n.active && "bg-[#E6EEF8]")}
            >
              <n.icon size={14} weight={n.active ? "fill" : "regular"} className={n.active ? "text-[#2B6CC4]" : "text-[#5F6773]"} />
              {n.label}
            </div>
          ))}
        </div>
        {/* Details view */}
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="grid h-[28px] shrink-0 grid-cols-[minmax(0,1fr)_118px_96px_60px] items-center gap-2 border-b border-black/[.06] px-3 text-[11.5px] text-[#5F6773]">
            <span>名称</span>
            <span>修改日期</span>
            <span>类型</span>
            <span className="text-right">大小</span>
          </div>
          <div className="min-h-0 flex-1 overflow-hidden px-1.5 py-1">
            <AnimatePresence initial={false}>
              {rows.map((r) => (
                <motion.div
                  key={r.id}
                  layout
                  initial={{ opacity: 0, height: 0 }}
                  animate={{ opacity: 1, height: 26 }}
                  exit={{ opacity: 0, height: 0, x: r.shot ? -12 : 0 }}
                  transition={{ duration: 0.28, ease: [0.2, 0, 0, 1] }}
                  className={cn(
                    "grid grid-cols-[minmax(0,1fr)_118px_96px_60px] items-center gap-2 overflow-hidden rounded px-1.5 transition-colors",
                    isSelected(r) ? "bg-[#CCE4FA]" : "hover:bg-[#EEF4FB]"
                  )}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <r.icon size={15} weight="fill" color={r.color} className="shrink-0" />
                    <span className="truncate">{r.name}</span>
                  </span>
                  <span className="text-[#5F6773]">{r.date}</span>
                  <span className="truncate text-[#5F6773]">{r.type}</span>
                  <span className="text-right text-[#5F6773]">{r.size}</span>
                </motion.div>
              ))}
            </AnimatePresence>
          </div>
        </div>
        {/* Preview pane */}
        <AnimatePresence initial={false}>
          {preview ? (
            <motion.div
              key="preview"
              initial={{ width: 0, opacity: 0 }}
              animate={{ width: 210, opacity: 1 }}
              exit={{ width: 0, opacity: 0 }}
              transition={{ duration: 0.3, ease: [0.2, 0, 0, 1] }}
              className="shrink-0 overflow-hidden border-l border-black/[.06] bg-[#F7F9FB]"
            >
              <div className="mx-auto my-3 w-[92px] overflow-hidden rounded-sm bg-white shadow-[0_1px_3px_rgba(0,0,0,.18)]">
                {SHOT_TINTS.map((t) => (
                  <ShotTile key={t} tint={t} />
                ))}
              </div>
            </motion.div>
          ) : null}
        </AnimatePresence>
      </div>
      {/* Status bar */}
      <div className="flex h-[24px] shrink-0 items-center gap-4 border-t border-black/[.06] px-3 text-[11px] text-[#5F6773]">
        <span>{rows.length} 个项目</span>
        {selectedCount ? <span>选中 {selectedCount} 个项目</span> : null}
      </div>
    </div>
  );
}

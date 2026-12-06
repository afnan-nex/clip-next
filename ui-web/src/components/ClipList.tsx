import { Code2, Image as ImageIcon, Keyboard, Link2, Pin, Type } from "lucide-react";
import type { ClipItem, ClipKind, Folder } from "../api/tauri";

interface ClipListProps {
  clips: ClipItem[];
  folders: Folder[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  onQuickPaste: (id: string) => void;
}

const KIND_BADGE: Record<
  ClipKind,
  { label: string; color: string; icon: typeof Type }
> = {
  text: {
    label: "TEXT",
    color: "bg-zinc-800 text-zinc-300",
    icon: Type,
  },
  url: {
    label: "URL",
    color: "bg-emerald-500/15 text-emerald-300",
    icon: Link2,
  },
  code: {
    label: "CODE",
    color: "bg-violet-500/15 text-violet-300",
    icon: Code2,
  },
  image: {
    label: "IMG",
    color: "bg-sky-500/15 text-sky-300",
    icon: ImageIcon,
  },
};

function formatRelativeTime(iso: string): string {
  const diffSec = Math.max(
    0,
    Math.floor((Date.now() - new Date(iso).getTime()) / 1000)
  );
  if (diffSec < 60) return "just now";
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
  return `${Math.floor(diffSec / 86400)}d ago`;
}

export function ClipList({
  clips,
  folders,
  selectedId,
  onSelect,
  onQuickPaste,
}: ClipListProps) {
  const folderMap = new Map(folders.map((f) => [f.id, f.name]));

  if (clips.length === 0) {
    return (
      <div className="flex h-full flex-col items-center justify-center p-6 text-center text-zinc-500">
        <p className="text-sm font-medium text-zinc-400">No clips found</p>
        <p className="mt-1 text-xs">
          Copy any text, URL, code, or image to capture it automatically.
        </p>
      </div>
    );
  }

  return (
    <div className="divide-y divide-zinc-800/60 overflow-y-auto">
      {clips.map((clip, idx) => {
        const badge = KIND_BADGE[clip.kind];
        const Icon = badge.icon;
        const active = clip.id === selectedId;
        const folderName = clip.folder_id
          ? folderMap.get(clip.folder_id)
          : undefined;

        return (
          <button
            key={clip.id}
            type="button"
            onClick={() => onSelect(clip.id)}
            onDoubleClick={() => onQuickPaste(clip.id)}
            className={`flex w-full flex-col gap-1.5 px-4 py-3 text-left transition ${
              active
                ? "bg-blue-600/15 ring-1 ring-inset ring-blue-500/40"
                : "hover:bg-zinc-900/80"
            }`}
          >
            <div className="flex items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-1.5">
                <span
                  className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-semibold ${badge.color}`}
                >
                  <Icon className="h-2.5 w-2.5" />
                  {clip.language_hint
                    ? clip.language_hint.toUpperCase()
                    : badge.label}
                </span>
                {clip.is_pinned && (
                  <Pin className="h-3 w-3 shrink-0 text-amber-400" />
                )}
                {folderName && (
                  <span className="truncate rounded bg-zinc-800/90 px-1.5 py-0.5 text-[10px] text-zinc-300">
                    {folderName}
                  </span>
                )}
              </div>

              <div className="flex shrink-0 items-center gap-1.5 text-[11px] text-zinc-500">
                {clip.shortcut && (
                  <span className="inline-flex items-center gap-0.5 rounded border border-zinc-700 bg-zinc-800/90 px-1.5 py-0.5 font-mono text-[10px] text-zinc-300">
                    <Keyboard className="h-2.5 w-2.5" />
                    {clip.shortcut}
                  </span>
                )}
                {idx < 9 && (
                  <span
                    title={`Quick paste: Ctrl/Cmd+${idx + 1}`}
                    className="rounded bg-zinc-800/70 px-1 font-mono text-[10px] text-zinc-400"
                  >
                    #{idx + 1}
                  </span>
                )}
                <span>{formatRelativeTime(clip.updated_at)}</span>
              </div>
            </div>

            <div className="truncate text-sm font-medium text-zinc-200">
              {clip.title}
            </div>
          </button>
        );
      })}
    </div>
  );
}

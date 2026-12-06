import { useState } from "react";
import {
  Code2,
  Folder as FolderIcon,
  FolderPlus,
  Image as ImageIcon,
  Layers,
  Link2,
  Pin,
  Trash2,
  Type,
  X,
} from "lucide-react";
import type { AppStats, ClipKind, Folder } from "../api/tauri";

interface SidebarProps {
  stats: AppStats;
  folders: Folder[];
  selectedKind: ClipKind | null;
  selectedFolderId: string | null;
  pinnedOnly: boolean;
  onSelectAll: () => void;
  onSelectPinned: () => void;
  onSelectKind: (kind: ClipKind | null) => void;
  onSelectFolder: (folderId: string) => void;
  onCreateFolder: (name: string) => Promise<void>;
  onDeleteFolder: (id: string) => Promise<void>;
  onClearUnpinned: () => Promise<void>;
}

const KIND_ITEMS: { kind: ClipKind; label: string; icon: typeof Type }[] = [
  { kind: "text", label: "Text", icon: Type },
  { kind: "url", label: "URLs", icon: Link2 },
  { kind: "code", label: "Code", icon: Code2 },
  { kind: "image", label: "Images", icon: ImageIcon },
];

export function Sidebar({
  stats,
  folders,
  selectedKind,
  selectedFolderId,
  pinnedOnly,
  onSelectAll,
  onSelectPinned,
  onSelectKind,
  onSelectFolder,
  onCreateFolder,
  onDeleteFolder,
  onClearUnpinned,
}: SidebarProps) {
  const [creating, setCreating] = useState(false);
  const [newFolderName, setNewFolderName] = useState("");

  const isAll = !pinnedOnly && !selectedKind && !selectedFolderId;

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = newFolderName.trim();
    if (!trimmed) return;
    await onCreateFolder(trimmed);
    setNewFolderName("");
    setCreating(false);
  };

  return (
    <aside className="flex h-full w-60 shrink-0 flex-col border-r border-zinc-800/80 bg-zinc-900/60 select-none">
      <div className="flex items-center justify-between border-b border-zinc-800/80 px-4 py-3.5">
        <div className="flex items-center gap-2.5">
          <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-blue-600 text-xs font-bold text-white shadow-sm">
            CN
          </div>
          <div>
            <div className="text-sm font-semibold tracking-tight text-zinc-100">
              ClipNext
            </div>
            <div className="text-[11px] text-zinc-400">Clipboard Manager</div>
          </div>
        </div>
      </div>

      <nav className="flex-1 space-y-5 overflow-y-auto px-2.5 py-3">
        <div className="space-y-0.5">
          <button
            type="button"
            onClick={onSelectAll}
            className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-sm transition ${
              isAll
                ? "bg-blue-600/20 font-medium text-blue-300"
                : "text-zinc-300 hover:bg-zinc-800/70"
            }`}
          >
            <span className="flex items-center gap-2">
              <Layers className="h-4 w-4" />
              All Clips
            </span>
            <span className="text-xs text-zinc-400">{stats.total_clips}</span>
          </button>

          <button
            type="button"
            onClick={onSelectPinned}
            className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-sm transition ${
              pinnedOnly
                ? "bg-amber-500/20 font-medium text-amber-300"
                : "text-zinc-300 hover:bg-zinc-800/70"
            }`}
          >
            <span className="flex items-center gap-2">
              <Pin className="h-4 w-4" />
              Pinned
            </span>
            <span className="text-xs text-zinc-400">{stats.pinned_clips}</span>
          </button>
        </div>

        <div>
          <div className="mb-1.5 px-2.5 text-[11px] font-semibold tracking-wider text-zinc-500 uppercase">
            Types
          </div>
          <div className="space-y-0.5">
            {KIND_ITEMS.map(({ kind, label, icon: Icon }) => {
              const active = selectedKind === kind;
              return (
                <button
                  key={kind}
                  type="button"
                  onClick={() => onSelectKind(active ? null : kind)}
                  className={`flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-sm transition ${
                    active
                      ? "bg-zinc-800 font-medium text-zinc-100"
                      : "text-zinc-400 hover:bg-zinc-800/60 hover:text-zinc-200"
                  }`}
                >
                  <Icon className="h-4 w-4" />
                  {label}
                </button>
              );
            })}
          </div>
        </div>

        <div>
          <div className="mb-1.5 flex items-center justify-between px-2.5">
            <span className="text-[11px] font-semibold tracking-wider text-zinc-500 uppercase">
              Folders
            </span>
            <button
              type="button"
              onClick={() => setCreating((v) => !v)}
              title="New Folder"
              className="rounded p-0.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
            >
              <FolderPlus className="h-3.5 w-3.5" />
            </button>
          </div>

          {creating && (
            <form onSubmit={handleCreate} className="mb-2 flex gap-1 px-1">
              <input
                autoFocus
                type="text"
                value={newFolderName}
                onChange={(e) => setNewFolderName(e.target.value)}
                placeholder="Folder name..."
                className="w-full rounded-md border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs text-zinc-100 outline-none focus:border-blue-500"
              />
              <button
                type="submit"
                className="rounded-md bg-blue-600 px-2 py-1 text-xs font-medium text-white hover:bg-blue-500"
              >
                Add
              </button>
            </form>
          )}

          <div className="space-y-0.5">
            {folders.length === 0 ? (
              <div className="px-2.5 py-1 text-xs text-zinc-500">
                No folders yet
              </div>
            ) : (
              folders.map((folder) => {
                const active = selectedFolderId === folder.id;
                return (
                  <div
                    key={folder.id}
                    className={`group flex items-center justify-between rounded-lg px-2.5 py-1.5 text-sm transition ${
                      active
                        ? "bg-blue-600/20 font-medium text-blue-300"
                        : "text-zinc-300 hover:bg-zinc-800/70"
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => onSelectFolder(folder.id)}
                      className="flex min-w-0 flex-1 items-center gap-2 text-left"
                    >
                      <FolderIcon className="h-4 w-4 shrink-0 text-blue-400" />
                      <span className="truncate">{folder.name}</span>
                    </button>
                    <div className="flex items-center gap-1.5">
                      <span className="text-xs text-zinc-500">
                        {folder.clip_count}
                      </span>
                      <button
                        type="button"
                        onClick={() => onDeleteFolder(folder.id)}
                        title="Delete folder"
                        className="hidden rounded p-0.5 text-zinc-500 group-hover:inline-flex hover:bg-zinc-700 hover:text-red-400"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </div>
      </nav>

      <div className="border-t border-zinc-800/80 p-2.5">
        <button
          type="button"
          onClick={onClearUnpinned}
          className="flex w-full items-center justify-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs text-zinc-400 transition hover:border-red-500/40 hover:bg-red-500/10 hover:text-red-300"
        >
          <Trash2 className="h-3.5 w-3.5" />
          Clear Unpinned
        </button>
      </div>
    </aside>
  );
}

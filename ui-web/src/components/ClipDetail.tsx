import { useEffect, useState } from "react";
import {
  ClipboardCheck,
  Copy,
  FolderInput,
  Keyboard,
  Pin,
  PinOff,
  Trash2,
} from "lucide-react";
import { api, type ClipItem, type Folder } from "../api/tauri";

interface ClipDetailProps {
  clip: ClipItem | null;
  folders: Folder[];
  onPaste: (id: string, simulate: boolean) => Promise<void>;
  onTogglePin: (id: string) => Promise<void>;
  onMoveToFolder: (id: string, folderId: string | null) => Promise<void>;
  onOpenShortcutModal: (clip: ClipItem) => void;
  onDelete: (id: string) => Promise<void>;
}

export function ClipDetail({
  clip,
  folders,
  onPaste,
  onTogglePin,
  onMoveToFolder,
  onOpenShortcutModal,
  onDelete,
}: ClipDetailProps) {
  const [imageUrl, setImageUrl] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setImageUrl(null);
    if (clip && clip.kind === "image") {
      api
        .getClipImageDataUrl(clip.id)
        .then((url) => {
          if (!cancelled) setImageUrl(url);
        })
        .catch(() => {
          if (!cancelled) setImageUrl(null);
        });
    }
    return () => {
      cancelled = true;
    };
  }, [clip?.id, clip?.kind]);

  if (!clip) {
    return (
      <div className="flex h-full flex-col items-center justify-center p-8 text-center text-zinc-500">
        <p className="text-sm">Select a clip to inspect, organize, or paste.</p>
        <p className="mt-2 text-xs text-zinc-600">
          Global Toggle: <kbd className="rounded bg-zinc-800 px-1.5 py-0.5 text-zinc-300">Ctrl/Cmd+Shift+V</kbd>
        </p>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-zinc-800/80 px-4 py-2.5">
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => onPaste(clip.id, true)}
            className="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-500"
          >
            <ClipboardCheck className="h-3.5 w-3.5" />
            Paste
          </button>

          <button
            type="button"
            onClick={() => onPaste(clip.id, false)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-200 hover:bg-zinc-800"
          >
            <Copy className="h-3.5 w-3.5" />
            Copy
          </button>

          <button
            type="button"
            onClick={() => onTogglePin(clip.id)}
            className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs transition ${
              clip.is_pinned
                ? "border-amber-500/40 bg-amber-500/15 text-amber-300"
                : "border-zinc-700 bg-zinc-900 text-zinc-300 hover:bg-zinc-800"
            }`}
          >
            {clip.is_pinned ? (
              <>
                <PinOff className="h-3.5 w-3.5" />
                Unpin
              </>
            ) : (
              <>
                <Pin className="h-3.5 w-3.5" />
                Pin
              </>
            )}
          </button>

          <button
            type="button"
            onClick={() => onOpenShortcutModal(clip)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-300 hover:bg-zinc-800"
          >
            <Keyboard className="h-3.5 w-3.5" />
            {clip.shortcut ? clip.shortcut : "Shortcut"}
          </button>
        </div>

        <div className="flex items-center gap-2">
          <div className="flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-900 px-2 py-1">
            <FolderInput className="h-3.5 w-3.5 text-zinc-400" />
            <select
              value={clip.folder_id ?? ""}
              onChange={(e) =>
                onMoveToFolder(clip.id, e.target.value || null)
              }
              className="bg-transparent text-xs text-zinc-200 outline-none"
            >
              <option value="" className="bg-zinc-900">
                No Folder
              </option>
              {folders.map((f) => (
                <option key={f.id} value={f.id} className="bg-zinc-900">
                  {f.name}
                </option>
              ))}
            </select>
          </div>

          <button
            type="button"
            onClick={() => onDelete(clip.id)}
            title="Delete clip"
            className="rounded-lg border border-zinc-800 p-1.5 text-zinc-400 hover:border-red-500/40 hover:bg-red-500/10 hover:text-red-400"
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div className="flex-1 overflow-auto p-4">
        {clip.kind === "image" ? (
          <div className="flex flex-col items-center justify-center gap-3 rounded-xl border border-zinc-800 bg-zinc-900/50 p-4">
            {imageUrl ? (
              <img
                src={imageUrl}
                alt={clip.title}
                className="max-h-[420px] rounded-lg object-contain shadow-md"
              />
            ) : (
              <div className="py-12 text-xs text-zinc-500">
                Loading image preview...
              </div>
            )}
            <div className="text-xs text-zinc-400">
              {clip.image_width} × {clip.image_height} px
            </div>
          </div>
        ) : clip.kind === "code" ? (
          <pre className="overflow-x-auto rounded-xl border border-zinc-800 bg-zinc-900/90 p-4 font-mono text-xs leading-relaxed text-zinc-200">
            <code>{clip.content_text}</code>
          </pre>
        ) : clip.kind === "url" ? (
          <div className="rounded-xl border border-zinc-800 bg-zinc-900/70 p-4">
            <div className="mb-1 text-[11px] font-semibold tracking-wider text-emerald-400 uppercase">
              URL
            </div>
            <div className="font-mono text-sm break-all text-emerald-300">
              {clip.content_text}
            </div>
          </div>
        ) : (
          <div className="rounded-xl border border-zinc-800 bg-zinc-900/70 p-4 text-sm whitespace-pre-wrap break-words text-zinc-200">
            {clip.content_text}
          </div>
        )}
      </div>

      <div className="flex items-center justify-between border-t border-zinc-800/80 px-4 py-2 text-[11px] text-zinc-500">
        <span>Used {clip.use_count} times</span>
        <span>Captured {new Date(clip.created_at).toLocaleString()}</span>
      </div>
    </div>
  );
}

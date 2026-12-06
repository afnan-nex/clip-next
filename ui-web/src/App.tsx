import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  type AppStats,
  type ClipItem,
  type ClipKind,
  type Folder,
} from "./api/tauri";
import { ClipDetail } from "./components/ClipDetail";
import { ClipList } from "./components/ClipList";
import { SearchBar } from "./components/SearchBar";
import { ShortcutModal } from "./components/ShortcutModal";
import { Sidebar } from "./components/Sidebar";

export function App() {
  const [clips, setClips] = useState<ClipItem[]>([]);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [stats, setStats] = useState<AppStats>({
    total_clips: 0,
    pinned_clips: 0,
    folder_count: 0,
  });

  const [searchText, setSearchText] = useState("");
  const [selectedKind, setSelectedKind] = useState<ClipKind | null>(null);
  const [selectedFolderId, setSelectedFolderId] = useState<string | null>(null);
  const [pinnedOnly, setPinnedOnly] = useState(false);
  const [selectedClipId, setSelectedClipId] = useState<string | null>(null);

  const [shortcutClip, setShortcutClip] = useState<ClipItem | null>(null);
  const [newSnippetOpen, setNewSnippetOpen] = useState(false);
  const [newSnippetText, setNewSnippetText] = useState("");
  const [toast, setToast] = useState<string | null>(null);

  const searchInputRef = useRef<HTMLInputElement | null>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
  }, []);

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), 3200);
    return () => clearTimeout(t);
  }, [toast]);

  const refreshData = useCallback(async () => {
    try {
      const [nextClips, nextFolders, nextStats] = await Promise.all([
        api.searchClips({
          text: searchText || null,
          kind: selectedKind,
          folder_id: selectedFolderId,
          pinned_only: pinnedOnly,
          limit: 250,
        }),
        api.listFolders(),
        api.getStats(),
      ]);

      setClips(nextClips);
      setFolders(nextFolders);
      setStats(nextStats);

      setSelectedClipId((prev) => {
        if (prev && nextClips.some((c) => c.id === prev)) return prev;
        return nextClips[0]?.id ?? null;
      });
    } catch (err) {
      showToast(`Error loading clips: ${String(err)}`);
    }
  }, [searchText, selectedKind, selectedFolderId, pinnedOnly, showToast]);

  useEffect(() => {
    void refreshData();
  }, [refreshData]);

  useEffect(() => {
    const unlistenPromise = listen("clips-changed", () => {
      void refreshData();
    });
    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
    };
  }, [refreshData]);

  const handlePaste = useCallback(
    async (id: string, simulate: boolean) => {
      try {
        const outcome = await api.pasteClip(id, simulate);
        if (outcome.note) {
          showToast(outcome.note);
        } else if (outcome.simulated_paste) {
          showToast("Pasted snippet");
        } else {
          showToast("Copied to clipboard");
        }
      } catch (err) {
        showToast(`Paste failed: ${String(err)}`);
      }
    },
    [showToast]
  );

  // Keyboard shortcuts inside the app window
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (shortcutClip || newSnippetOpen) return;

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        searchInputRef.current?.focus();
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key >= "1" && e.key <= "9") {
        const idx = Number(e.key) - 1;
        const target = clips[idx];
        if (target) {
          e.preventDefault();
          void handlePaste(target.id, true);
        }
        return;
      }

      const activeTag = document.activeElement?.tagName;
      const inSelect = activeTag === "SELECT";
      if (inSelect) return;

      if (e.key === "ArrowDown") {
        e.preventDefault();
        if (clips.length === 0) return;
        const idx = clips.findIndex((c) => c.id === selectedClipId);
        const next = clips[(idx + 1) % clips.length];
        if (next) setSelectedClipId(next.id);
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        if (clips.length === 0) return;
        const idx = clips.findIndex((c) => c.id === selectedClipId);
        const prev = clips[(idx - 1 + clips.length) % clips.length];
        if (prev) setSelectedClipId(prev.id);
      } else if (
        e.key === "Enter" &&
        activeTag !== "BUTTON" &&
        selectedClipId
      ) {
        e.preventDefault();
        void handlePaste(selectedClipId, true);
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    clips,
    selectedClipId,
    shortcutClip,
    newSnippetOpen,
    handlePaste,
  ]);

  const selectedClip = clips.find((c) => c.id === selectedClipId) ?? null;

  const handleCreateManualSnippet = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newSnippetText.trim()) return;
    try {
      await api.createManualClip(newSnippetText, selectedFolderId);
      setNewSnippetText("");
      setNewSnippetOpen(false);
      await refreshData();
      showToast("Snippet saved");
    } catch (err) {
      showToast(`Failed to save snippet: ${String(err)}`);
    }
  };

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-zinc-950 text-zinc-100">
      <Sidebar
        stats={stats}
        folders={folders}
        selectedKind={selectedKind}
        selectedFolderId={selectedFolderId}
        pinnedOnly={pinnedOnly}
        onSelectAll={() => {
          setPinnedOnly(false);
          setSelectedKind(null);
          setSelectedFolderId(null);
        }}
        onSelectPinned={() => {
          setPinnedOnly(true);
          setSelectedKind(null);
          setSelectedFolderId(null);
        }}
        onSelectKind={(kind) => {
          setPinnedOnly(false);
          setSelectedKind(kind);
        }}
        onSelectFolder={(folderId) => {
          setPinnedOnly(false);
          setSelectedKind(null);
          setSelectedFolderId((prev) => (prev === folderId ? null : folderId));
        }}
        onCreateFolder={async (name) => {
          await api.createFolder(name);
          await refreshData();
        }}
        onDeleteFolder={async (id) => {
          await api.deleteFolder(id);
          if (selectedFolderId === id) setSelectedFolderId(null);
          await refreshData();
        }}
        onClearUnpinned={async () => {
          const count = await api.clearUnpinned();
          await refreshData();
          showToast(
            count > 0
              ? `Cleared unpinned clips (${count} images removed)`
              : "Cleared unpinned clips"
          );
        }}
      />

      <div className="flex min-w-0 flex-1 flex-col">
        <SearchBar
          inputRef={searchInputRef}
          value={searchText}
          onChange={setSearchText}
          onNewSnippet={() => setNewSnippetOpen(true)}
        />

        <div className="flex min-h-0 flex-1">
          <div className="flex w-80 shrink-0 flex-col border-r border-zinc-800/80 bg-zinc-950/50">
            <ClipList
              clips={clips}
              folders={folders}
              selectedId={selectedClipId}
              onSelect={setSelectedClipId}
              onQuickPaste={(id) => void handlePaste(id, true)}
            />
          </div>

          <main className="min-w-0 flex-1 bg-zinc-950">
            <ClipDetail
              clip={selectedClip}
              folders={folders}
              onPaste={handlePaste}
              onTogglePin={async (id) => {
                await api.togglePin(id);
                await refreshData();
              }}
              onMoveToFolder={async (id, folderId) => {
                await api.moveClipToFolder(id, folderId);
                await refreshData();
              }}
              onOpenShortcutModal={(clip) => setShortcutClip(clip)}
              onDelete={async (id) => {
                await api.deleteClip(id);
                await refreshData();
              }}
            />
          </main>
        </div>
      </div>

      {shortcutClip && (
        <ShortcutModal
          clip={shortcutClip}
          onSave={async (shortcut) => {
            await api.assignClipShortcut(shortcutClip.id, shortcut);
            await refreshData();
            showToast(
              shortcut
                ? `Assigned shortcut ${shortcut}`
                : "Shortcut cleared"
            );
          }}
          onClose={() => setShortcutClip(null)}
        />
      )}

      {newSnippetOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs">
          <form
            onSubmit={handleCreateManualSnippet}
            className="w-full max-w-lg rounded-xl border border-zinc-800 bg-zinc-900 p-5 shadow-2xl"
          >
            <h2 className="text-sm font-semibold text-zinc-100">
              Save New Snippet
            </h2>
            <p className="mt-1 text-xs text-zinc-400">
              Text, URLs, and code are automatically classified.
            </p>
            <textarea
              autoFocus
              rows={6}
              value={newSnippetText}
              onChange={(e) => setNewSnippetText(e.target.value)}
              placeholder="Paste or type snippet content..."
              className="mt-3 w-full rounded-lg border border-zinc-700 bg-zinc-950 p-3 font-mono text-xs text-zinc-100 outline-none focus:border-blue-500"
            />
            <div className="mt-3 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setNewSnippetOpen(false)}
                className="rounded-lg border border-zinc-700 px-3 py-1.5 text-xs text-zinc-300 hover:bg-zinc-800"
              >
                Cancel
              </button>
              <button
                type="submit"
                className="rounded-lg bg-blue-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-blue-500"
              >
                Save Snippet
              </button>
            </div>
          </form>
        </div>
      )}

      {toast && (
        <div className="fixed right-4 bottom-4 z-50 rounded-lg border border-zinc-700 bg-zinc-900 px-3.5 py-2 text-xs text-zinc-100 shadow-lg">
          {toast}
        </div>
      )}
    </div>
  );
}
export default App;

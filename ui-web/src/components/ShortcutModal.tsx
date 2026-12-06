import { useState } from "react";
import { Keyboard, X } from "lucide-react";
import type { ClipItem } from "../api/tauri";

interface ShortcutModalProps {
  clip: ClipItem;
  onSave: (shortcut: string | null) => Promise<void>;
  onClose: () => void;
}

export function ShortcutModal({ clip, onSave, onClose }: ShortcutModalProps) {
  const [value, setValue] = useState(clip.shortcut ?? "");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) {
      return;
    }
    e.preventDefault();
    const parts: string[] = [];
    if (e.ctrlKey || e.metaKey) parts.push("CmdOrControl");
    if (e.altKey) parts.push("Alt");
    if (e.shiftKey) parts.push("Shift");

    const key = e.key.length === 1 ? e.key.toUpperCase() : e.key;
    parts.push(key);
    setValue(parts.join("+"));
    setError(null);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setError(null);
    try {
      await onSave(value.trim() || null);
      onClose();
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs">
      <div className="w-full max-w-md rounded-xl border border-zinc-800 bg-zinc-900 p-5 shadow-2xl">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
            <Keyboard className="h-4 w-4 text-blue-400" />
            Assign Global Paste Shortcut
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <p className="mt-2 truncate text-xs text-zinc-400">
          Snippet: <span className="text-zinc-200">{clip.title}</span>
        </p>

        <form onSubmit={handleSubmit} className="mt-4 space-y-3">
          <div>
            <label className="mb-1 block text-xs text-zinc-400">
              Press your desired key combination (e.g. CmdOrControl+Alt+1)
            </label>
            <input
              autoFocus
              type="text"
              value={value}
              onKeyDown={handleKeyDown}
              onChange={(e) => setValue(e.target.value)}
              placeholder="Press keys or type shortcut..."
              className="w-full rounded-lg border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-sm text-zinc-100 outline-none focus:border-blue-500"
            />
          </div>

          {error && (
            <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
              {error}
            </div>
          )}

          <div className="flex items-center justify-between pt-1">
            <button
              type="button"
              onClick={async () => {
                setSaving(true);
                try {
                  await onSave(null);
                  onClose();
                } catch (err) {
                  setError(String(err));
                } finally {
                  setSaving(false);
                }
              }}
              disabled={saving}
              className="rounded-lg px-3 py-1.5 text-xs text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
            >
              Clear Shortcut
            </button>

            <div className="flex gap-2">
              <button
                type="button"
                onClick={onClose}
                className="rounded-lg border border-zinc-700 px-3 py-1.5 text-xs text-zinc-300 hover:bg-zinc-800"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={saving}
                className="rounded-lg bg-blue-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-blue-500 disabled:opacity-50"
              >
                Save Shortcut
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
}

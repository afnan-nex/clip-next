import { Plus, Search, X } from "lucide-react";

interface SearchBarProps {
  inputRef: React.RefObject<HTMLInputElement | null>;
  value: string;
  onChange: (value: string) => void;
  onNewSnippet: () => void;
}

export function SearchBar({
  inputRef,
  value,
  onChange,
  onNewSnippet,
}: SearchBarProps) {
  return (
    <header className="flex items-center gap-3 border-b border-zinc-800/80 bg-zinc-950/80 px-4 py-3">
      <div className="relative flex-1">
        <Search className="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-zinc-500" />
        <input
          ref={inputRef}
          type="text"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          placeholder="Search clipboard history (text, URLs, code, language)..."
          className="w-full rounded-lg border border-zinc-800 bg-zinc-900/90 py-2 pr-8 pl-9 text-sm text-zinc-100 placeholder-zinc-500 outline-none transition focus:border-blue-500/70 focus:ring-1 focus:ring-blue-500/30"
        />
        {value && (
          <button
            type="button"
            onClick={() => onChange("")}
            className="absolute top-1/2 right-2.5 -translate-y-1/2 rounded p-0.5 text-zinc-500 hover:text-zinc-200"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        )}
      </div>

      <button
        type="button"
        onClick={onNewSnippet}
        className="flex shrink-0 items-center gap-1.5 rounded-lg bg-blue-600 px-3 py-2 text-xs font-medium text-white shadow-sm transition hover:bg-blue-500"
      >
        <Plus className="h-3.5 w-3.5" />
        New Snippet
      </button>
    </header>
  );
}

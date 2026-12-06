import { invoke } from "@tauri-apps/api/core";
import type { AppStats } from "../bindings/AppStats";
import type { ClipItem } from "../bindings/ClipItem";
import type { Folder } from "../bindings/Folder";
import type { PasteOutcome } from "../bindings/PasteOutcome";
import type { SearchQuery } from "../bindings/SearchQuery";

export type { AppStats, ClipItem, Folder, PasteOutcome, SearchQuery };
export type { ClipKind } from "../bindings/ClipKind";

export const api = {
  searchClips: (query: SearchQuery): Promise<ClipItem[]> =>
    invoke("search_clips", { query }),

  getStats: (): Promise<AppStats> => invoke("get_stats"),

  getClipImageDataUrl: (id: string): Promise<string> =>
    invoke("get_clip_image_data_url", { id }),

  togglePin: (id: string): Promise<ClipItem> =>
    invoke("toggle_pin", { id }),

  moveClipToFolder: (id: string, folderId: string | null): Promise<ClipItem> =>
    invoke("move_clip_to_folder", { id, folderId }),

  assignClipShortcut: (id: string, shortcut: string | null): Promise<ClipItem> =>
    invoke("assign_clip_shortcut", { id, shortcut }),

  pasteClip: (id: string, simulatePaste: boolean): Promise<PasteOutcome> =>
    invoke("paste_clip", { id, simulatePaste }),

  deleteClip: (id: string): Promise<void> =>
    invoke("delete_clip", { id }),

  clearUnpinned: (): Promise<number> => invoke("clear_unpinned"),

  listFolders: (): Promise<Folder[]> => invoke("list_folders"),

  createFolder: (name: string, color?: string | null): Promise<Folder> =>
    invoke("create_folder", { name, color: color ?? null }),

  renameFolder: (id: string, name: string): Promise<Folder> =>
    invoke("rename_folder", { id, name }),

  deleteFolder: (id: string): Promise<void> =>
    invoke("delete_folder", { id }),

  createManualClip: (
    text: string,
    folderId: string | null
  ): Promise<ClipItem | null> =>
    invoke("create_manual_clip", { text, folderId }),
};

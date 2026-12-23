import { create } from 'zustand';
import { invoke } from '@tauri-apps/api/core';

/** Long operations over the whole archive: only one at a time */
export type ArchiveTask = 'rescan' | 'thumbnails' | 'dates' | 'similar' | 'export';

interface UIState {
  settingsOpen: boolean;
  toggleSettings: () => void;
  closeSettings: () => void;
  archiveTask: ArchiveTask | null;
  setArchiveTask: (task: ArchiveTask | null) => void;
  /** Bumped after thumbnails are regenerated in place, so every thumbnail
   *  <img> can append it as a cache-busting query param — the asset-protocol
   *  URL is otherwise unchanged (thumbnail paths are deterministic) and the
   *  WebView may keep serving the stale cached image. */
  thumbnailCacheBust: number;
  bumpThumbnailCacheBust: () => void;
  /** Paths the last rescan could not read, shown by `RescanReport`; empty = nothing to report */
  rescanUnreadable: string[];
  setRescanUnreadable: (paths: string[]) => void;
  /** Items in the archive's Trash folder (topbar dot) */
  trashCount: number;
  refreshTrashCount: () => Promise<void>;
}

export const useUIStore = create<UIState>((set) => ({
  settingsOpen: false,
  toggleSettings: () => set((s) => ({ settingsOpen: !s.settingsOpen })),
  closeSettings: () => set({ settingsOpen: false }),
  archiveTask: null,
  setArchiveTask: (archiveTask) => set({ archiveTask }),
  thumbnailCacheBust: 0,
  bumpThumbnailCacheBust: () => set({ thumbnailCacheBust: Date.now() }),
  rescanUnreadable: [],
  setRescanUnreadable: (rescanUnreadable) => set({ rescanUnreadable }),
  trashCount: 0,
  refreshTrashCount: async () => {
    try {
      set({ trashCount: await invoke<number>('get_trash_count') });
    } catch {
      set({ trashCount: 0 });
    }
  },
}));

import { create } from 'zustand';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useUIStore } from './uiStore';

export interface ScannedImage {
  path: string;
  filename: string;
  size: number;
}

export interface AnalyzedImage {
  path: string;
  filename: string;
  size: number;
  hash: string;
  taken_at: string | null;
  width: number | null;
  height: number | null;
  has_exif: boolean;
  date_source: string | null;
  conflict: ConflictInfo | null;
  media_type: string;
  duration_ms: number | null;
}

export interface ConflictInfo {
  existing_id: string;
  existing_path: string;
  existing_date: string | null;
}

export interface ImportPlan {
  images: AnalyzedImage[];
  total_size: number;
  conflicts_count: number;
}

export interface ImportResolution {
  hash: string;
  action: 'Skip' | 'Replace' | 'KeepBoth';
}

export interface ImportResult {
  imported: number;
  skipped: number;
  errors: string[];
  imported_sources: string[];
  group_id?: number | null;
}

/** Backend `ScanResult`: what the source holds, including what will not be imported (paths). */
interface ScanResult {
  images: ScannedImage[];
  unsupported: string[];
  unreadable: string[];
}

export type ImportPhase = 'idle' | 'scanning' | 'analyzing' | 'thumbnailing' | 'review' | 'importing' | 'complete' | 'error';

/** Phases that lock source/destination: changing them mid-run would mix results. */
export const isBusyPhase = (phase: ImportPhase) =>
  phase === 'scanning' || phase === 'analyzing' || phase === 'thumbnailing' || phase === 'importing';

/** A scanned folder lists its children; a single file lists itself. */
export const isFolderSource = (s: ImportState) =>
  s.scannedImages.length > 0 && s.scannedImages[0].path !== s.sourcePath;

/** Name of the group the import will create, or null for none. */
export const selectGroupName = (s: ImportState) =>
  (s.createGroup && isFolderSource(s) && s.groupName.trim()) || null;

interface ImportState {
  phase: ImportPhase;
  sourcePath: string;
  archivePath: string;
  scannedImages: ScannedImage[];
  /** Paths left out of the import: format not supported, or could not be read */
  unsupported: string[];
  unreadable: string[];
  analyzedImages: AnalyzedImage[];
  importPlan: ImportPlan | null;
  resolutions: ImportResolution[];
  progress: { current: number; total: number; currentFile: string };
  result: ImportResult | null;
  error: string | null;
  /** Folder sources only: group the imported items under `groupName` */
  createGroup: boolean;
  groupName: string;
  setCreateGroup: (createGroup: boolean) => void;
  setGroupName: (groupName: string) => void;
  setSourcePath: (path: string) => void;
  setArchivePath: (path: string) => Promise<void>;
  startAnalysis: () => Promise<void>;
  setResolution: (hash: string, action: ImportAction) => void;
  setAllResolutions: (action: ImportAction) => void;
  startImport: () => Promise<void>;
  reset: () => void;
}

export type ImportAction = 'Skip' | 'Replace' | 'KeepBoth';

export const useImportStore = create<ImportState>((set, get) => ({
  phase: 'idle',
  sourcePath: '',
  archivePath: '',
  scannedImages: [],
  unsupported: [],
  unreadable: [],
  analyzedImages: [],
  importPlan: null,
  resolutions: [],
  progress: { current: 0, total: 0, currentFile: '' },
  result: null,
  error: null,
  createGroup: false,
  groupName: '',

  setCreateGroup: (createGroup) => set({ createGroup }),
  setGroupName: (groupName) => set({ groupName }),

  // New source: the previous analysis no longer applies
  setSourcePath: (path) => {
    if (isBusyPhase(get().phase)) return;
    discardUnimportedThumbnails(get().analyzedImages, get().archivePath);
    const groupName = path.split(/[\\/]/).filter(Boolean).pop() ?? '';
    set({ sourcePath: path, createGroup: false, groupName, ...EMPTY_ANALYSIS });
  },

  // New destination: hashes stay valid, only conflicts and thumbnails depend on the archive
  setArchivePath: async (path) => {
    const { phase, analyzedImages, archivePath } = get();
    if (isBusyPhase(phase) || path === archivePath) return;
    if (analyzedImages.length === 0) { set({ archivePath: path }); return; }
    // Lock at once: the current plan belongs to the old archive
    set({ archivePath: path, phase: 'analyzing', progress: { current: 0, total: 0, currentFile: '' } });
    discardUnimportedThumbnails(analyzedImages, archivePath);
    try {
      await planAndThumbnail(analyzedImages, path, set, get);
    } catch (e) {
      set({ error: String(e), phase: 'error' });
    }
  },

  startAnalysis: async () => {
    const { sourcePath, archivePath } = get();
    if (!sourcePath || !archivePath || isBusyPhase(get().phase)) return;

    set({ phase: 'scanning', error: null });

    let scan: ScanResult;
    try {
      scan = await invoke<ScanResult>('scan_source', { sourcePath });
    } catch (e) {
      set({ error: String(e), phase: 'error' });
      return;
    }
    const { images: scannedImages, unsupported, unreadable } = scan;
    if (scannedImages.length === 0) {
      set({ ...EMPTY_ANALYSIS, unsupported, unreadable, importPlan: { images: [], total_size: 0, conflicts_count: 0 }, phase: 'review' });
      return;
    }

    set({ scannedImages, unsupported, unreadable, phase: 'analyzing', progress: { current: 0, total: scannedImages.length, currentFile: '' } });

    const unlisten = await listen<{ current: number; total: number; filename: string }>(
      'analyze_progress',
      (e) => set({
        progress: {
          current: Math.max(get().progress.current, e.payload.current),
          total: e.payload.total,
          currentFile: e.payload.filename,
        },
      })
    );

    try {
      const { images: analyzed, failed } = await invoke<{ images: AnalyzedImage[]; failed: string[] }>(
        'analyze_images', { scanned: scannedImages },
      );
      if (failed.length > 0) set({ unreadable: [...unreadable, ...failed] });
      await planAndThumbnail(analyzed, archivePath, set, get);
    } catch (e) {
      set({ error: String(e), phase: 'error' });
    } finally {
      unlisten();
    }
  },

  setResolution: (hash, action) => {
    const { resolutions } = get();
    const existing = resolutions.find(r => r.hash === hash);
    if (existing) {
      set({ resolutions: resolutions.map(r => r.hash === hash ? { ...r, action } : r) });
    } else {
      set({ resolutions: [...resolutions, { hash, action }] });
    }
  },

  setAllResolutions: (action) => {
    const { resolutions } = get();
    set({ resolutions: resolutions.map(r => ({ ...r, action })) });
  },

  startImport: async () => {
    const { importPlan, resolutions, archivePath } = get();
    const groupName = selectGroupName(get());
    if (!importPlan) return;

    set({ phase: 'importing', progress: { current: 0, total: importPlan.images.length, currentFile: '' } });

    const unlisten = await listen<{ current: number; total: number; filename: string }>(
      'import_progress',
      (e) => set({
        progress: {
          current: Math.max(get().progress.current, e.payload.current),
          total: e.payload.total,
          currentFile: e.payload.filename,
        },
      })
    );

    try {
      const result = await invoke<ImportResult>('execute_import', {
        plan: importPlan,
        resolutions,
        archivePath,
        groupName,
      });

      set({
        result,
        phase: 'complete',
        progress: { current: result.imported, total: importPlan.images.length, currentFile: '' },
      });
      // Replace can bring a trashed duplicate back out of the Trash
      useUIStore.getState().refreshTrashCount();
    } catch (e) {
      set({ error: String(e), phase: 'error' });
    } finally {
      unlisten();
    }
  },

  reset: () => {
    invoke('cleanup_temp_thumbnails').catch(() => {});
    discardUnimportedThumbnails(get().analyzedImages, get().archivePath);
    set({ sourcePath: '', archivePath: '', ...EMPTY_ANALYSIS, result: null });
  },
}));

const EMPTY_ANALYSIS = {
  phase: 'idle' as ImportPhase,
  scannedImages: [],
  unsupported: [],
  unreadable: [],
  analyzedImages: [],
  importPlan: null,
  resolutions: [],
  progress: { current: 0, total: 0, currentFile: '' },
  error: null,
};

/** Removes thumbnails pre-generated in `archivePath` for items that were never imported. */
function discardUnimportedThumbnails(analyzed: AnalyzedImage[], archivePath: string) {
  if (analyzed.length === 0 || !archivePath) return;
  invoke('cleanup_unimported_thumbnails', {
    hashes: analyzed.map(img => img.hash),
    archivePath,
  }).catch(() => {});
}

type SetState = (partial: Partial<ImportState>) => void;

/** Conflicts against `archivePath` + thumbnails into it, then review. Shared by analysis and destination change. */
async function planAndThumbnail(analyzed: AnalyzedImage[], archivePath: string, set: SetState, get: () => ImportState) {
  const plan = await invoke<ImportPlan>('create_import_plan', { images: analyzed, archivePath });

  set({ phase: 'thumbnailing', progress: { current: 0, total: plan.images.length, currentFile: '' } });

  const unlistenThumb = await listen<{ current: number; total: number }>(
    'thumb_progress',
    (e) => set({
      progress: {
        current: Math.max(get().progress.current, e.payload.current),
        total: e.payload.total,
        currentFile: '',
      },
    })
  );

  try {
    await invoke('pre_generate_all_thumbnails_batch', { analyzed: plan.images, archivePath });
  } catch { /* non-fatal */ }
  finally {
    unlistenThumb();
  }

  set({
    analyzedImages: plan.images,
    importPlan: plan,
    // Conflicts differ per archive: choices start over at Skip
    resolutions: plan.images
      .filter(img => img.conflict)
      .map(img => ({ hash: img.hash, action: 'Skip' as ImportAction })),
    phase: 'review',
  });
}

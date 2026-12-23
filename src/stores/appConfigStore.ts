import { create } from 'zustand';
import { invoke } from '@tauri-apps/api/core';

interface AppConfig {
  archive_path: string;
  language: 'en' | 'it';
  thumbnail_size: 'small' | 'medium' | 'large';
  group_cover_size: 'small' | 'medium' | 'large';
  timeline_preview_width: number;
  theme: 'system' | 'light' | 'dark';
}

interface AppConfigStore {
  config: AppConfig;
  setConfig: (config: Partial<AppConfig>) => void;
  /** Applies the config read from disk. The archive is not open yet: its path is only remembered. */
  restoreConfig: (saved: Partial<AppConfig>) => void;
}

// Path written to disk. Differs from `config.archive_path` when the last archive could not be opened
// (disk unplugged): saving another setting must not forget it. Closing the archive does.
let savedArchivePath = '';

export const useAppConfigStore = create<AppConfigStore>((set) => ({
  config: {
    archive_path: '',
    language: 'en',
    thumbnail_size: 'medium',
    group_cover_size: 'medium',
    timeline_preview_width: 380,
    theme: 'system',
  },
  setConfig: (newConfig) => set((state) => {
    const config = { ...state.config, ...newConfig };
    if (newConfig.archive_path !== undefined) savedArchivePath = newConfig.archive_path;
    invoke('save_config', { config: { ...config, archive_path: savedArchivePath } }).catch(console.error);
    return { config };
  }),
  restoreConfig: ({ archive_path, ...rest }) => {
    savedArchivePath = archive_path ?? '';
    set((state) => ({ config: { ...state.config, ...rest } }));
  },
}));
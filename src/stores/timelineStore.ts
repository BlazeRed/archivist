import { create } from 'zustand';
import { invoke } from '@tauri-apps/api/core';
import type { Image, GroupWithCount } from '../types';
import { takenMonth, takenYear } from '@/lib/dateKeys';

export interface TimelineFilter {
  yearFrom: number | null;
  yearTo: number | null;
  month: number | null;
  noDate: boolean;
  groupId: number | null;
  mediaType: 'all' | 'images' | 'videos';
}

interface TimelineState {
  allImages: Image[];
  images: Image[];
  loading: boolean;
  error: string | null;
  selectedImage: Image | null;
  previewImage: Image | null;
  filter: TimelineFilter;
  availableYears: number[];
  availableGroups: GroupWithCount[];
  fetchImages: () => Promise<void>;
  fetchGroups: () => Promise<void>;
  setFilter: (partial: Partial<TimelineFilter>) => Promise<void>;
  selectImage: (image: Image | null) => void;
  setPreviewImage: (image: Image | null) => void;
  updateImageFavourite: (imageId: string, isFavourite: boolean) => void;
  updateImageWebPath: (imageId: string, webPath: string) => void;
  /** Swaps in a row the backend changed (e.g. a new date), then re-sorts/re-filters via fetchImages. */
  replaceImage: (image: Image) => Promise<void>;
  clearImages: () => void;
}

export function applyClientFilter(all: Image[], filter: TimelineFilter, groupIds: Set<string> | null): Image[] {
  let result = all;

  if (filter.mediaType !== 'all') {
    result = result.filter(img =>
      filter.mediaType === 'images' ? img.media_type === 'image' : img.media_type === 'video'
    );
  }

  if (filter.groupId !== null && groupIds !== null) {
    result = result.filter(img => groupIds.has(img.id));
  }

  if (filter.noDate) {
    return result.filter(img => !img.taken_at);
  }

  if (filter.yearFrom !== null && filter.yearTo !== null) {
    result = result.filter(img => {
      if (!img.taken_at) return false;
      const y = takenYear(img.taken_at);
      return y >= filter.yearFrom! && y <= filter.yearTo!;
    });
    if (filter.yearFrom === filter.yearTo && filter.month !== null) {
      result = result.filter(img => {
        if (!img.taken_at) return false;
        return takenMonth(img.taken_at) === filter.month;
      });
    }
  }

  return result;
}

export const EMPTY_FILTER: TimelineFilter = { yearFrom: null, yearTo: null, month: null, noDate: false, groupId: null, mediaType: 'all' };

/** Merges a filter change and keeps it consistent. Shared with filters that live outside the store (AddMediaModal). */
export function normalizeFilter(prev: TimelineFilter, partial: Partial<TimelineFilter>): TimelineFilter {
  const next = { ...prev, ...partial };
  if (partial.noDate) { next.yearFrom = null; next.yearTo = null; next.month = null; next.groupId = null; }
  // reset month when year range cleared or spans multiple years
  if (next.yearFrom === null || next.yearTo === null || next.yearFrom !== next.yearTo) next.month = null;
  if (partial.groupId !== undefined && partial.groupId !== null) next.noDate = false;
  return next;
}

export const useTimelineStore = create<TimelineState>((set, get) => ({
  allImages: [],
  images: [],
  loading: false,
  error: null,
  selectedImage: null,
  previewImage: null,
  filter: EMPTY_FILTER,
  availableYears: [],
  availableGroups: [],

  fetchImages: async () => {
    set({ loading: true, error: null });
    try {
      const allImages = await invoke<Image[]>('get_all_images');
      const years = [...new Set(
        allImages.filter(img => img.taken_at).map(img => takenYear(img.taken_at!))
      )].sort((a, b) => b - a);

      const { filter } = get();
      let groupIds: Set<string> | null = null;
      if (filter.groupId !== null) {
        const ids = await invoke<string[]>('get_images_in_group', { groupId: filter.groupId });
        groupIds = new Set(ids);
      }

      const images = applyClientFilter(allImages, filter, groupIds);
      const { selectedImage, previewImage } = get();
      // The fresh row, not the old one: a rescan may have changed its paths
      const fresh = (img: Image | null) => (img && allImages.find(i => i.id === img.id)) ?? null;
      set({
        allImages,
        images,
        availableYears: years,
        loading: false,
        selectedImage: fresh(selectedImage),
        previewImage: fresh(previewImage),
      });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },

  fetchGroups: async () => {
    try {
      const availableGroups = await invoke<GroupWithCount[]>('get_all_groups');
      set({ availableGroups });
    } catch {
      // non-critical
    }
  },

  setFilter: async (partial) => {
    const newFilter = normalizeFilter(get().filter, partial);

    set({ filter: newFilter });

    const { allImages } = get();
    let groupIds: Set<string> | null = null;
    if (newFilter.groupId !== null) {
      try {
        const ids = await invoke<string[]>('get_images_in_group', { groupId: newFilter.groupId });
        groupIds = new Set(ids);
      } catch {
        groupIds = new Set();
      }
    }

    set({ images: applyClientFilter(allImages, newFilter, groupIds) });
  },

  selectImage: (image) => set({ selectedImage: image }),
  setPreviewImage: (image) => set({ previewImage: image }),
  updateImageFavourite: (imageId, isFavourite) => set((s) => ({
    allImages: s.allImages.map(img => img.id === imageId ? { ...img, is_favourite: isFavourite } : img),
    images: s.images.map(img => img.id === imageId ? { ...img, is_favourite: isFavourite } : img),
    previewImage: s.previewImage?.id === imageId ? { ...s.previewImage, is_favourite: isFavourite } : s.previewImage,
    selectedImage: s.selectedImage?.id === imageId ? { ...s.selectedImage, is_favourite: isFavourite } : s.selectedImage,
  })),
  updateImageWebPath: (imageId, webPath) => set((s) => ({
    allImages: s.allImages.map(img => img.id === imageId ? { ...img, web_path: webPath } : img),
    images: s.images.map(img => img.id === imageId ? { ...img, web_path: webPath } : img),
    previewImage: s.previewImage?.id === imageId ? { ...s.previewImage, web_path: webPath } : s.previewImage,
    selectedImage: s.selectedImage?.id === imageId ? { ...s.selectedImage, web_path: webPath } : s.selectedImage,
  })),
  replaceImage: async (image) => {
    set((s) => ({
      previewImage: s.previewImage?.id === image.id ? image : s.previewImage,
      selectedImage: s.selectedImage?.id === image.id ? image : s.selectedImage,
    }));
    await get().fetchImages();
  },
  clearImages: () => set({ allImages: [], images: [], previewImage: null }),
}));

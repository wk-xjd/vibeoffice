import { create } from 'zustand';
import type { ElementInfo } from '../lib/ipc';
import { previewAPI } from '../lib/ipc';

interface PreviewState {
  // Current file being previewed
  file: string | null;
  // Rendered HTML for the current page
  html: string;
  // All interactive elements on the current page
  elements: ElementInfo[];
  // Current page number
  page: number;
  totalPages: number;
  // Loading state while fetching cache
  loading: boolean;
  // Selected element
  selectedPath: string | null;
  selectedElement: ElementInfo | null;
  // Editing state
  editingPath: string | null;
  editingOriginalValue: string;
  // AI format dialog
  aiFormatOpen: boolean;
  aiFormatBusy: boolean;
  aiFormatHistory: FormatMessage[];

  // Actions
  openFile: (file: string) => void;
  closeFile: () => void;
  setRendered: (page: number, cacheKey: string, elements: ElementInfo[], totalPages: number) => void;
  selectElement: (path: string) => void;
  clearSelection: () => void;
  startEditing: (path: string, originalValue: string) => void;
  commitEdit: () => void;
  cancelEdit: () => void;
  openAIFormat: () => void;
  closeAIFormat: () => void;
  addFormatMessage: (msg: FormatMessage) => void;
  setAIFormatBusy: (busy: boolean) => void;
}

export interface FormatMessage {
  role: 'user' | 'assistant';
  content: string;
}

export const usePreviewStore = create<PreviewState>((set, get) => ({
  file: null,
  html: '',
  elements: [],
  page: 1,
  totalPages: 1,
  loading: false,
  selectedPath: null,
  selectedElement: null,
  editingPath: null,
  editingOriginalValue: '',
  aiFormatOpen: false,
  aiFormatBusy: false,
  aiFormatHistory: [],

  openFile: (file) => set({ file, page: 1, html: '', elements: [], selectedPath: null }),
  closeFile: () =>
    set({
      file: null,
      html: '',
      elements: [],
      selectedPath: null,
      selectedElement: null,
      editingPath: null,
      aiFormatOpen: false,
    }),

  setRendered: (page, cacheKey, elements, totalPages) => {
    set({ page, elements, totalPages, loading: true });
    // Async: read HTML from cache file
    previewAPI.readCache(cacheKey).then((html) => {
      // Only update if we're still on the same page
      if (get().page === page) {
        set({ html, loading: false });
      }
    }).catch((err) => {
      console.error('Failed to read preview cache:', err);
      set({ loading: false });
    });
  },

  selectElement: (path) => {
    const elem = get().elements.find((e) => e.path === path) || null;
    set({ selectedPath: path, selectedElement: elem });
  },

  clearSelection: () => set({ selectedPath: null, selectedElement: null }),

  startEditing: (path, originalValue) => set({ editingPath: path, editingOriginalValue: originalValue }),
  commitEdit: () => set({ editingPath: null, editingOriginalValue: '' }),
  cancelEdit: () => set({ editingPath: null, editingOriginalValue: '' }),

  openAIFormat: () => set({ aiFormatOpen: true, aiFormatHistory: [] }),
  closeAIFormat: () => set({ aiFormatOpen: false, aiFormatBusy: false, aiFormatHistory: [] }),
  addFormatMessage: (msg) =>
    set((state) => ({ aiFormatHistory: [...state.aiFormatHistory, msg] })),
  setAIFormatBusy: (busy) => set({ aiFormatBusy: busy }),
}));

import { useEffect } from 'react';
import { usePreviewStore } from '../../stores/preview-store';
import { previewAPI, listenPreviewEvents } from '../../lib/ipc';
import { DocCanvas } from './DocCanvas';
import { ElementOverlay } from './ElementOverlay';
import { InlineEditor } from './InlineEditor';
import { AIFormatDialog } from './AIFormatDialog';

interface Props {
  file: string;
}

/**
 * Interactive document preview — the new preview system with:
 * 1. Visual rendering (HTML from preview process)
 * 2. Element selection + property panel
 * 3. Inline text editing (double-click)
 * 4. AI format dialog
 */
export function InteractivePreview({ file }: Props) {
  const { page, totalPages } = usePreviewStore();
  const setRendered = usePreviewStore((s) => s.setRendered);
  const openFile = usePreviewStore((s) => s.openFile);

  // Initialize preview session
  useEffect(() => {
    openFile(file);
    previewAPI.open(file).then((result) => {
      setRendered(result.page, result.cache_key, result.elements, result.total_pages);
    });

    const unlisten = listenPreviewEvents((event) => {
      if (event.type === 'rendered') {
        setRendered(event.page, event.cacheKey, event.elements, event.totalPages);
      }
    });

    return () => {
      unlisten();
      previewAPI.close();
    };
  }, [file, openFile, setRendered]);

  const handlePageNav = async (targetPage: number) => {
    const result = await previewAPI.page(file, targetPage);
    setRendered(result.page, result.cache_key, result.elements, result.total_pages);
  };

  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      {/* Toolbar */}
      <div className="flex items-center justify-between px-3 py-1.5 border-b border-zinc-200 bg-zinc-50 text-xs">
        <div className="flex items-center gap-2">
          <button
            className="px-1.5 py-0.5 rounded hover:bg-zinc-200 disabled:opacity-30"
            onClick={() => page > 1 && handlePageNav(page - 1)}
            disabled={page <= 1}
          >
            &lt;
          </button>
          <span className="text-zinc-600">
            {page} / {totalPages}
          </span>
          <button
            className="px-1.5 py-0.5 rounded hover:bg-zinc-200 disabled:opacity-30"
            onClick={() => page < totalPages && handlePageNav(page + 1)}
            disabled={page >= totalPages}
          >
            &gt;
          </button>
        </div>
        <button
          className="px-2 py-0.5 rounded hover:bg-zinc-200 text-zinc-500"
          onClick={() => previewAPI.refresh()}
        >
          刷新
        </button>
      </div>

      {/* Main content: canvas + property panel */}
      <div className="flex-1 flex overflow-hidden">
        <DocCanvas />
        <ElementOverlay />
      </div>

      {/* Floating dialogs */}
      <InlineEditor />
      <AIFormatDialog />
    </div>
  );
}

import { useCallback, useRef, useEffect } from 'react';
import morphdom from 'morphdom';
import { usePreviewStore } from '../../stores/preview-store';
import { previewAPI } from '../../lib/ipc';

/**
 * Document rendering canvas — displays the annotated HTML from the preview process.
 * Uses morphdom for incremental DOM patching to preserve scroll position,
 * selection highlights, and contenteditable editing state across updates.
 */
export function DocCanvas() {
  const containerRef = useRef<HTMLDivElement>(null);
  const { html, file, selectedPath, editingPath } = usePreviewStore();
  const selectElement = usePreviewStore((s) => s.selectElement);
  const startEditing = usePreviewStore((s) => s.startEditing);

  // Patch DOM with morphdom when html changes
  useEffect(() => {
    if (!containerRef.current) return;

    if (!html) {
      containerRef.current.innerHTML = '';
      return;
    }

    // Build the target DOM tree
    const temp = document.createElement('div');
    temp.innerHTML = html;

    morphdom(containerRef.current, temp, {
      childrenOnly: true,
      onBeforeElUpdated(fromEl, toEl) {
        // Don't update elements currently being edited
        if (fromEl.getAttribute('contenteditable') === 'true') return false;
        // Preserve selection highlight
        if (fromEl.getAttribute('data-selected') === 'true') {
          toEl.setAttribute('data-selected', 'true');
        }
        return true;
      },
      onBeforeNodeDiscarded(node) {
        // Don't discard elements being edited
        if (node instanceof HTMLElement && node.getAttribute('contenteditable') === 'true') {
          return false;
        }
        return true;
      },
    });
  }, [html]);

  // Highlight selected element via CSS
  useEffect(() => {
    if (!containerRef.current) return;
    const prev = containerRef.current.querySelector('[data-selected="true"]');
    if (prev) prev.removeAttribute('data-selected');

    if (selectedPath) {
      const el = containerRef.current.querySelector(`[data-path="${selectedPath}"]`);
      if (el) el.setAttribute('data-selected', 'true');
    }
  }, [selectedPath, html]);

  const handleClick = useCallback(
    (e: React.MouseEvent) => {
      if (editingPath) return; // Don't change selection while editing
      const target = (e.target as HTMLElement).closest('[data-path]') as HTMLElement | null;
      if (!target || !file) return;

      const path = target.getAttribute('data-path')!;
      selectElement(path);
      previewAPI.select(file, path);
    },
    [file, editingPath, selectElement]
  );

  const handleDoubleClick = useCallback(
    (e: React.MouseEvent) => {
      const target = (e.target as HTMLElement).closest(
        '[data-editable="true"]'
      ) as HTMLElement | null;
      if (!target) return;

      const path = target.getAttribute('data-path')!;
      const currentText = target.textContent || '';
      startEditing(path, currentText);
    },
    [startEditing]
  );

  if (!html) {
    return (
      <div className="flex-1 flex items-center justify-center text-zinc-500">
        打开文档以预览
      </div>
    );
  }

  return (
    <div
      ref={containerRef}
      className="preview-canvas flex-1 overflow-auto p-4"
      onClick={handleClick}
      onDoubleClick={handleDoubleClick}
    />
  );
}

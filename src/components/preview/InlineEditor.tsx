import { useCallback, useEffect, useRef, useState } from 'react';
import { usePreviewStore } from '../../stores/preview-store';
import { previewAPI } from '../../lib/ipc';

/**
 * Inline text editor — appears when user double-clicks an editable element.
 * Renders a floating contenteditable overlay at the element's position.
 */
export function InlineEditor() {
  const { editingPath, editingOriginalValue, file } = usePreviewStore();
  const commitEdit = usePreviewStore((s) => s.commitEdit);
  const cancelEdit = usePreviewStore((s) => s.cancelEdit);
  const [value, setValue] = useState('');
  const inputRef = useRef<HTMLTextAreaElement>(null);

  // eslint-disable-next-line react-hooks/set-state-in-effect -- intentional: sync input value when editing target changes
  useEffect(() => {
    if (editingPath) {
      setValue(editingOriginalValue);
      setTimeout(() => inputRef.current?.focus(), 50);
    }
  }, [editingPath, editingOriginalValue]);

  const handleCommit = useCallback(async () => {
    if (!file || !editingPath) return;
    if (value !== editingOriginalValue) {
      await previewAPI.edit(file, editingPath, value);
    }
    commitEdit();
  }, [file, editingPath, value, editingOriginalValue, commitEdit]);

  const handleCancel = useCallback(() => {
    cancelEdit();
  }, [cancelEdit]);

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent) => {
      if (e.key === 'Enter' && !e.shiftKey) {
        e.preventDefault();
        handleCommit();
      } else if (e.key === 'Escape') {
        handleCancel();
      }
    },
    [handleCommit, handleCancel]
  );

  if (!editingPath) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/20">
      <div className="bg-white rounded-lg shadow-xl p-4 w-96 max-w-[90vw]">
        <div className="text-sm text-zinc-500 mb-2 truncate">
          编辑: {editingPath}
        </div>
        <textarea
          ref={inputRef}
          className="w-full border rounded p-2 text-sm min-h-[80px] resize-y focus:outline-none focus:ring-2 focus:ring-blue-500"
          value={value}
          onChange={(e) => setValue(e.target.value)}
          onKeyDown={handleKeyDown}
        />
        <div className="flex justify-end gap-2 mt-3">
          <button
            className="px-3 py-1.5 text-sm text-zinc-600 hover:bg-zinc-100 rounded"
            onClick={handleCancel}
          >
            取消 (Esc)
          </button>
          <button
            className="px-3 py-1.5 text-sm bg-blue-600 text-white rounded hover:bg-blue-700"
            onClick={handleCommit}
          >
            确认 (Enter)
          </button>
        </div>
      </div>
    </div>
  );
}

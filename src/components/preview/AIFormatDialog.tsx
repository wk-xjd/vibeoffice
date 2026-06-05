import { useCallback, useRef, useState } from 'react';
import { usePreviewStore } from '../../stores/preview-store';
import { previewAPI } from '../../lib/ipc';

/**
 * AI Format Dialog — a mini chat interface for adjusting element formatting.
 * User describes desired format changes in natural language, Agent generates commands.
 */
export function AIFormatDialog() {
  const { aiFormatOpen, aiFormatBusy, aiFormatHistory, selectedPath, selectedElement, file } =
    usePreviewStore();
  const closeAIFormat = usePreviewStore((s) => s.closeAIFormat);
  const addFormatMessage = usePreviewStore((s) => s.addFormatMessage);
  const setAIFormatBusy = usePreviewStore((s) => s.setAIFormatBusy);

  const [input, setInput] = useState('');
  const inputRef = useRef<HTMLInputElement>(null);

  const handleSubmit = useCallback(async () => {
    if (!input.trim() || !file || !selectedPath || !selectedElement) return;

    const instruction = input.trim();
    setInput('');
    addFormatMessage({ role: 'user', content: instruction });
    setAIFormatBusy(true);

    try {
      await previewAPI.aiFormat(file, selectedPath, instruction, selectedElement.properties);
      addFormatMessage({ role: 'assistant', content: '格式调整已发送，等待 Agent 处理...' });
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : String(e);
      addFormatMessage({ role: 'assistant', content: `错误: ${msg}` });
    } finally {
      setAIFormatBusy(false);
    }
  }, [input, file, selectedPath, selectedElement, addFormatMessage, setAIFormatBusy]);

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent) => {
      if (e.key === 'Enter' && !e.shiftKey) {
        e.preventDefault();
        handleSubmit();
      }
    },
    [handleSubmit]
  );

  if (!aiFormatOpen) return null;

  return (
    <div className="fixed bottom-4 right-4 w-80 bg-white rounded-lg shadow-2xl border border-zinc-200 flex flex-col max-h-[400px] z-50">
      {/* Header */}
      <div className="flex items-center justify-between px-3 py-2 border-b border-zinc-100">
        <span className="text-sm font-medium">AI 格式调整</span>
        <button
          className="text-zinc-400 hover:text-zinc-600 text-lg leading-none"
          onClick={closeAIFormat}
        >
          &times;
        </button>
      </div>

      {/* Element info */}
      {selectedElement && (
        <div className="px-3 py-1.5 bg-zinc-50 text-xs text-zinc-500 border-b border-zinc-100">
          <div className="truncate">已选中: {selectedPath}</div>
          <div>
            当前:{' '}
            {Object.entries(selectedElement.properties)
              .slice(0, 3)
              .map(([k, v]) => `${k}: ${v}`)
              .join(', ') || '无属性'}
          </div>
        </div>
      )}

      {/* Messages */}
      <div className="flex-1 overflow-y-auto p-3 space-y-2 min-h-[100px]">
        {aiFormatHistory.length === 0 && (
          <div className="text-xs text-zinc-400 text-center py-4">
            输入格式调整指令，如"改成深蓝色加粗48号"
          </div>
        )}
        {aiFormatHistory.map((msg, i) => (
          <div
            key={i}
            className={`text-xs p-2 rounded ${
              msg.role === 'user'
                ? 'bg-blue-50 text-blue-800 ml-6'
                : 'bg-zinc-100 text-zinc-700 mr-6'
            }`}
          >
            {msg.content}
          </div>
        ))}
      </div>

      {/* Input */}
      <div className="flex items-center gap-2 px-3 py-2 border-t border-zinc-100">
        <input
          ref={inputRef}
          className="flex-1 text-sm border rounded px-2 py-1.5 focus:outline-none focus:ring-1 focus:ring-blue-500"
          placeholder="描述格式变化..."
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={handleKeyDown}
          disabled={aiFormatBusy}
        />
        <button
          className="px-2.5 py-1.5 text-sm bg-blue-600 text-white rounded hover:bg-blue-700 disabled:opacity-50"
          onClick={handleSubmit}
          disabled={aiFormatBusy || !input.trim()}
        >
          发送
        </button>
      </div>
    </div>
  );
}

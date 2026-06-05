import { usePreviewStore } from '../../stores/preview-store';

/**
 * Element property panel — shows info about the currently selected element
 * and provides action buttons (edit, AI format, copy path).
 */
export function ElementOverlay() {
  const { selectedElement, selectedPath } = usePreviewStore();
  const startEditing = usePreviewStore((s) => s.startEditing);
  const openAIFormat = usePreviewStore((s) => s.openAIFormat);

  if (!selectedElement || !selectedPath) return null;

  return (
    <div className="w-56 border-l border-zinc-200 bg-zinc-50 p-3 text-xs overflow-y-auto flex-shrink-0">
      <div className="font-medium text-zinc-700 mb-2">选中元素</div>

      <div className="space-y-1.5 mb-3">
        <PropRow label="路径" value={selectedPath} />
        <PropRow label="类型" value={selectedElement.element_type} />
        {selectedElement.current_value && (
          <PropRow label="内容" value={selectedElement.current_value} truncate />
        )}
      </div>

      {Object.keys(selectedElement.properties).length > 0 && (
        <div className="mb-3">
          <div className="text-zinc-500 mb-1">样式属性</div>
          {Object.entries(selectedElement.properties).map(([k, v]) => (
            <PropRow key={k} label={k} value={v} />
          ))}
        </div>
      )}

      <div className="space-y-1.5 pt-2 border-t border-zinc-200">
        {selectedElement.editable && (
          <ActionButton
            label="✏ 编辑内容"
            onClick={() => startEditing(selectedPath, selectedElement.current_value || '')}
          />
        )}
        <ActionButton label="🤖 AI 调整" onClick={openAIFormat} />
        <ActionButton
          label="📋 复制路径"
          onClick={() => navigator.clipboard.writeText(selectedPath)}
        />
      </div>
    </div>
  );
}

function PropRow({ label, value, truncate }: { label: string; value: string; truncate?: boolean }) {
  return (
    <div className="flex justify-between gap-1">
      <span className="text-zinc-500 flex-shrink-0">{label}</span>
      <span className={`text-zinc-800 text-right ${truncate ? 'truncate max-w-[120px]' : ''}`}>
        {value}
      </span>
    </div>
  );
}

function ActionButton({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <button
      className="w-full text-left px-2 py-1.5 rounded hover:bg-zinc-200 transition-colors"
      onClick={onClick}
    >
      {label}
    </button>
  );
}

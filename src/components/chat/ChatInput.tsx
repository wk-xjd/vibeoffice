import { useState, useRef, useCallback, useEffect } from 'react';
import { Send, Square, Paperclip, MousePointer2, Sparkles, Zap, MessageSquare, ChevronDown } from 'lucide-react';
import { open } from '@tauri-apps/plugin-dialog';
import { useAppStore } from '../../stores/app-store';
import { agentAPI, type CreativeMode } from '../../lib/ipc';
import { cn } from '../../lib/utils';

const MODE_CONFIG: Record<CreativeMode, { icon: typeof Sparkles; label: string; color: string }> = {
  normal: { icon: MessageSquare, label: '普通', color: 'text-gray-500' },
  genesis: { icon: Sparkles, label: '创世', color: 'text-amber-500' },
  flow: { icon: Zap, label: '心流', color: 'text-indigo-500' },
};

interface ChatInputProps {
  onSend: (content: string) => void;
  onStop: () => void;
  streaming: boolean;
  disabled: boolean;
  placeholder?: string;
}

export default function ChatInput({ onSend, onStop, streaming, disabled, placeholder }: ChatInputProps) {
  const [input, setInput] = useState('');
  const [mode, setMode] = useState<CreativeMode>('normal');
  const [modeMenuOpen, setModeMenuOpen] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const selectedElement = useAppStore((s) => s.selectedElement);
  const setSelectedElement = useAppStore((s) => s.setSelectedElement);
  const session = useAppStore((s) => s.activeSession());

  const [modeLoading, setModeLoading] = useState(false);

  const handleModeChange = useCallback(async (newMode: CreativeMode) => {
    setMode(newMode);
    setModeMenuOpen(false);
    if (session) {
      setModeLoading(true);
      try {
        await agentAPI.setMode(session.id, newMode);
      } catch {
        // Revert on failure
        setMode(mode);
      } finally {
        setModeLoading(false);
      }
    }
  }, [session, mode]);

  const handleSubmit = useCallback(() => {
    let text = input.trim();
    if (!text || disabled) return;

    // Slash command shortcuts for mode switching
    if (text === '/genesis' || text === '/创世') {
      handleModeChange('genesis');
      setInput('');
      return;
    }
    if (text === '/flow' || text === '/心流') {
      handleModeChange('flow');
      setInput('');
      return;
    }
    if (text === '/normal' || text === '/普通') {
      handleModeChange('normal');
      setInput('');
      return;
    }

    // Inject selected element context
    if (selectedElement) {
      const fileName = selectedElement.file.split('/').pop() || selectedElement.file;
      text = `[选中元素: ${selectedElement.path} (${selectedElement.elementType}, 文件: ${fileName})] ${text}`;
    }

    onSend(text);
    setInput('');
    setSelectedElement(null);
    // Reset textarea height after send
    if (textareaRef.current) {
      textareaRef.current.style.height = 'auto';
    }
  }, [input, disabled, onSend, selectedElement, setSelectedElement, handleModeChange]);

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      handleSubmit();
    }
  };

  const handleInput = (e: React.ChangeEvent<HTMLTextAreaElement>) => {
    setInput(e.target.value);
    autoResize();
  };

  const autoResize = useCallback(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
  }, []);

  useEffect(() => {
    autoResize();
  }, [input, autoResize]);

  // Close mode menu when clicking outside
  const modeMenuRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!modeMenuOpen) return;
    const handleClickOutside = (e: MouseEvent) => {
      if (modeMenuRef.current && !modeMenuRef.current.contains(e.target as Node)) {
        setModeMenuOpen(false);
      }
    };
    document.addEventListener('mousedown', handleClickOutside);
    return () => document.removeEventListener('mousedown', handleClickOutside);
  }, [modeMenuOpen]);

  const handleAttach = useCallback(async () => {
    try {
      const selected = await open({
        multiple: true,
        filters: [{
          name: 'Documents',
          extensions: ['pdf', 'docx', 'xlsx', 'pptx', 'doc', 'xls', 'ppt', 'txt', 'csv', 'json', 'md'],
        }],
      });
      if (selected) {
        const paths = Array.isArray(selected) ? selected : [selected];
        const fileRefs = paths.map(p => {
          const name = p.split('/').pop() || p.split('\\').pop() || 'file';
          return `[${name}](${p})`;
        }).join(' ');
        setInput(prev => prev ? `${prev} ${fileRefs}` : fileRefs);
      }
    } catch {
      // User cancelled dialog
    }
  }, []);

  return (
    <div className="border-t border-black/5 p-4">
      {/* Selected element indicator */}
      {selectedElement && (
        <div className="flex items-center gap-2 max-w-3xl mx-auto mb-2 px-3 py-1.5 rounded-xl bg-indigo-50/70 border border-indigo-100/50">
          <MousePointer2 size={12} className="text-indigo-500 shrink-0" />
          <span className="text-[11px] text-indigo-600 font-medium truncate">
            已选中: {selectedElement.path}
          </span>
          <span className="text-[10px] text-indigo-400/70 truncate">
            {selectedElement.label}
          </span>
          <button
            onClick={() => setSelectedElement(null)}
            className="ml-auto text-[10px] text-indigo-400 hover:text-indigo-600 shrink-0"
          >
            取消选中
          </button>
        </div>
      )}
      <div className="flex items-end gap-2 max-w-3xl mx-auto">
        {/* Mode selector dropdown */}
        <div className="relative flex-shrink-0" ref={modeMenuRef}>
          <button
            onClick={() => setModeMenuOpen(!modeMenuOpen)}
            className={cn(
              'flex items-center gap-1 px-2 h-[42px] rounded-xl transition-all text-xs font-medium',
              'hover:bg-black/5 active:scale-95',
              modeLoading && 'animate-pulse',
              MODE_CONFIG[mode].color,
            )}
            title={`当前: ${MODE_CONFIG[mode].label}模式 | /genesis · /flow · /normal`}
          >
            {(() => { const Icon = MODE_CONFIG[mode].icon; return <Icon size={16} className={modeLoading ? 'animate-spin' : ''} />; })()}
            <ChevronDown size={12} className="opacity-50" />
          </button>
          {modeMenuOpen && (
            <div className="absolute bottom-full left-0 mb-1 bg-white rounded-xl shadow-lg border border-black/8 py-1 min-w-[140px] z-50">
              {(Object.entries(MODE_CONFIG) as [CreativeMode, typeof MODE_CONFIG['normal']][]).map(([id, cfg]) => {
                const Icon = cfg.icon;
                return (
                  <button
                    key={id}
                    onClick={() => handleModeChange(id)}
                    className={cn(
                      'flex items-center gap-2 w-full px-3 py-2 text-xs transition-colors',
                      mode === id ? 'bg-indigo-50 text-indigo-700' : 'text-gray-600 hover:bg-gray-50',
                    )}
                  >
                    <Icon size={14} className={cfg.color} />
                    <span className="font-medium">{cfg.label}模式</span>
                    {mode === id && <span className="ml-auto text-[10px] text-indigo-400">●</span>}
                  </button>
                );
              })}
              <div className="border-t border-black/5 mt-1 pt-1 px-3 py-1.5">
                <span className="text-[10px] text-gray-400">快捷: /genesis · /flow · /normal</span>
              </div>
            </div>
          )}
        </div>

        <button
          onClick={handleAttach}
          className="flex-shrink-0 h-[42px] w-[42px] flex items-center justify-center rounded-xl text-gray-400 hover:text-gray-600 hover:bg-black/5 transition-colors"
          title="附加文件"
        >
          <Paperclip size={18} />
        </button>

        <div className="flex-1 relative">
          <textarea
            ref={textareaRef}
            value={input}
            onChange={handleInput}
            onKeyDown={handleKeyDown}
            placeholder={placeholder ?? '告诉我你想处理什么文档...'}
            rows={1}
            disabled={streaming || disabled}
            className={cn(
              'w-full min-h-[42px] max-h-[200px] resize-none rounded-2xl border border-black/8 bg-gray-50 px-4 py-2.5',
              'text-sm text-gray-800 placeholder-gray-400',
              'focus:outline-none focus:ring-2 focus:ring-blue-500/30 focus:border-blue-400/40',
              'transition-colors duration-200 overflow-y-auto',
              streaming && 'opacity-50 cursor-not-allowed',
            )}
          />
        </div>

        {streaming ? (
          <button
            onClick={onStop}
            className="flex-shrink-0 h-[42px] w-[42px] flex items-center justify-center rounded-xl bg-red-500 hover:bg-red-600 text-white transition-colors elevation-1 active:scale-[0.96]"
            title="停止"
          >
            <Square size={18} />
          </button>
        ) : (
          <button
            onClick={handleSubmit}
            disabled={!input.trim() || disabled}
            className={cn(
              'flex-shrink-0 h-[42px] w-[42px] flex items-center justify-center rounded-xl transition-all duration-200 active:scale-[0.96]',
              input.trim() && !disabled
                ? 'bg-gradient-to-r from-blue-500 to-indigo-500 hover:from-blue-600 hover:to-indigo-600 text-white elevation-1'
                : 'bg-black/5 text-gray-300 cursor-not-allowed',
            )}
            title="发送 (Enter)"
          >
            <Send size={18} />
          </button>
        )}
      </div>

      <p className="text-center text-[11px] text-gray-400 mt-2">
        AI 结果仅供参考，请校验重要文档
      </p>
    </div>
  );
}

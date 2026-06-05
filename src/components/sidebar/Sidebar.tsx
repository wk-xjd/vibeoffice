import { Plus, MessageSquare, Trash2, Settings, PanelLeftClose, PanelLeftOpen } from 'lucide-react';
import { useState, useRef, useEffect } from 'react';
import { useAppStore } from '../../stores/app-store';
import { cn, formatTime } from '../../lib/utils';

interface SidebarProps {
  collapsed: boolean;
  onToggle: () => void;
  onOpenSettings: () => void;
}

export default function Sidebar({ collapsed, onToggle, onOpenSettings }: SidebarProps) {
  const sessions = useAppStore((s) => s.sessions);
  const activeId = useAppStore((s) => s.activeSessionId);
  const newSession = useAppStore((s) => s.newSession);
  const switchSession = useAppStore((s) => s.switchSession);
  const deleteSession = useAppStore((s) => s.deleteSession);
  const renameSession = useAppStore((s) => s.renameSession);

  const [editingId, setEditingId] = useState<string | null>(null);
  const [editTitle, setEditTitle] = useState('');
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (editingId && inputRef.current) {
      inputRef.current.focus();
      inputRef.current.select();
    }
  }, [editingId]);

  const startRename = (id: string, title: string) => {
    setEditingId(id);
    setEditTitle(title);
  };

  const commitRename = () => {
    if (editingId && editTitle.trim()) {
      renameSession(editingId, editTitle.trim());
    }
    setEditingId(null);
  };

  return (
    <div
      className={cn(
        'flex-shrink-0 flex flex-col h-full p-2 transition-all duration-300 ease-in-out',
        collapsed ? 'w-16' : 'w-64',
      )}
    >
      <div className="flex-1 flex flex-col glass-sidebar rounded-2xl elevation-2 border border-white/50 overflow-hidden">
        {/* Header: toggle + new chat */}
        <div className="flex items-center gap-1.5 p-2.5">
          <button
            onClick={onToggle}
            className="flex-shrink-0 p-2 rounded-xl hover:bg-black/5 text-gray-500 hover:text-gray-700 transition-colors"
            title={collapsed ? '展开侧边栏' : '收起侧边栏'}
          >
            {collapsed ? <PanelLeftOpen size={18} /> : <PanelLeftClose size={18} />}
          </button>

          {!collapsed && (
            <button
              onClick={newSession}
              className="flex-1 flex items-center justify-center gap-2 px-3 py-2 rounded-xl bg-gradient-to-r from-blue-500 to-indigo-500 hover:from-blue-600 hover:to-indigo-600 text-white text-sm font-medium transition-all elevation-1 active:scale-[0.98]"
            >
              <Plus size={15} />
              新任务
            </button>
          )}

          {collapsed && (
            <button
              onClick={newSession}
              className="flex-shrink-0 p-2 rounded-xl bg-gradient-to-r from-blue-500 to-indigo-500 text-white hover:from-blue-600 hover:to-indigo-600 transition-all"
              title="新任务"
            >
              <Plus size={18} />
            </button>
          )}
        </div>

        {/* Session list */}
        <div className="flex-1 overflow-y-auto px-2 space-y-0.5">
          {sessions.map((s) => (
            <div
              key={s.id}
              className={cn(
                'group flex items-center gap-2 rounded-xl cursor-pointer transition-all duration-150',
                collapsed ? 'px-2.5 py-2.5 justify-center' : 'px-3 py-2',
                s.id === activeId
                  ? 'bg-white/70 elevation-1 text-gray-800'
                  : 'text-gray-500 hover:bg-white/40 hover:text-gray-700',
              )}
              onClick={() => switchSession(s.id)}
              title={collapsed ? s.title : undefined}
            >
              <MessageSquare size={15} className="flex-shrink-0" />
              {!collapsed && (
                <>
                  <div className="flex-1 min-w-0">
                    {editingId === s.id ? (
                      <input
                        ref={inputRef}
                        value={editTitle}
                        onChange={(e) => setEditTitle(e.target.value)}
                        onBlur={commitRename}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') commitRename();
                          if (e.key === 'Escape') setEditingId(null);
                        }}
                        onClick={(e) => e.stopPropagation()}
                        className="w-full bg-white border border-blue-300 rounded px-1 text-sm outline-none"
                      />
                    ) : (
                      <p
                        className="truncate text-sm"
                        onDoubleClick={(e) => {
                          e.stopPropagation();
                          startRename(s.id, s.title);
                        }}
                      >
                        {s.title}
                      </p>
                    )}
                    <p className="text-[11px] text-gray-400">{formatTime(s.updatedAt)}</p>
                  </div>
                  <button
                    onClick={(e) => { e.stopPropagation(); deleteSession(s.id); }}
                    className="opacity-0 group-hover:opacity-100 p-1 rounded-lg hover:bg-red-50 text-gray-300 hover:text-red-500 transition-all"
                  >
                    <Trash2 size={13} />
                  </button>
                </>
              )}
            </div>
          ))}

          {sessions.length === 0 && !collapsed && (
            <p className="text-center text-gray-400 text-xs py-8">
              还没有任务，试试对我说"做一个季度报告"
            </p>
          )}
        </div>

        {/* Footer: settings */}
        <div className="border-t border-black/5 p-2">
          <button
            onClick={onOpenSettings}
            className={cn(
              'flex items-center gap-2 w-full rounded-xl text-gray-500 hover:bg-white/50 hover:text-gray-700 transition-colors',
              collapsed ? 'px-2.5 py-2.5 justify-center' : 'px-3 py-2 text-sm',
            )}
            title="设置"
          >
            <Settings size={15} />
            {!collapsed && '设置'}
          </button>
        </div>
      </div>
    </div>
  );
}

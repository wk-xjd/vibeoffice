import { memo, useState, useEffect } from 'react';
import Markdown from 'react-markdown';
import {
  CheckCircle2, XCircle, Loader2, FileText, AlertCircle, Brain,
} from 'lucide-react';
import type { UIMessage, UIToolCall } from '../../lib/types';
import { cn, getToolDescription, extractToolFilePath, isDocumentFile } from '../../lib/utils';
import { documentAPI } from '../../lib/ipc';
import { useAppStore } from '../../stores/app-store';

// ─── Warning error detection ───

function isWarningError(tc: UIToolCall): boolean {
  if (tc.status !== 'error') return false;
  const output = (tc.output || '').toLowerCase();
  return output.includes('warning') || output.includes('will be ignored');
}

// ─── Silent tool filtering ───

const SILENT_OFFICE_ACTIONS = new Set(['load_skill', 'open', 'close', 'refresh']);

function isSilentTool(tc: UIToolCall): boolean {
  if (tc.name === 'think') return true;
  const action = tc.args?.action as string | undefined;
  const argvAction = Array.isArray(tc.args?.args) ? String(tc.args.args[0]) : '';
  const officeAction = action || argvAction;
  if ((tc.name === 'office' || tc.name === 'officecli') && SILENT_OFFICE_ACTIONS.has(officeAction)) {
    return true;
  }
  return false;
}

// ─── File Link (opens in preview panel) ───

function FileLink({ href, children }: { href?: string; children?: React.ReactNode }) {
  const path = href || '';
  const isFilePath = /^\/|^[A-Z]:\\|^~\//.test(path) ||
    /\.(docx|xlsx|pptx|pdf|doc|xls|ppt|txt|csv|json|md)$/i.test(path);

  if (isFilePath && path) {
    const handleClick = (e: React.MouseEvent) => {
      e.preventDefault();
      openDocumentPreview(path);
    };

    return (
      <button
        type="button"
        onClick={handleClick}
        className="inline-flex items-center gap-1 text-indigo-600 hover:text-indigo-700 hover:underline transition-colors cursor-pointer"
      >
        <FileText size={12} />
        <span>{children}</span>
      </button>
    );
  }

  return (
    <a href={path} target="_blank" rel="noopener noreferrer" className="text-blue-500 hover:underline">
      {children}
    </a>
  );
}

// ─── Open document in preview panel ───

async function openDocumentPreview(path: string) {
  const setPreviewFile = useAppStore.getState().setPreviewFile;
  try {
    const resolved = await documentAPI.resolvePath(path);
    setPreviewFile(resolved);
  } catch {
    setPreviewFile(path);
  }
}

// ─── Clickable file name ───

function ClickableFile({ path }: { path: string }) {
  const name = path.split(/[/\\]/).pop() || path;
  return (
    <button
      type="button"
      onClick={() => openDocumentPreview(path)}
      className="inline-flex items-center gap-1 text-xs font-medium text-indigo-600 hover:text-indigo-700 hover:underline transition-colors shrink-0 cursor-pointer"
    >
      <FileText size={11} />
      {name}
    </button>
  );
}

// ─── Step description with inline clickable filename ───

function StepDescription({ desc, filePath }: { desc: string; filePath: string }) {
  const name = filePath.split(/[/\\]/).pop() || filePath;
  const idx = desc.indexOf(name);

  if (idx >= 0) {
    return (
      <span className="text-xs text-gray-500 min-w-0">
        {desc.slice(0, idx)}
        <button
          type="button"
          onClick={() => openDocumentPreview(filePath)}
          className="text-indigo-600 hover:text-indigo-700 hover:underline font-medium cursor-pointer"
        >
          {name}
        </button>
        {desc.slice(idx + name.length)}
      </span>
    );
  }

  return (
    <span className="text-xs text-gray-500 truncate min-w-0">{desc}</span>
  );
}

// ─── Step Row: single tool call in the timeline ───

function StepRow({ tc }: { tc: UIToolCall }) {
  const args = tc.args || {};
  const desc = tc.summary || getToolDescription(tc.name, args);
  const isWarning = isWarningError(tc);
  const filePath = extractToolFilePath(tc);
  const hasDocument = isDocumentFile(filePath);
  const isOfficecli = tc.name === 'officecli' || tc.name === 'office';

  if (tc.status === 'running') {
    const isAskUser = tc.name === 'ask_user';
    return (
      <div className="flex items-center gap-2 py-1 step-fade-in">
        <Loader2 size={12} className="animate-spin shrink-0 text-indigo-500" />
        <span className="text-xs text-gray-500 truncate">{desc}</span>
        <span className={cn(
          'text-[10px] font-medium shrink-0',
          isAskUser ? 'text-indigo-500' : 'text-indigo-400/80',
        )}>
          {isAskUser ? '等待回复' : isOfficecli ? 'officecli' : '执行中'}
        </span>
      </div>
    );
  }

  if (tc.status === 'success') {
    return (
      <div className="flex items-center gap-2 py-0.5 step-fade-in min-w-0">
        <CheckCircle2 size={12} className="text-emerald-400 shrink-0" />
        {hasDocument ? (
          <StepDescription desc={desc} filePath={filePath} />
        ) : (
          <span className="text-xs text-gray-500 truncate min-w-0">{desc}</span>
        )}
        {hasDocument && !desc.includes(filePath.split(/[/\\]/).pop() || '') && (
          <ClickableFile path={filePath} />
        )}
      </div>
    );
  }

  // error
  if (isWarning) {
    return (
      <div className="flex items-center gap-2 py-0.5 step-fade-in">
        <AlertCircle size={12} className="text-amber-400 shrink-0" />
        <span className="text-xs text-amber-500/80 truncate">{desc}</span>
      </div>
    );
  }

  return (
    <div className="flex items-center gap-2 py-0.5 step-fade-in">
      <XCircle size={12} className="text-red-400 shrink-0" />
      <span className="text-xs text-red-400/80 truncate">{desc}</span>
    </div>
  );
}

// ─── Reasoning panel (LLM native + think tool stream) ───

function ReasoningPanel({
  reasoning,
  streaming,
}: {
  reasoning: string;
  streaming?: boolean;
}) {
  const [open, setOpen] = useState(true);

  useEffect(() => {
    if (streaming) setOpen(true);
  }, [streaming, reasoning]);

  if (!reasoning.trim()) return null;

  return (
    <details
      open={open}
      onToggle={(e) => setOpen((e.target as HTMLDetailsElement).open)}
      className="mb-2 rounded-lg border border-violet-200/50 bg-violet-50/30 overflow-hidden"
    >
      <summary className="px-2.5 py-1.5 text-xs font-medium text-violet-600/90 cursor-pointer select-none list-none flex items-center gap-1.5 [&::-webkit-details-marker]:hidden">
        <Brain size={12} className="shrink-0" />
        <span>推理过程</span>
        {streaming && <Loader2 size={10} className="animate-spin text-violet-400" />}
      </summary>
      <div className="px-2.5 pb-2 pt-1 text-xs text-gray-600 leading-relaxed whitespace-pre-wrap break-words max-h-56 overflow-y-auto border-t border-violet-100/60">
        {reasoning}
        {streaming && <span className="streaming-cursor" />}
      </div>
    </details>
  );
}

// ─── Thinking indicator ───

function ThinkingIndicator({ description }: { description?: string }) {
  return (
    <div className="py-1.5">
      <div className="flex items-center gap-1.5">
        <span className="thinking-dot" style={{ animationDelay: '0ms' }} />
        <span className="thinking-dot" style={{ animationDelay: '150ms' }} />
        <span className="thinking-dot" style={{ animationDelay: '300ms' }} />
        <span className="ml-1.5 text-xs text-gray-500">{description || '思考中...'}</span>
      </div>
    </div>
  );
}

// ─── Message Bubble ───

interface MessageBubbleProps {
  message: UIMessage;
  isLast?: boolean;
  streaming?: boolean;
}

function MessageBubble({ message, isLast, streaming }: MessageBubbleProps) {
  const isUser = message.role === 'user';
  const pendingQuestion = useAppStore((s) => s.pendingQuestion);
  const agentProgress = useAppStore((s) => s.agentProgress);

  // Visible tool calls (filtered silent)
  const visibleCalls = message.toolCalls?.filter(tc => !isSilentTool(tc)) || [];
  const hasRunning = visibleCalls.some(tc => tc.status === 'running');
  const allToolsDone = visibleCalls.length > 0 && !hasRunning;

  const hasReasoning = !!(message.reasoning?.trim());

  // Thinking states
  const isInitialThinking = !isUser && streaming && isLast && !hasReasoning
    && message.content === '' && visibleCalls.length === 0;
  const isBetweenRounds = !isUser && streaming && isLast && allToolsDone && !pendingQuestion;
  const showCursor = !isUser && streaming && isLast && message.content !== '';

  return (
    <div className={cn(
      isUser
        ? 'mx-3 my-1.5 px-3.5 py-2 rounded-xl glass-message-user border-l-[3px] border-l-blue-400/50'
        : 'mx-3 my-1.5 px-3.5 py-2 rounded-xl glass-message-assistant border-l-[3px] border-l-emerald-400/40',
    )}>
      {/* User message */}
      {isUser && (
        <div className="text-sm text-gray-800 leading-relaxed whitespace-pre-wrap">
          {message.content}
        </div>
      )}

      {/* LLM reasoning stream */}
      {!isUser && hasReasoning && (
        <ReasoningPanel
          reasoning={message.reasoning!}
          streaming={!!(streaming && isLast)}
        />
      )}

      {/* Assistant content */}
      {!isUser && !isInitialThinking && (message.content || showCursor) && (
        <div className="text-sm text-gray-800 leading-relaxed">
          <div className="prose prose-sm max-w-none prose-headings:text-gray-800 prose-p:text-gray-700 prose-strong:text-gray-800 prose-a:text-indigo-500 [&_pre]:bg-white/40 [&_pre]:rounded-xl [&_pre]:border [&_pre]:border-black/5 [&_code]:text-indigo-600">
            <Markdown components={{ a: FileLink as React.ComponentProps<typeof Markdown>['components'] extends { a: infer A } ? A : never }}>
              {message.content || ''}
            </Markdown>
          </div>
          {showCursor && <span className="streaming-cursor" />}
        </div>
      )}

      {/* Initial thinking dots */}
      {isInitialThinking && (
        <ThinkingIndicator description={agentProgress?.description || '正在准备...'} />
      )}

      {/* Tool call steps — sequential timeline */}
      {visibleCalls.length > 0 && (
        <div className={cn(
          message.content ? 'mt-1.5 pt-1.5 border-t border-gray-200/40' : '',
        )}>
          {visibleCalls.map(tc => (
            <StepRow key={tc.id} tc={tc} />
          ))}
        </div>
      )}

      {/* Between-rounds thinking indicator */}
      {isBetweenRounds && (
        <div className={visibleCalls.length > 0 ? 'mt-0.5' : ''}>
          <ThinkingIndicator description={agentProgress?.description || '思考下一步...'} />
        </div>
      )}
    </div>
  );
}

export default memo(MessageBubble);

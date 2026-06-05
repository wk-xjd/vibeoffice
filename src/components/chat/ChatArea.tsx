import { useEffect, useRef } from 'react';
import { FileSpreadsheet, Loader2 } from 'lucide-react';
import { useAppStore } from '../../stores/app-store';
import MessageBubble from './MessageBubble';
import ChatInput from './ChatInput';
import TemplatePicker from './TemplatePicker';
import AskUserPrompt from './AskUserPrompt';

export default function ChatArea() {
  const session = useAppStore((s) => s.activeSession());
  const streaming = useAppStore((s) => s.streaming);
  const agentProgress = useAppStore((s) => s.agentProgress);
  const pendingQuestion = useAppStore((s) => s.pendingQuestion);
  const sendMessage = useAppStore((s) => s.sendMessage);
  const stopStreaming = useAppStore((s) => s.stopStreaming);
  const config = useAppStore((s) => s.config);

  const bottomRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [session?.messages, streaming, agentProgress, pendingQuestion, session?.messages.at(-1)?.reasoning]);

  const hasApiKey = !!config.llm.apiKey;

  return (
    <div className="flex flex-col h-full">
      <div className="flex-1 overflow-y-auto">
        {!session || session.messages.length === 0 ? (
          <div className="flex flex-col items-center justify-center h-full gap-5">
            <div className="w-14 h-14 rounded-2xl bg-gradient-to-br from-blue-500 to-indigo-600 flex items-center justify-center elevation-2">
              <FileSpreadsheet size={26} className="text-white" />
            </div>
            <h2 className="text-lg font-semibold text-gray-700">VibeOffice</h2>
            <p className="text-xs text-gray-400 max-w-sm text-center leading-relaxed">
              AI 文档助手 — PPT / Excel / Word / PDF
            </p>

            <TemplatePicker onSelect={sendMessage} disabled={!hasApiKey} />

            <div className="grid grid-cols-2 gap-2 mt-3 max-w-lg">
              {[
                '分析这个 Excel 数据并画图表',
                '提取这个 PDF 的文本内容',
              ].map((hint) => (
                <button
                  key={hint}
                  onClick={() => hasApiKey && sendMessage(hint)}
                  className="px-3.5 py-2.5 rounded-xl border border-gray-100 bg-white text-gray-500 hover:text-gray-700 hover:border-blue-200 hover:shadow-sm text-xs text-left transition-all"
                >
                  {hint}
                </button>
              ))}
            </div>
          </div>
        ) : (
          <div className="max-w-3xl mx-auto py-2">
            {session.messages.map((msg, idx) => (
              <MessageBubble
                key={msg.id}
                message={msg}
                isLast={idx === session.messages.length - 1}
                streaming={streaming}
              />
            ))}
            <div ref={bottomRef} />
          </div>
        )}
      </div>

      <AskUserPrompt />

      {streaming && (
        <div className="px-4 py-1.5 text-xs text-gray-500 flex items-center gap-2 border-t border-gray-100/80 bg-white/50">
          <Loader2 size={12} className="animate-spin text-indigo-500 shrink-0" />
          <span className="flex-1 truncate">
            {agentProgress?.description || '处理中...'}
          </span>
          {agentProgress && agentProgress.step > 0 && (
            <>
              <div className="w-20 h-1 bg-gray-100 rounded-full overflow-hidden shrink-0">
                <div
                  className="h-full bg-indigo-400/50 rounded-full transition-all duration-500"
                  style={{
                    width: `${Math.min(100, Math.round((agentProgress.step / agentProgress.total) * 100))}%`,
                  }}
                />
              </div>
              <span className="text-[10px] text-gray-400 shrink-0">
                {agentProgress.step}/{agentProgress.total}
              </span>
            </>
          )}
        </div>
      )}

      <ChatInput
        onSend={sendMessage}
        onStop={stopStreaming}
        streaming={streaming}
        disabled={!hasApiKey || !!pendingQuestion}
        placeholder={pendingQuestion ? '请先回答上方问题…' : undefined}
      />
    </div>
  );
}

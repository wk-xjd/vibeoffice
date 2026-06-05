import { useEffect, useState } from 'react';
import { MessageCircleQuestion } from 'lucide-react';
import { useAppStore } from '../../stores/app-store';

/**
 * Global ask_user prompt — shown whenever the agent waits for user input.
 * Must live outside MessageBubble: after the first reply, the user message becomes
 * the last bubble, so an isLast-gated prompt would never show again.
 */
export default function AskUserPrompt() {
  const pendingQuestion = useAppStore((s) => s.pendingQuestion);
  const sendReply = useAppStore((s) => s.sendReply);
  const [customReply, setCustomReply] = useState('');

  useEffect(() => {
    setCustomReply('');
  }, [pendingQuestion?.reqId]);

  if (!pendingQuestion) return null;

  const handleReply = (reply: string) => {
    sendReply(reply);
    setCustomReply('');
  };

  const { question, options } = pendingQuestion;

  return (
    <div className="my-2 max-w-3xl mx-auto rounded-xl border border-indigo-200/70 bg-indigo-50/50 p-3 shadow-sm">
      <div className="flex items-start gap-2 mb-2">
        <MessageCircleQuestion size={16} className="text-indigo-500 shrink-0 mt-0.5" />
        <div className="text-sm text-gray-700 leading-relaxed">{question}</div>
      </div>
      {options && options.length > 0 && (
        <div className="flex flex-wrap gap-1.5 mb-2 pl-6">
          {options.map((opt, i) => (
            <button
              key={i}
              onClick={() => handleReply(opt)}
              className="px-2.5 py-1 text-xs rounded-lg bg-white/80 border border-indigo-200/50 text-indigo-700 hover:bg-indigo-100/60 hover:border-indigo-300/60 transition-colors"
            >
              {opt}
            </button>
          ))}
        </div>
      )}
      <div className="flex gap-2 pl-6">
        <input
          type="text"
          value={customReply}
          onChange={(e) => setCustomReply(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && customReply.trim()) {
              handleReply(customReply.trim());
            }
          }}
          placeholder="输入回复..."
          autoFocus
          className="flex-1 text-xs px-2.5 py-1.5 rounded-lg border border-gray-200/60 bg-white/80 focus:outline-none focus:border-indigo-300/60"
        />
        <button
          onClick={() => {
            if (customReply.trim()) {
              handleReply(customReply.trim());
            }
          }}
          className="px-3 py-1.5 text-xs rounded-lg bg-indigo-500 text-white hover:bg-indigo-600 transition-colors"
        >
          发送
        </button>
      </div>
    </div>
  );
}

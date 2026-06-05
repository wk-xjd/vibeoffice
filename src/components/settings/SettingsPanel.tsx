import { X, Eye, EyeOff, ChevronDown } from 'lucide-react';
import { useState } from 'react';
import { useAppStore } from '../../stores/app-store';
import { cn } from '../../lib/utils';

interface SettingsPanelProps {
  onClose: () => void;
}

export default function SettingsPanel({ onClose }: SettingsPanelProps) {
  const config = useAppStore((s) => s.config);
  const setLLMConfig = useAppStore((s) => s.setLLMConfig);
  const [showKey, setShowKey] = useState(false);

  const inputClass = cn(
    'w-full px-3 py-2.5 rounded-lg border border-gray-200 bg-gray-50',
    'text-sm text-gray-800 placeholder-gray-400',
    'focus:outline-none focus:ring-2 focus:ring-blue-500/20 focus:border-blue-400 focus:bg-white',
    'transition-all duration-150',
  );

  const selectClass = cn(
    inputClass,
    'appearance-none cursor-pointer',
  );

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/30">
      <div className="bg-white rounded-2xl border border-gray-200 shadow-xl w-full max-w-md overflow-hidden">
        {/* Header */}
        <div className="flex items-center justify-between px-6 py-4 border-b border-gray-100">
          <h2 className="text-base font-semibold text-gray-800">设置</h2>
          <button
            onClick={onClose}
            className="p-1.5 rounded-lg hover:bg-gray-100 text-gray-400 hover:text-gray-600"
          >
            <X size={18} />
          </button>
        </div>

        {/* Form */}
        <div className="p-6 space-y-5">
          <div>
            <label className="block text-xs font-medium text-gray-500 mb-1.5">Provider</label>
            <div className="relative">
              <select
                value={config.llm.provider}
                onChange={(e) => {
                  const provider = e.target.value;
                  const updates: Record<string, string> = { provider };
                  // Auto-fill base URL and model when switching providers
                  switch (provider) {
                    case 'mimo':
                      updates.baseUrl = 'https://token-plan-cn.xiaomimimo.com/v1';
                      updates.model = 'mimo-v2.5-pro';
                      break;
                    case 'openai':
                      updates.baseUrl = 'https://api.openai.com/v1';
                      updates.model = 'gpt-4o';
                      break;
                    case 'anthropic':
                      updates.baseUrl = 'https://api.anthropic.com';
                      updates.model = 'claude-sonnet-4-20250514';
                      break;
                    case 'deepseek':
                      updates.baseUrl = 'https://api.deepseek.com/v1';
                      updates.model = 'deepseek-chat';
                      break;
                    case 'openrouter':
                      updates.baseUrl = 'https://openrouter.ai/api/v1';
                      updates.model = 'openai/gpt-4o';
                      break;
                  }
                  setLLMConfig(updates);
                }}
                className={selectClass}
              >
              <option value="mimo">小米 Mimo</option>
              <option value="openai">OpenAI</option>
              <option value="anthropic">Anthropic</option>
              <option value="deepseek">DeepSeek</option>
              <option value="openrouter">OpenRouter</option>
              <option value="custom">自定义</option>
            </select>
            <ChevronDown size={14} className="absolute right-3 top-1/2 -translate-y-1/2 text-gray-400 pointer-events-none" />
            </div>
          </div>

          <div>
            <label className="block text-xs font-medium text-gray-500 mb-1.5">Model</label>
            <input
              type="text"
              value={config.llm.model}
              onChange={(e) => setLLMConfig({ model: e.target.value })}
              placeholder="gpt-4o"
              className={inputClass}
            />
          </div>

          <div>
            <label className="block text-xs font-medium text-gray-500 mb-1.5">API Key</label>
            <div className="relative">
              <input
                type={showKey ? 'text' : 'password'}
                value={config.llm.apiKey}
                onChange={(e) => setLLMConfig({ apiKey: e.target.value })}
                placeholder="sk-..."
                className={cn(inputClass, 'pr-10')}
              />
              <button
                onClick={() => setShowKey(!showKey)}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 p-1 text-gray-400 hover:text-gray-600"
              >
                {showKey ? <EyeOff size={14} /> : <Eye size={14} />}
              </button>
            </div>
          </div>

          <div>
            <label className="block text-xs font-medium text-gray-500 mb-1.5">Base URL</label>
            <input
              type="text"
              value={config.llm.baseUrl}
              onChange={(e) => setLLMConfig({ baseUrl: e.target.value })}
              placeholder="https://api.openai.com/v1"
              className={inputClass}
            />
          </div>

        </div>

        {/* Footer */}
        <div className="px-6 py-4 border-t border-gray-100 flex justify-end">
          <button
            onClick={onClose}
            className="px-5 py-2 rounded-lg bg-blue-500 hover:bg-blue-600 text-white text-sm font-medium transition-colors"
          >
            完成
          </button>
        </div>
      </div>
    </div>
  );
}

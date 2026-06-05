export interface LLMConfig {
  provider: string;
  model: string;
  apiKey: string;
  baseUrl: string;
  officecliPath: string;
}

// UI-level types

export interface UIMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  reasoning?: string;
  toolCalls?: UIToolCall[];
  timestamp: number;
  pendingQuestion?: { question: string; options?: string[] };
}

export interface UIToolCall {
  id: string;
  name: string;
  args: Record<string, unknown>;
  status: 'running' | 'success' | 'error';
  output?: string;
  summary?: string;
  /** Resolved document path from backend tool_result */
  file?: string;
}

export interface Session {
  id: string;
  title: string;
  messages: UIMessage[];
  createdAt: number;
  updatedAt: number;
}

export interface AppConfig {
  llm: LLMConfig;
  theme: 'light' | 'dark' | 'system';
}

export const DEFAULT_CONFIG: AppConfig = {
  llm: {
    provider: 'mimo',
    model: 'mimo-v2.5-pro',
    apiKey: '',
    baseUrl: 'https://token-plan-cn.xiaomimimo.com/v1',
    officecliPath: 'officecli',
  },
  theme: 'system',
};

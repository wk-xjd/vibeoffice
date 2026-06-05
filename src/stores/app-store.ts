import { create } from 'zustand';
import type { AppConfig, Session, UIMessage, UIToolCall } from '../lib/types';
import { DEFAULT_CONFIG, type LLMConfig } from '../lib/types';
import { generateId, titleFromMessage } from '../lib/utils';
import { agentAPI, sessionAPI, listenAgentEvents, listenGatewayReady, type AgentEvent } from '../lib/ipc';

interface SelectedElement {
  path: string;
  label: string;
  elementType: string;
  file: string;
}

interface AppState {
  config: AppConfig;
  sessions: Session[];
  activeSessionId: string | null;
  streaming: boolean;
  previewFile: string | null;
  previewVersion: number;
  selectedElement: SelectedElement | null;
  pendingQuestion: { question: string; options?: string[]; reqId: string } | null;
  agentProgress: { step: number; total: number; description: string } | null;

  setConfig: (config: Partial<AppConfig>) => void;
  setLLMConfig: (llm: Partial<LLMConfig>) => void;

  newSession: () => string;
  switchSession: (id: string) => void;
  deleteSession: (id: string) => void;
  renameSession: (id: string, title: string) => void;
  activeSession: () => Session | null;

  setPreviewFile: (path: string | null) => void;
  setSelectedElement: (el: SelectedElement | null) => void;
  sendMessage: (content: string) => void;
  stopStreaming: () => void;
  sendReply: (reply: string) => void;
}

function loadConfig(): AppConfig {
  try {
    const raw = localStorage.getItem('vibeoffice-config');
    return raw ? { ...DEFAULT_CONFIG, ...JSON.parse(raw) } : DEFAULT_CONFIG;
  } catch {
    return DEFAULT_CONFIG;
  }
}

function loadSessions(): Session[] {
  try {
    const raw = localStorage.getItem('vibeoffice-sessions');
    return raw ? JSON.parse(raw) : [];
  } catch {
    return [];
  }
}

function saveSessions(sessions: Session[]) {
  localStorage.setItem('vibeoffice-sessions', JSON.stringify(sessions));
}

function saveConfig(config: AppConfig) {
  localStorage.setItem('vibeoffice-config', JSON.stringify(config));
}

export const useAppStore = create<AppState>((set, get) => ({
  config: loadConfig(),
  sessions: loadSessions(),
  activeSessionId: loadSessions()[0]?.id ?? null,
  streaming: false,
  previewFile: null,
  previewVersion: 0,
  selectedElement: null,
  pendingQuestion: null,
  agentProgress: null,

  setConfig: (partial) => {
    const config = { ...get().config, ...partial };
    saveConfig(config);
    set({ config });
  },

  setLLMConfig: (partial) => {
    const config = { ...get().config, llm: { ...get().config.llm, ...partial } };
    saveConfig(config);
    set({ config });
  },

  newSession: () => {
    const id = generateId();
    const session: Session = {
      id,
      title: '新任务',
      messages: [],
      createdAt: Date.now(),
      updatedAt: Date.now(),
    };
    const sessions = [session, ...get().sessions];
    saveSessions(sessions);
    set({ sessions, activeSessionId: id });
    sessionAPI.create().catch(() => {});
    return id;
  },

  switchSession: (id) => set({ activeSessionId: id }),

  deleteSession: (id) => {
    const sessions = get().sessions.filter(s => s.id !== id);
    saveSessions(sessions);
    set({
      sessions,
      activeSessionId: get().activeSessionId === id
        ? sessions[0]?.id ?? null
        : get().activeSessionId,
    });
    sessionAPI.delete(id).catch(() => {});
  },

  renameSession: (id, title) => {
    const sessions = get().sessions.map(s =>
      s.id === id ? { ...s, title, updatedAt: Date.now() } : s,
    );
    saveSessions(sessions);
    set({ sessions });
    sessionAPI.rename(id, title).catch(() => {});
  },

  activeSession: () => {
    const { sessions, activeSessionId } = get();
    return sessions.find(s => s.id === activeSessionId) ?? null;
  },

  setPreviewFile: (path) => set({ previewFile: path, selectedElement: null }),

  setSelectedElement: (el) => set({ selectedElement: el }),

  sendMessage: (content: string) => {
    const state = get();
    let sessionId = state.activeSessionId;
    if (!sessionId) {
      sessionId = get().newSession();
    }

    const userMsg: UIMessage = {
      id: generateId(),
      role: 'user',
      content,
      timestamp: Date.now(),
    };

    const assistantMsg: UIMessage = {
      id: generateId(),
      role: 'assistant',
      content: '',
      reasoning: '',
      toolCalls: [],
      timestamp: Date.now(),
    };

    const updateSession = (updater: (s: Session) => Session) => {
      set((state) => {
        const sessions = state.sessions.map(s =>
          s.id === sessionId ? updater(s) : s,
        );
        saveSessions(sessions);
        return { sessions };
      });
    };

    updateSession((s) => {
      const isFirst = s.messages.length === 0;
      return {
        ...s,
        title: isFirst ? titleFromMessage(content) : s.title,
        messages: [...s.messages, userMsg, assistantMsg],
        updatedAt: Date.now(),
      };
    });

    set({
      streaming: true,
      agentProgress: { step: 0, total: 20, description: '正在发送消息...' },
    });

    agentAPI.chat(sessionId!, content, {
      baseUrl: state.config.llm.baseUrl,
      apiKey: state.config.llm.apiKey,
      model: state.config.llm.model,
    }).catch((err) => {
      updateSession((s) => {
        const msgs = [...s.messages];
        const last = { ...msgs[msgs.length - 1] };
        last.content += `\n\n**错误**: ${err}`;
        msgs[msgs.length - 1] = last;
        return { ...s, messages: msgs };
      });
      set({ streaming: false, agentProgress: null });
    });
  },

  stopStreaming: () => {
    agentAPI.stop().catch(() => {});
    set({ streaming: false, pendingQuestion: null, agentProgress: null });
  },

  sendReply: (reply: string) => {
    const { pendingQuestion } = get();
    if (!pendingQuestion?.reqId) {
      console.warn('[ask_user] sendReply ignored: no pending question');
      return;
    }
    agentAPI.reply(pendingQuestion.reqId, reply).catch((err) => {
      console.error('[ask_user] reply failed:', err);
    });
    const sessionId = get().activeSessionId;
    if (sessionId) {
      const updateSession = (updater: (s: Session) => Session) => {
        set((state) => {
          const sessions = state.sessions.map(s =>
            s.id === sessionId ? updater(s) : s,
          );
          saveSessions(sessions);
          return { sessions };
        });
      };
      const userMsg: UIMessage = {
        id: generateId(),
        role: 'user',
        content: reply,
        timestamp: Date.now(),
      };
      updateSession((s) => ({
        ...s,
        messages: [...s.messages, userMsg],
        updatedAt: Date.now(),
      }));
    }
    set({
      pendingQuestion: null,
      agentProgress: (() => {
        const p = get().agentProgress;
        return p
          ? { ...p, description: '已收到回复，继续处理...' }
          : { step: 0, total: 20, description: '已收到回复，继续处理...' };
      })(),
    });
  },
}));

/**
 * Subscribe to Tauri backend events and dispatch to the store.
 * Call once on app init, returns cleanup function.
 */
export function initAgentEventListener(): () => void {
  const resetAgentUi = () => {
    const { streaming } = useAppStore.getState();
    if (streaming) {
      console.info('[gateway] ready — clearing stale streaming state after restart');
    }
    useAppStore.setState({ streaming: false, pendingQuestion: null, agentProgress: null });
  };

  const cleanupGateway = listenGatewayReady(resetAgentUi);

  const updateSession = (updater: (s: Session) => Session) => {
    const state = useAppStore.getState();
    const sessionId = state.activeSessionId;
    if (!sessionId) return;
    const sessions = state.sessions.map(s =>
      s.id === sessionId ? updater(s) : s,
    );
    saveSessions(sessions);
    useAppStore.setState({ sessions });
  };

  const cleanupAgent = listenAgentEvents((event: AgentEvent) => {
    switch (event.type) {
      case 'stream_text':
        updateSession((s) => {
          const msgs = [...s.messages];
          const last = { ...msgs[msgs.length - 1] };
          last.content += event.content;
          msgs[msgs.length - 1] = last;
          return { ...s, messages: msgs, updatedAt: Date.now() };
        });
        break;

      case 'reasoning':
        updateSession((s) => {
          const msgs = [...s.messages];
          const last = { ...msgs[msgs.length - 1] };
          last.reasoning = (last.reasoning || '') + event.content;
          msgs[msgs.length - 1] = last;
          return { ...s, messages: msgs, updatedAt: Date.now() };
        });
        break;

      case 'tool_start': {
        const tc: UIToolCall = {
          id: event.callId ?? generateId(),
          name: event.toolName,
          args: event.args,
          status: 'running',
        };
        updateSession((s) => {
          const msgs = [...s.messages];
          const last = { ...msgs[msgs.length - 1] };
          const existing = last.toolCalls || [];
          if (event.update) {
            let matched = false;
            last.toolCalls = existing.map((item) => {
              const sameCall =
                (event.callId && item.id === event.callId) ||
                (item.status === 'running' && item.name === event.toolName);
              if (!matched && sameCall) {
                matched = true;
                return { ...item, args: { ...item.args, ...event.args } };
              }
              return item;
            });
          } else {
            last.toolCalls = [...existing, tc];
          }
          msgs[msgs.length - 1] = last;
          return { ...s, messages: msgs };
        });
        break;
      }

      case 'tool_result':
        updateSession((s) => {
          const msgs = [...s.messages];
          const last = { ...msgs[msgs.length - 1] };
          let matched = false;
          last.toolCalls = (last.toolCalls || []).map(tc => {
            if (matched) return tc;
            const sameCall =
              (event.callId && tc.id === event.callId) ||
              (tc.status === 'running' && tc.name === event.toolName);
            if (!matched && sameCall) {
              matched = true;
              return {
                ...tc,
                status: event.success ? 'success' : 'error',
                output: event.output,
                summary: event.summary ?? tc.summary,
                file: event.file ?? tc.file,
              };
            }
            if (event.success && tc.status === 'error' && tc.name === event.toolName) {
              matched = true;
              return {
                ...tc,
                status: 'success',
                output: event.output,
                summary: event.summary ?? tc.summary,
                file: event.file ?? tc.file,
              };
            }
            return tc;
          });
          msgs[msgs.length - 1] = last;
          return { ...s, messages: msgs };
        });
        if (event.success && (event.toolName === 'office' || event.toolName === 'officecli')) {
          const { previewFile } = useAppStore.getState();
          if (previewFile) {
            useAppStore.setState((state) => ({ previewVersion: state.previewVersion + 1 }));
          }
        }
        break;

      case 'done':
        useAppStore.setState({ streaming: false, pendingQuestion: null, agentProgress: null });
        break;

      case 'error':
        updateSession((s) => {
          const msgs = [...s.messages];
          const last = { ...msgs[msgs.length - 1] };
          last.content += `\n\n**错误**: ${event.message}`;
          msgs[msgs.length - 1] = last;
          return { ...s, messages: msgs };
        });
        useAppStore.setState({ streaming: false, pendingQuestion: null, agentProgress: null });
        break;

      case 'progress':
        useAppStore.setState({
          agentProgress: { step: event.step, total: event.total, description: event.description },
        });
        break;

      case 'ask_user':
        if (!event.reqId) {
          console.warn('[ask_user] event missing reqId', event);
        }
        useAppStore.setState({
          pendingQuestion: {
            question: event.question || '请补充更多信息',
            options: event.options,
            reqId: event.reqId,
          },
        });
        break;
    }
  });

  return () => {
    cleanupGateway();
    cleanupAgent();
  };
}

/**
 * Load sessions from SQLite backend on startup, merging with localStorage cache.
 * SQLite is the source of truth; localStorage serves as immediate fallback.
 */
export async function initSessionPersistence(): Promise<void> {
  try {
    const backendSessions = await sessionAPI.list();
    if (backendSessions.length > 0) {
      const sessions: Session[] = backendSessions.map((s) => ({
        id: s.id,
        title: s.title,
        messages: [],
        createdAt: new Date(s.created_at).getTime(),
        updatedAt: new Date(s.created_at).getTime(),
      }));
      saveSessions(sessions);
      useAppStore.setState({
        sessions,
        activeSessionId: sessions[0]?.id ?? null,
      });
    }
  } catch {
    // Backend not available yet (e.g. child processes still spawning).
    // localStorage cache will be used as fallback.
  }
}

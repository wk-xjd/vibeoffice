/**
 * Unified Tauri IPC layer — wraps invoke() and listen() for all backend communication.
 * This replaces the old Web Worker bridge (bridge.ts + tool-executors.ts).
 */
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

// ═══════════════════════════════════════════
// Agent API
// ═══════════════════════════════════════════

export type CreativeMode = 'normal' | 'genesis' | 'flow';

export const agentAPI = {
  chat: (sessionId: string, message: string, llmConfig?: { baseUrl: string; apiKey: string; model: string }) =>
    invoke<void>('agent_chat', {
      sessionId,
      message,
      llmBaseUrl: llmConfig?.baseUrl,
      llmApiKey: llmConfig?.apiKey,
      llmModel: llmConfig?.model,
    }),

  stop: () => invoke<void>('agent_stop'),

  reply: (reqId: string, reply: string) =>
    invoke<void>('agent_reply', { reqId, reply }),

  setMode: (sessionId: string, mode: CreativeMode) =>
    invoke<void>('agent_set_mode', { sessionId, mode }),
};

export const documentAPI = {
  /** Resolve relative document paths against workspace / cwd. */
  resolvePath: (path: string) =>
    invoke<string>('resolve_document_path', { path }),
  openInSystem: (path: string) => invoke<void>('open_file', { path }),
  revealInFinder: (path: string) => invoke<void>('reveal_file', { path }),
};

// ═══════════════════════════════════════════
// Preview API
// ═══════════════════════════════════════════

export interface RenderResult {
  cache_key: string;
  elements: ElementInfo[];
  page: number;
  total_pages: number;
}

export const previewAPI = {
  open: (file: string) => invoke<RenderResult>('preview_open', { file }),

  close: () => invoke<void>('preview_close'),

  page: (file: string, page: number) => invoke<RenderResult>('preview_page', { file, page }),

  edit: (file: string, path: string, value: string) =>
    invoke<void>('preview_edit', { file, path, value }),

  aiFormat: (
    file: string,
    path: string,
    instruction: string,
    currentProps: Record<string, string>
  ) => invoke<void>('preview_ai_format', { file, path, instruction, currentProps }),

  select: (file: string, path: string) =>
    invoke<ElementInfo | null>('preview_select', { file, path }),

  refresh: () => invoke<void>('preview_refresh'),

  readCache: (cacheKey: string) => invoke<string>('read_preview_cache', { cacheKey }),
};

// ═══════════════════════════════════════════
// Session API
// ═══════════════════════════════════════════

export interface StoredMessage {
  id: string;
  role: string;
  content: string;
  timestamp: number;
  tool_calls_json: string | null;
}

export const sessionAPI = {
  list: () => invoke<SessionInfo[]>('session_list'),
  create: () => invoke<SessionInfo>('session_create'),
  delete: (sessionId: string) => invoke<void>('session_delete', { sessionId }),
  rename: (sessionId: string, title: string) =>
    invoke<void>('session_rename', { sessionId, title }),
  messages: (sessionId: string) =>
    invoke<StoredMessage[]>('session_messages', { sessionId }),
  appendMessage: (
    sessionId: string,
    msg: { id: string; role: string; content: string; timestamp: number; toolCallsJson?: string }
  ) =>
    invoke<void>('session_append_message', {
      sessionId,
      id: msg.id,
      role: msg.role,
      content: msg.content,
      timestamp: msg.timestamp,
      toolCallsJson: msg.toolCallsJson ?? null,
    }),
};

// ═══════════════════════════════════════════
// Template API
// ═══════════════════════════════════════════

export interface TemplateMeta {
  id: string;
  name: string;
  name_en: string;
  doc_type: 'pptx' | 'docx' | 'xlsx';
  category: string;
  keywords: string[];
  description: string;
  recommended_styles?: string[];
  estimated_slides?: number;
}

export interface TemplateIndex {
  version: string;
  templates: TemplateMeta[];
}

export const templateAPI = {
  list: async (): Promise<TemplateIndex> => {
    const raw = await invoke<string>('template_list');
    return JSON.parse(raw);
  },

  load: async (templateId: string): Promise<Record<string, unknown>> => {
    const raw = await invoke<string>('template_load', { templateId });
    return JSON.parse(raw);
  },

  match: async (query: string): Promise<TemplateMeta[]> => {
    const raw = await invoke<string>('template_match', { query });
    return JSON.parse(raw);
  },
};

// ═══════════════════════════════════════════
// Event Listeners (Backend -> Frontend push)
// ═══════════════════════════════════════════

export type AgentEvent =
  | { type: 'stream_text'; content: string }
  | { type: 'tool_start'; toolName: string; callId?: string; args: Record<string, unknown>; update?: boolean }
  | { type: 'tool_result'; toolName: string; output: string; success: boolean; summary?: string; file?: string; callId?: string }
  | { type: 'done' }
  | { type: 'error'; message: string }
  | { type: 'ask_user'; reqId: string; question: string; options: string[] }
  | { type: 'progress'; step: number; total: number; description: string }
  | { type: 'reasoning'; content: string };

export type PreviewEvent =
  | { type: 'rendered'; page: number; cacheKey: string; elements: ElementInfo[]; totalPages: number }
  | { type: 'element_props'; path: string; props: Record<string, string> }
  | { type: 'format_applied'; commands: string[][]; success: boolean }
  | { type: 'edit_saved'; path: string; success: boolean };

export function listenGatewayReady(handler: () => void): () => void {
  let unlisten: UnlistenFn | undefined;
  listen('gateway:ready', () => handler()).then((fn) => {
    unlisten = fn;
  });
  return () => {
    unlisten?.();
  };
}

export function listenAgentEvents(handler: (event: AgentEvent) => void): () => void {
  const unlisteners: Promise<UnlistenFn>[] = [
    listen<{ content: string }>('agent:stream_text', (e) =>
      handler({ type: 'stream_text', content: e.payload.content })
    ),
    listen<{ tool_name?: string; toolName?: string; call_id?: string; args?: Record<string, unknown>; update?: boolean }>('agent:tool_start', (e) => {
      const p = e.payload;
      handler({
        type: 'tool_start',
        toolName: p.toolName ?? p.tool_name ?? 'unknown',
        callId: p.call_id,
        args: p.args ?? {},
        update: p.update,
      });
    }),
    listen<{ toolName?: string; tool_name?: string; output: string; success: boolean; summary?: string; file?: string; call_id?: string }>('agent:tool_result', (e) => {
      const p = e.payload;
      handler({
        type: 'tool_result',
        toolName: p.toolName ?? p.tool_name ?? 'unknown',
        output: p.output,
        success: p.success,
        summary: p.summary,
        file: p.file,
        callId: p.call_id,
      });
    }),
    listen('agent:done', () => handler({ type: 'done' })),
    listen<{ message: string }>('agent:error', (e) =>
      handler({ type: 'error', message: e.payload.message })
    ),
    listen<{ req_id?: string; reqId?: string; question: string; options?: string[] }>('agent:ask_user', (e) => {
      const p = e.payload;
      handler({
        type: 'ask_user',
        reqId: p.reqId ?? p.req_id ?? '',
        question: p.question,
        options: p.options ?? [],
      });
    }),
    listen<{ step: number; total: number; description: string }>('agent:progress', (e) =>
      handler({ type: 'progress', ...e.payload })
    ),
    listen<{ content: string }>('agent:reasoning', (e) =>
      handler({ type: 'reasoning', content: e.payload.content })
    ),
  ];

  return () => {
    unlisteners.forEach((p) => p.then((unlisten) => unlisten()));
  };
}

export function listenPreviewEvents(handler: (event: PreviewEvent) => void): () => void {
  const unlisteners: Promise<UnlistenFn>[] = [
    listen<{ page: number; cacheKey: string; elements: ElementInfo[]; totalPages: number }>('preview:rendered', (e) =>
      handler({ type: 'rendered', ...e.payload })
    ),
    listen<{ path: string; props: Record<string, string> }>('preview:element_props', (e) =>
      handler({ type: 'element_props', ...e.payload })
    ),
    listen<{ commands: string[][]; success: boolean }>('preview:format_applied', (e) =>
      handler({ type: 'format_applied', ...e.payload })
    ),
    listen<{ path: string; success: boolean }>('preview:edit_saved', (e) =>
      handler({ type: 'edit_saved', ...e.payload })
    ),
  ];

  return () => {
    unlisteners.forEach((p) => p.then((unlisten) => unlisten()));
  };
}

// ═══════════════════════════════════════════
// Shared Types (mirrors vibe-protocol domain)
// ═══════════════════════════════════════════

export interface ElementInfo {
  path: string;
  element_type: 'text' | 'title' | 'shape' | 'image' | 'table' | 'cell' | 'paragraph';
  editable: boolean;
  bbox?: { x: number; y: number; width: number; height: number };
  current_value?: string;
  properties: Record<string, string>;
}

export interface SessionInfo {
  id: string;
  title: string;
  created_at: string;
  message_count: number;
}

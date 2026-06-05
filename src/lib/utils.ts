export function generateId(): string {
  return crypto.randomUUID();
}

export function cn(...classes: (string | false | null | undefined)[]): string {
  return classes.filter(Boolean).join(' ');
}

export function truncate(str: string, maxLen: number): string {
  if (str.length <= maxLen) return str;
  return str.slice(0, maxLen) + `... [truncated, total ${str.length} chars]`;
}

export function formatTime(ts: number): string {
  return new Date(ts).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}

export function titleFromMessage(msg: string): string {
  const clean = msg.replace(/\n/g, ' ').trim();
  return clean.length > 40 ? clean.slice(0, 40) + '...' : clean;
}

export function estimateTokens(messages: { role: string; content?: string | null }[]): number {
  let total = 0;
  for (const msg of messages) {
    if (msg.content) {
      total += Math.ceil(msg.content.length / 3.5);
    }
  }
  return total;
}

export function getContextLimit(model: string): number {
  const limits: Record<string, number> = {
    'gpt-4o': 128000,
    'gpt-4o-mini': 128000,
    'gpt-4-turbo': 128000,
    'claude-sonnet-4-6': 200000,
    'claude-opus-4-6': 200000,
    'claude-3-5-sonnet': 200000,
    'deepseek-chat': 64000,
    'deepseek-reasoner': 64000,
    'qwen-max': 32000,
    'qwen-plus': 131072,
  };
  for (const [key, limit] of Object.entries(limits)) {
    if (model.includes(key)) return limit;
  }
  return 128000;
}

export function truncateHtml(html: string, maxLen: number): string {
  if (html.length <= maxLen) return html;
  const bodyMatch = html.match(/<body[^>]*>([\s\S]*)<\/body>/i);
  const body = bodyMatch ? bodyMatch[1] : html;
  if (body.length <= maxLen) return body;
  const head = body.slice(0, maxLen - 500);
  const tail = body.slice(-300);
  return `${head}\n... [HTML 已截断，原文 ${html.length} 字符] ...\n${tail}`;
}

export function getOfficecliAction(args: Record<string, unknown>): string {
  if (Array.isArray(args.args) && args.args.length > 0) {
    return String(args.args[0]);
  }
  return (args.action as string) || '';
}

export function getOfficecliFile(args: Record<string, unknown>): string {
  if (Array.isArray(args.args) && args.args.length > 1) {
    const candidate = String(args.args[1]);
    if (!candidate.startsWith('-')) return candidate;
  }
  return (args.file as string) || (args.path as string) || '';
}

const DOCUMENT_EXT = /\.(docx|xlsx|pptx|pdf|doc|xls|ppt|csv)$/i;

export function isDocumentFile(path: string): boolean {
  return DOCUMENT_EXT.test(path);
}

/** Resolve file path from tool args, summary, output, or backend `file` field. */
export function extractToolFilePath(tc: {
  args?: Record<string, unknown>;
  summary?: string;
  output?: string;
  file?: string;
}): string {
  if (tc.file && isDocumentFile(tc.file)) return tc.file;

  const fromArgs = getOfficecliFile(tc.args || {});
  if (fromArgs && isDocumentFile(fromArgs)) return fromArgs;

  const fileField = tc.args?.file as string | undefined;
  if (fileField && isDocumentFile(fileField)) return fileField;

  const pathField = tc.args?.path as string | undefined;
  if (pathField && isDocumentFile(pathField)) return pathField;

  for (const text of [tc.summary, tc.output]) {
    if (!text) continue;
    const m = text.match(/([\w.\u4e00-\u9fff-]+\.(?:xlsx|docx|pptx|pdf|doc|xls|ppt|csv))/i);
    if (m) return m[1];
  }

  return '';
}

const OFFICE_ACTION_LABELS: Record<string, string> = {
  create: '创建',
  add: '添加',
  set: '修改',
  remove: '删除',
  batch: '批量操作',
  edit: '编辑',
  read: '读取',
  view: '查看',
  info: '查看信息',
  open: '打开',
  close: '关闭',
  refresh: '刷新',
  validate: '验证',
  get: '获取元素',
  query: '查询',
  move: '移动',
  swap: '交换',
  import: '导入',
  dump: '导出',
  load_skill: '加载技能',
};

export function summarizeOfficecliArgs(args: Record<string, unknown>): string {
  if (Array.isArray(args.args) && args.args.length > 0) {
    const argv = args.args.map(String);
    const action = argv[0];
    const label = OFFICE_ACTION_LABELS[action] || action;
    const fileName = argv[1] && !argv[1].startsWith('-')
      ? (argv[1].split('/').pop() || argv[1].split('\\').pop() || argv[1])
      : '';

    if (action === 'batch') {
      const third = argv[2];
      if (third) {
        try {
          const cmds = JSON.parse(third);
          if (Array.isArray(cmds)) {
            return fileName
              ? `${label} ${fileName} (${cmds.length} 步)`
              : `${label} (${cmds.length} 步)`;
          }
        } catch { /* ignore */ }
      }
      return fileName ? `${label} ${fileName}` : label;
    }

    if (['add', 'set', 'remove', 'get', 'query', 'move', 'swap', 'edit'].includes(action)) {
      const path = argv[2] ? truncate(argv[2], 40) : '';
      if (fileName && path) return `${label} ${fileName} → ${path}`;
      if (fileName) return `${label} ${fileName}`;
      return label;
    }

    return fileName ? `${label} ${fileName}` : label;
  }

  const action = (args.action as string) || '操作';
  const label = OFFICE_ACTION_LABELS[action] || action;
  const file = getOfficecliFile(args);
  const fileName = file.split('/').pop() || file.split('\\').pop() || file;
  return fileName ? `${label} ${fileName}` : `${label}文档`;
}

export function getToolDescription(
  toolName: string,
  args: Record<string, unknown>,
): string {
  const file = (args.file as string) || (args.path as string) || '';
  const fileName = file.split('/').pop() || file.split('\\').pop() || file;

  if (toolName === 'officecli' || toolName === 'office') {
    return summarizeOfficecliArgs(args);
  }

  if (toolName === 'pdf') {
    const action = (args.action as string) || '操作';
    const labels: Record<string, string> = {
      info: '查看 PDF 信息',
      extract_text: '提取 PDF 文本',
      edit_text: '编辑 PDF 文本',
      reorder: '重排 PDF 页面',
      delete_pages: '删除 PDF 页面',
      merge: '合并 PDF',
      split: '拆分 PDF',
      add_watermark: '添加 PDF 水印',
    };
    const label = labels[action] || action;
    const file = getOfficecliFile(args) || (args.file as string) || '';
    const fileName = file.split('/').pop() || file.split('\\').pop() || file;
    return fileName ? `${label} ${fileName}` : label;
  }

  if (toolName === 'file_read') {
    return fileName ? `读取 ${fileName}` : '读取文件';
  }
  if (toolName === 'file_write') {
    return fileName ? `写入 ${fileName}` : '写入文件';
  }
  if (toolName === 'file_edit') {
    return fileName ? `编辑 ${fileName}` : '编辑文件';
  }

  if (toolName === 'think') {
    const thought = (args.thought as string) || '';
    if (thought) {
      return thought.length > 48 ? `${thought.slice(0, 48)}...` : thought;
    }
    return '规划中';
  }

  if (toolName === 'ask_user') {
    const q = (args.question as string) || '';
    return q ? `确认: ${q.length > 40 ? `${q.slice(0, 40)}...` : q}` : '等待你的确认';
  }

  return toolName;
}

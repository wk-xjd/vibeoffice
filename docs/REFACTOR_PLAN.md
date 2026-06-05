---
name: Multi-process Architecture Refactor
overview: "VibeOffice 彻底重构：真正多进程架构 + DDD 领域驱动设计。5 个独立进程（前端/网关/Agent/执行器/预览），通过 IPC 总线通信，Cargo workspace 多 crate 组织。"
todos:
  - id: workspace-setup
    content: "搭建 Cargo workspace + 多 crate 目录结构 + IPC 协议 crate"
    status: done
  - id: ipc-bus
    content: "实现 IPC 总线（Unix socket + JSON-RPC）+ 进程生命周期管理"
    status: done
  - id: executor-process
    content: "执行器进程：OfficeCLI 进程池 + 驻留管理 + 文件操作"
    status: done
  - id: agent-process
    content: "Agent 进程：LLM SSE 客户端 + Agent 循环 + 工具定义"
    status: done
  - id: preview-process
    content: "预览渲染进程：框架搭建 + HTML 解析器 + 缓存管理"
    status: done
  - id: middleware-gateway
    content: "中间件网关（Tauri 主进程）：路由 + 通知转发 + AppHandle 集成"
    status: done
  - id: frontend-rewrite
    content: "前端重写：纯展示层 + IPC 事件驱动 + 旧 Worker 架构删除"
    status: done
  - id: session-persistence
    content: "会话持久化：SQLite SessionStore 替代内存态"
    status: done
  - id: preview-integration
    content: "预览面板前端组件 + OfficeCLI view html 集成 + total_pages 检测 + file watcher 自动刷新"
    status: done
  - id: full-build-verify
    content: "多 crate workspace 完整编译验证"
    status: done
  - id: doc-templates
    content: "文档模板系统：10 个模板 JSON + 模板命令 + 前端 TemplatePicker"
    status: done
  - id: memory-persistence
    content: "Agent 记忆持久化：MemoryStore + agent_memories.json + 长期记忆注入 System Prompt"
    status: done
  - id: dream-extraction
    content: "Dream 经验提炼：会话结束后规则提取 (style/pitfall/file/doctype)"
    status: done
  - id: karpathy-constraints
    content: "Karpathy 约束系统：token budget + observation-first + consecutive error limit + cost tracking"
    status: done
  - id: dream-llm-reflect
    content: "LLM-assisted Dream：会话结束后异步调用小模型深度提炼经验"
    status: done
  - id: context-pipeline-5step
    content: "5步递增上下文管线：budget→snip→micro→collapse→auto + 预算驱动"
    status: done
  - id: semantic-recall
    content: "语义记忆召回：bag-of-words keyword overlap + RELEVANCE_BOOST + Jaccard去重"
    status: done
  - id: context-compressor
    content: "LLM辅助上下文压缩：contextCollapse 实现 + 规则回退 + compressed_summary持久化"
    status: done
  - id: memory-user-manage
    content: "用户显式记忆管理：记住/忘记/列出/导出 + manage_memory 信号工具 + IPC 方法"
    status: done
  - id: ask-user-interrupt
    content: "ask_user 高优先中断：用户发新消息时 interrupt pending ask_user，避免死锁"
    status: done
  - id: memory-consolidation
    content: "记忆合并：每5次dream触发LLM审查，语义重复→merge，冲突→以近为准，宽泛→delete"
    status: done
  - id: zombie-process-guard
    content: "僵尸进程防护：stdin pipe 绑定 + wait_for_parent_death()，网关死亡子进程自动退出"
    status: done
  - id: memory-sync
    content: "记忆导出/导入 & 跨设备同步（文件/云/P2P）"
    status: todo
  - id: batch-rollback
    content: "batch 事务回滚快照：执行前 .bak 备份，连续错误触发 rollback"
    status: todo
isProject: false
---

# VibeOffice 多进程 + DDD 架构重构方案

## 一、设计原则

- **彻底重构**：不做渐进式迁移，从零搭建新架构
- **真正多进程**：4 个独立 OS 进程，crash 互不影响
- **务实 DDD**：按领域划分边界上下文，但分层深度按复杂度分级（agent 四层，executor/preview 三层）
- **IPC 总线**：进程间通过 Unix Domain Socket + JSON-RPC 2.0 通信
- **Cargo Workspace**：每个进程是独立 crate，共享协议 crate

## 二、实际实现状态（v0.6.0）

> 本节记录方案与实际代码的差异，便于后续开发参考。

### 已完成（代码已落地）

| 组件 | 状态 | 实际位置 |
|------|------|---------|
| vibe-protocol | 完成 | `crates/vibe-protocol/` — rpc, agent, executor, preview, domain |
| vibe-ipc | 完成 | `crates/vibe-ipc/` — transport, client (Circuit Breaker), server |
| vibe-agent | 框架完成 | `crates/vibe-agent/` — domain/conversation, llm_client, agent_loop, tool_defs |
| vibe-executor | 框架完成 | `crates/vibe-executor/` — document_session, cli_pool, file_ops, handler_test |
| vibe-preview | 框架完成 | `crates/vibe-preview/` — preview_session, html_parser, cache, file_watcher |
| 网关 (gateway.rs) | 完成 | `src-tauri/src/gateway.rs` — ProcessManager + AppHandle 通知转发 |
| Fallback 命令 | 完成 | `src-tauri/src/lib.rs` — exec_officecli, exec_pdf(8 actions), read/write/edit_file |
| 前端 IPC 层 | 完成 | `src/lib/ipc.ts` — agentAPI, previewAPI, listenAgentEvents |
| 前端状态管理 | 完成 | `src/stores/app-store.ts` — initAgentEventListener, 事件驱动更新 |
| 旧架构移除 | 完成 | `src/worker/`, `src/agent/` 已删除，types.ts 清理完毕 |

### v0.6.0 新增完成

| 组件 | 状态 | 实际位置 |
|------|------|---------|
| SQLite 会话持久化 | **完成** | `src-tauri/src/session_store.rs` + 6 个 Tauri 命令 + 前端双写同步 |
| OfficeCLI view html 集成 | **完成** | `vibe-preview/` handler → renderer → cache → 前端 RenderResult 返回 |
| total_pages 检测 | **完成** | `officecli_renderer.rs::get_total_pages()` |
| 文件监听 → 预览自动刷新 | **完成** | handler.rs 主循环 poll file_watcher → 渲染 → 发送 NOTIFY_RENDERED 通知 |
| UI 术语改造 | **完成** | 侧边栏 "新对话"→"新任务" |
| 文档模板系统 | **完成** | 10 个模板 JSON (`src-tauri/resources/templates/`) + 3 个 Tauri 命令 (template_list/load/match) + 前端 TemplatePicker 组件 |
| preview_open/page 返回值 | **完成** | gateway 返回 `RenderResult`，前端直接使用，不再依赖事件 |

### v0.7.0 ~ v0.7.1 新增完成

| 组件 | 状态 | 实际位置 |
|------|------|---------|
| Agent 记忆系统(上下文管理) | **完成** | `vibe-agent/services/context_manager.rs` — trim/microCompact/truncate/opLog |
| ToolRegistry 插件化 | **完成** | `vibe-agent/services/tool_registry.rs` — ToolDomain + 路由 + system_context |
| ask_user 挂起/恢复 | **完成** | `vibe-agent/services/agent_loop.rs` — AskUserWaiter + oneshot channel |
| 闭环工具执行 | **完成** | `agent_loop.rs` — IPC request-response 替代占位符 |
| 动态 System Prompt | **完成** | `vibe-agent/services/tool_defs.rs` — build_system_prompt(5 层上下文) |
| 记忆持久化 | **完成** | `vibe-agent/services/memory.rs` — MemoryStore + agent_memories.json |
| Dream 经验提炼 | **完成** | `vibe-agent/services/dream.rs` — 4 种规则提取器 + 自动去重淘汰 + 记忆合并 |
| Karpathy 约束系统 | **完成** | `vibe-agent/services/constraints.rs` — token budget / observe-first / error limit / cost |
| 创世模式 (Genesis) | **完成** | `vibe-agent/services/modes.rs` + 前端 `ModePicker.tsx` — 逐步填空引导创作 |
| 心流模式 (Flow) | **完成** | `vibe-agent/services/modes.rs` — 零散想法 → 自动匹配格式 → 续写展示 |

### v0.8.x 新增完成

| 组件 | 状态 | 实际位置 |
|------|------|---------|
| LLM-assisted Dream | **完成** | `dream.rs::dream_with_llm()` — 规则优先 + LLM 深度提炼 + 记忆合并 |
| 6步上下文管线 | **完成** | `context_manager.rs::run_pipeline()` — normalize→budget→snip→micro→collapse→auto |
| 时间衰减召回 | **完成** | `memory.rs::time_decay()` — 指数衰减半衰期3天，地板0.1 |
| 显式记忆管理 | **完成** | `agent_loop.rs::handle_manage_memory()` + `handler.rs::agent.manage_memory` |
| Summary 智能召回 | **完成** | `context_compressor.rs::recall_summary()` — section级相关性+位置衰减 |
| 会话空闲淘汰 | **完成** | `handler.rs::evict_idle_conversations()` — 30分钟+50个硬上限 |
| ask_user 中断 | **完成** | `agent_loop.rs::AskUserWaiter::interrupt()` — INTERRUPT_SENTINEL 强制取消 |
| 记忆合并 | **完成** | `dream.rs::consolidate_memories_if_due()` — LLM 审查合并（每5次dream） |
| 僵尸进程防护 | **完成** | 所有 `main.rs` + `gateway.rs` — stdin pipe + wait_for_parent_death |
| LLM 辅助压缩 | **完成** | `context_compressor.rs` — LLM 摘要旧对话 + 规则回退 + compressed_summary |
| 语义记忆召回 | **完成** | `memory.rs::to_system_context_for()` — bag-of-words overlap + RELEVANCE_BOOST |
| Jaccard 去重 | **完成** | `memory.rs::content_similar()` — token Jaccard overlap 替代前缀匹配 |

### 剩余待完成

| 组件 | 差距 | 优先级 |
|------|------|--------|
| 前端记忆面板 | 设置页面中展示/管理记忆的 UI 组件 | **中（v0.9.0）** |
| 记忆导出/导入 & 同步 | 标准 JSON 导出/导入 + 跨设备同步（文件/云/P2P） | **低（v1.0.0）** |
| 热进程池 (warm process) | cli_pool.rs 有 TODO，execute_warm 降级为 cold | 低 |
| 网关独立 crate | 方案设计了 `crates/vibe-gateway/`，实际网关逻辑在 `src-tauri/` 中 | 低（当前方式可工作） |

> **已完成确认**（v0.9.0 验证）：v0.8.x 全部 + ask_user 中断 + 记忆合并 + 僵尸进程防护 编译通过；
> 记忆系统完整（持久化 + 三路 Dream + 语义召回 + 时间衰减 + 显式管理 + 记忆内聚合并 + LLM 压缩 + 6步管线 + 空闲淘汰）。
> 进程管理完整（spawn + 健康检查 + 自动重启 + 熔断器 + stdin EOF 殉死防僵尸）。
> ask_user 安全（中断机制防止死锁，用户可随时发新消息打断等待）。

### 旧架构问题（已解决）

以下问题在旧架构中存在，现已通过多进程重构解决：

- ~~Agent 逻辑在 Web Worker（浏览器线程）—— 只能 `postMessage` 通信~~ → Agent 运行在独立 Rust 进程
- ~~工具执行链路太长：Worker -> 主线程 -> Tauri Invoke -> Rust -> 子进程~~ → Agent → IPC → 执行器，直接进程间通信
- ~~预览只是静态截图 + 大纲树，不能编辑~~ → 元素映射 + 内联编辑 + AI 格式调整已实现
- ~~状态全存 localStorage（脆弱、不能跨进程共享）~~ → SQLite 持久化已实现
- ~~Agent 崩溃会卡死 UI~~ → 进程级隔离 + 熔断器 + 自动重启

## 三、目标架构：真正多进程 + DDD

### 3.1 进程分布总览

```mermaid
flowchart TB
    subgraph P1 ["进程 1：前端 (Tauri WebView)"]
        direction TB
        ChatUI["Chat UI Layer"]
        PreviewUI["Preview UI Layer"]
        IPCClient["IPC Client (invoke + listen)"]
    end

    subgraph P2 ["进程 2：网关 (Tauri Main / Middleware)"]
        direction TB
        Gateway["Gateway / Router"]
        SessionRepo["Session Repository (SQLite)"]
        FileWatchSvc["File Watch Service"]
        CacheSvc["Render Cache Service"]
        ProcMgr["Process Lifecycle Manager"]
    end

    subgraph P3 ["进程 3：Agent (独立二进制 vibe-agent)"]
        direction TB
        AgentLoop["Agent Loop (Domain Core)"]
        LLMPort["LLM Port (reqwest SSE)"]
        SkillSvc["Skill Service"]
        ContextSvc["Context Management"]
        FormatterSvc["Response Formatter"]
    end

    subgraph P4 ["进程 4：执行器 (独立二进制 vibe-executor)"]
        direction TB
        CLIPool["OfficeCLI Process Pool"]
        ResidentAgg["Resident File Aggregate"]
        FileRepo["File Repository"]
        PDFSvc["PDF Service"]
    end

    subgraph P5 ["进程 5：预览渲染 (独立二进制 vibe-preview)"]
        direction TB
        RenderEngine["Render Engine"]
        ElemMapper["Element Mapper"]
        DiffEngine["Edit Diff Engine"]
        DocParser["Document Parser"]
    end

    P1 <-->|"Tauri IPC"| P2
    P2 <-->|"Unix Socket\nJSON-RPC"| P3
    P2 <-->|"Unix Socket\nJSON-RPC"| P4
    P2 <-->|"Unix Socket\nJSON-RPC"| P5
    P3 -->|"tool_call\nJSON-RPC"| P2
    P2 -->|"route to executor"| P4
```

### 3.2 DDD 领域边界划分

```mermaid
flowchart LR
    subgraph BC1 ["Bounded Context: Conversation\n(Agent 进程)"]
        AggConv["Aggregate: Conversation"]
        VOMsg["VO: Message"]
        VOTool["VO: ToolCall"]
        SvcLLM["Service: LLMClient"]
        SvcCtx["Service: ContextManager"]
        PortExec["Port: ExecutorPort"]
    end

    subgraph BC2 ["Bounded Context: Document\n(执行器进程)"]
        AggDoc["Aggregate: DocumentSession"]
        VOResident["VO: ResidentState"]
        SvcCLI["Service: CLIPool"]
        SvcFile["Service: FileOps"]
        SvcPDF["Service: PDFOps"]
        PortNotify["Port: NotifyPort"]
    end

    subgraph BC3 ["Bounded Context: Preview\n(预览渲染进程)"]
        AggPreview["Aggregate: PreviewSession"]
        VOElem["VO: ElementInfo"]
        VORender["VO: RenderResult"]
        SvcRender["Service: RenderEngine"]
        SvcMap["Service: ElementMapper"]
        SvcDiff["Service: DiffEngine"]
    end

    subgraph BC4 ["Bounded Context: Gateway\n(网关进程)"]
        AggSession["Aggregate: ChatSession"]
        SvcRoute["Service: Router"]
        SvcCache["Service: RenderCache"]
        SvcWatch["Service: FileWatcher"]
        RepoSession["Repo: SessionStore"]
    end

    BC1 -->|"ExecuteCommand\n(anti-corruption layer)"| BC2
    BC3 -->|"RequestRender\nvia Gateway"| BC2
    BC4 -->|"events"| BC1
    BC4 -->|"events"| BC3
```

**领域职责速查表（务实 DDD — 分层深度按复杂度分级）**：

| crate | 领域 | 核心职责 | 领域对象 | 分层 |
|-------|------|---------|---------|------|
| vibe-agent | 对话智能 | Agent 循环、LLM、工具、记忆、模式、上下文管线 | Conversation, Memory, ToolRegistry, Constraints | 四层 |
| vibe-executor | 文档操作 | OfficeCLI 执行、驻留文件管理、文件读写 | DocumentSession, ResidentFile | 三层 |
| vibe-preview | 文档预览 | HTML 渲染、元素映射、缓存、文件监听 | PreviewSession, RenderedPage | 三层 |
| vibe-gateway | 进程编排 | 子进程生命周期、IPC 路由、熔断器 | ProcessSlot, CircuitBreaker | 扁平 |
| vibe-protocol | 共享协议 | RPC 类型、值对象、方法常量 | Message, RenderResult, ElementInfo | 纯类型 |
| vibe-ipc | 通信设施 | Unix Socket、JSON-RPC、超时 | IpcTransport, IpcClient | 纯设施 |

### 3.3 各进程详细设计

#### 进程 1：前端（Tauri WebView）— 展示层

纯 UI，零业务逻辑。所有数据来自网关事件推送。

#### 进程 2：网关/中间件（Tauri 主进程）

**职责**：
- 启动/管理其他 3 个子进程的生命周期
- 前端 IPC 入口（Tauri invoke）-> 路由到子进程
- 子进程事件 -> 转发给前端（Tauri emit）
- 会话持久化（SQLite）
- 文件监听 -> 通知预览进程刷新
- 渲染缓存（LRU）

#### 进程 3：Agent（独立二进制 `vibe-agent`）

**DDD 领域核心**：Conversation Aggregate

```rust
// domain/conversation.rs
pub struct Conversation {
    id: ConversationId,
    messages: Vec<Message>,
    state: ConversationState,
    resident_file: Option<FilePath>,
    document_context: DocumentContext,
    skill: Option<SkillName>,
}

impl Conversation {
    pub fn receive_user_message(&mut self, content: String) -> Vec<DomainEvent> { ... }
    pub fn receive_tool_result(&mut self, call_id: ToolCallId, result: ToolResult) -> Vec<DomainEvent> { ... }
    pub fn receive_user_reply(&mut self, reply: String) -> Vec<DomainEvent> { ... }
    pub fn compact_context(&mut self) { ... }
}

pub enum DomainEvent {
    StreamTextChunk { content: String },
    ToolCallRequested { call_id: ToolCallId, tool: ToolName, args: Value },
    AskUserRequested { question: String, options: Vec<String> },
    ConversationCompleted,
    SkillDetected { skill: SkillName },
    ProgressUpdated { step: u32, total: u32, desc: String },
}
```

#### 进程 4：执行器（独立二进制 `vibe-executor`）

**DDD 领域核心**：DocumentSession Aggregate

```rust
// domain/document_session.rs
pub struct DocumentSession {
    resident_file: Option<ResidentFile>,
    cli_pool: CLIPool,
}

pub struct ResidentFile {
    path: FilePath,
    opened_at: Instant,
}

impl DocumentSession {
    pub fn execute(&mut self, cmd: ExecuteCommand) -> Result<ExecuteResult, DomainError> {
        // 自动管理驻留状态
        if let Some(file) = cmd.target_file() {
            self.ensure_resident(file)?;
        }
        self.cli_pool.execute(cmd.to_cli_args())
    }

    fn ensure_resident(&mut self, file: &FilePath) -> Result<(), DomainError> {
        if self.resident_file.as_ref().map(|r| &r.path) != Some(file) {
            if let Some(old) = self.resident_file.take() {
                self.cli_pool.execute(vec!["close", &old.path])?;
            }
            self.cli_pool.execute(vec!["open", file])?;
            self.resident_file = Some(ResidentFile { path: file.clone(), opened_at: Instant::now() });
        }
        Ok(())
    }
}
```

#### 进程 5：预览渲染（独立二进制 `vibe-preview`）

**DDD 领域核心**：PreviewSession Aggregate

```rust
// domain/preview_session.rs
pub struct PreviewSession {
    file: FilePath,
    pages: Vec<RenderedPage>,
    element_map: ElementMap,
    selected: Option<ElementPath>,
}

pub struct RenderedPage {
    page_num: usize,
    cache_key: String,        // 缓存文件的绝对路径（替代 html: String）
    elements: Vec<ElementInfo>,
    rendered_at: Instant,
    source_mtime: SystemTime,
}

pub struct ElementInfo {
    pub path: ElementPath,       // "/slide[1]/shape[2]/text"
    pub element_type: ElemType,  // Text, Shape, Image, Table, Cell
    pub editable: bool,
    pub bbox: BBox,
    pub current_value: Option<String>,
    pub properties: HashMap<String, String>,
}

impl PreviewSession {
    pub fn render_page(&mut self, page: usize, width: u32) -> Result<RenderedPage, DomainError> { ... }
    pub fn select_element(&self, path: &ElementPath) -> Option<&ElementInfo> { ... }
    pub fn compute_edit_commands(&self, path: &ElementPath, new_value: &str) -> Vec<CLICommand> { ... }
    pub fn compute_format_commands(&self, path: &ElementPath, props: HashMap<String, String>) -> Vec<CLICommand> { ... }
}
```

## 四、IPC 通信协议（JSON-RPC 2.0 over Unix Socket）

### 4.1 协议设计

所有进程间通信使用 JSON-RPC 2.0，传输层为 Unix Domain Socket（macOS/Linux）或 Named Pipe（Windows）。

```rust
// crates/vibe-protocol/src/lib.rs — 共享协议 crate

use serde::{Deserialize, Serialize};

// === JSON-RPC 基础 ===

#[derive(Serialize, Deserialize)]
pub struct RpcRequest {
    pub jsonrpc: String,        // "2.0"
    pub id: Option<String>,     // UUID v4; None = notification (不需要回复)
    pub method: String,
    pub params: serde_json::Value,
}

#[derive(Serialize, Deserialize)]
pub struct RpcResponse {
    pub jsonrpc: String,
    pub id: String,             // UUID v4 (matches request id)
    pub result: Option<serde_json::Value>,
    pub error: Option<RpcError>,
}

// === Agent 进程方法 ===

pub mod agent {
    pub const METHOD_CHAT: &str = "agent.chat";
    pub const METHOD_STOP: &str = "agent.stop";
    pub const METHOD_USER_REPLY: &str = "agent.user_reply";

    // Agent -> Gateway (notifications, no reply needed)
    pub const NOTIFY_STREAM_TEXT: &str = "agent.notify.stream_text";
    pub const NOTIFY_TOOL_CALL: &str = "agent.notify.tool_call";
    pub const NOTIFY_TOOL_RESULT: &str = "agent.notify.tool_result";
    pub const NOTIFY_ASK_USER: &str = "agent.notify.ask_user";
    pub const NOTIFY_DONE: &str = "agent.notify.done";
    pub const NOTIFY_ERROR: &str = "agent.notify.error";
    pub const NOTIFY_PROGRESS: &str = "agent.notify.progress";
}

// === 执行器进程方法 ===

pub mod executor {
    pub const METHOD_EXEC_OFFICE: &str = "executor.office";
    pub const METHOD_FILE_READ: &str = "executor.file_read";
    pub const METHOD_FILE_WRITE: &str = "executor.file_write";
    pub const METHOD_FILE_EDIT: &str = "executor.file_edit";
    pub const METHOD_PDF: &str = "executor.pdf";
}

// === 预览渲染进程方法 ===

pub mod preview {
    pub const METHOD_RENDER: &str = "preview.render";
    pub const METHOD_SELECT: &str = "preview.select_element";
    pub const METHOD_EDIT: &str = "preview.compute_edit";
    pub const METHOD_FORMAT: &str = "preview.compute_format";

    // Preview -> Gateway (notifications)
    pub const NOTIFY_RENDERED: &str = "preview.notify.rendered";
}

// === 网关 -> 子进程 (lifecycle) ===

pub mod lifecycle {
    pub const METHOD_PING: &str = "lifecycle.ping";
    pub const METHOD_SHUTDOWN: &str = "lifecycle.shutdown";
}
```

### 4.2 IPC 传输层实现

```rust
// crates/vibe-ipc/src/transport.rs

use tokio::net::{UnixListener, UnixStream};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// 每条消息用换行符分隔 (newline-delimited JSON)
pub struct IpcTransport {
    reader: BufReader<tokio::io::ReadHalf<UnixStream>>,
    writer: tokio::io::WriteHalf<UnixStream>,
}

impl IpcTransport {
    pub async fn connect(socket_path: &str) -> Result<Self, std::io::Error> {
        let stream = UnixStream::connect(socket_path).await?;
        let (read_half, write_half) = tokio::io::split(stream);
        Ok(Self {
            reader: BufReader::new(read_half),
            writer: write_half,
        })
    }

    pub async fn send(&mut self, msg: &impl serde::Serialize) -> Result<(), std::io::Error> {
        let json = serde_json::to_string(msg).unwrap();
        self.writer.write_all(json.as_bytes()).await?;
        self.writer.write_all(b"\n").await?;
        self.writer.flush().await
    }

    pub async fn recv<T: serde::de::DeserializeOwned>(&mut self) -> Result<T, std::io::Error> {
        let mut line = String::new();
        self.reader.read_line(&mut line).await?;
        serde_json::from_str(&line).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

/// 子进程服务端
pub struct IpcServer {
    listener: UnixListener,
}

impl IpcServer {
    pub async fn bind(socket_path: &str) -> Result<Self, std::io::Error> {
        let _ = std::fs::remove_file(socket_path); // 清理旧 socket
        let listener = UnixListener::bind(socket_path)?;
        Ok(Self { listener })
    }

    pub async fn accept(&self) -> Result<IpcTransport, std::io::Error> {
        let (stream, _) = self.listener.accept().await?;
        let (read_half, write_half) = tokio::io::split(stream);
        Ok(IpcTransport {
            reader: BufReader::new(read_half),
            writer: write_half,
        })
    }
}
```

### 4.3 进程生命周期管理

```rust
// src-tauri/src/gateway.rs

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::process::Child;
use tokio::sync::Mutex;
use vibe_ipc::IpcClient;
use vibe_protocol::rpc::RpcRequest;

type ProcessName = &'static str;

struct ProcessSlot {
    client: IpcClient,        // IPC 客户端（含熔断器）
    child: Child,             // 子进程句柄
    socket_path: PathBuf,
    binary_path: PathBuf,
}

pub struct ProcessManager {
    slots: Arc<Mutex<HashMap<ProcessName, ProcessSlot>>>,
    binaries_dir: Arc<Mutex<Option<PathBuf>>>,
}

impl ProcessManager {
    pub fn new() -> Self { ... }

    /// 启动所有子进程并建立 IPC 连接
    pub async fn spawn_all(&self, binaries_dir: &PathBuf) -> anyhow::Result<()> {
        let processes: Vec<(ProcessName, PathBuf)> = vec![
            ("executor", binaries_dir.join("vibe-executor")),
            ("agent", binaries_dir.join("vibe-agent")),
            ("preview", binaries_dir.join("vibe-preview")),
        ];
        for (name, binary) in &processes {
            let socket_path = tmp.join(format!("vibe-{}-{}.sock", name, pid));
            self.spawn_and_connect(name, binary, &socket_path).await?;
        }
        Ok(())
    }

    /// 重启子进程：kill 旧进程 → 重新 spawn → 重建 IPC → 重置熔断器
    pub async fn restart_process(&self, name: ProcessName) -> anyhow::Result<()> { ... }

    /// 健康检查：向每个进程发 lifecycle.ping，超时则触发 restart_process
    pub async fn health_check(&self) { ... }

    /// 调用子进程（自动检测熔断状态，Open 时自动重启）
    async fn call_process(&self, name: ProcessName, method: &str, params: Value) -> Result<Value, String> {
        // 检查熔断器状态 → Open 则自动重启
        let circuit = slot.client.circuit_state().await;
        if circuit.is_open() {
            self.restart_process(name).await?;
        }
        // 发送请求（5s 超时）
        let resp = slot.client.request(RpcRequest::call(method, params)).await?;
        ...
    }

    pub async fn shutdown_all(&self) { ... }
}
```

#### 4.3.1 IpcClient — 超时 + 熔断器

每个 `IpcClient` 内置 5s 请求超时和熔断器（Circuit Breaker），防止子进程挂死时整个应用"僵尸化"。

```rust
// crates/vibe-ipc/src/client.rs

/// 熔断器状态
pub enum CircuitState {
    Closed,                          // 正常运行
    Open { opened_at: Instant },     // 拒绝请求，等待冷却
    HalfOpen,                        // 允许一个探测请求
}

pub struct CircuitConfig {
    pub failure_threshold: u32,      // 连续失败次数阈值（默认 3）
    pub cooldown: Duration,          // Open → HalfOpen 冷却时间（默认 10s）
}

pub struct IpcClient {
    writer: Arc<Mutex<WriteHalf<UnixStream>>>,
    pending: Arc<Mutex<HashMap<String, oneshot::Sender<RpcResponse>>>>,
    timeout: Duration,               // 请求超时（默认 5s）
    failures: Arc<AtomicU32>,        // 连续失败计数
    circuit_state: Arc<Mutex<CircuitState>>,
    circuit_config: CircuitConfig,
}

impl IpcClient {
    /// 发送请求，等待响应（带超时 + 熔断器）
    pub async fn request(&self, req: RpcRequest) -> Result<RpcResponse> {
        self.check_circuit().await?;           // 检查熔断状态
        // ... send request ...
        match tokio::time::timeout(self.timeout, rx).await {
            Ok(Ok(resp)) => { self.record_success().await; Ok(resp) }
            Ok(Err(_))  => { self.record_failure().await; Err(...) }  // 连接丢失
            Err(_)      => { self.record_failure().await; Err(...) }  // 超时
        }
    }

    /// 通知（不需要回复，绕过熔断器）
    pub async fn notify(&self, req: RpcRequest) -> Result<()> { ... }

    /// 重置熔断器（进程重启后调用）
    pub async fn reset_circuit(&self) { ... }
}
```

**熔断器状态转换**：

```
Closed ──(3次连续失败)──▶ Open ──(10s冷却)──▶ HalfOpen
   ▲                                              │
   └────────────(探测请求成功)──────────────────────┘
                                                  │
                            (探测请求失败)──▶ Open
```

## 五、预览 + 编辑需求深入设计

### 5.1 核心需求拆解

用户需要的预览面板实际包含三个层次的功能：

```mermaid
flowchart TB
    subgraph Level1 ["层次1：预览（只读查看）"]
        Render["文档渲染为 HTML/SVG"]
        PageNav["翻页/缩放/全览"]
        AutoRefresh["文件变更时自动刷新"]
    end

    subgraph Level2 ["层次2：内容直接修改"]
        ClickText["点击文本元素"]
        InlineEdit["原地编辑文字内容"]
        SaveBack["保存回文档"]
    end

    subgraph Level3 ["层次3：AI 格式调整"]
        SelectElem["选中任意元素"]
        ShowProps["显示当前属性"]
        MiniChat["弹出 AI 对话框"]
        GenCommand["Agent 生成 set 命令"]
        ApplyFormat["执行格式变更"]
    end

    Level1 --> Level2 --> Level3
```

### 4.2 预览渲染方案

**方案选择**：使用 OfficeCLI `view html` 作为渲染引擎（已验证可用），而非自己解析 OOXML。

渲染流程：
```
文件路径
  → Executor Actor: officecli view <file> html --json
  → 获得 HTML 字符串
  → Preview Actor: 注入 data-path 属性到每个元素
  → 缓存结果 (file_path, mtime, page) -> HTML
  → 推送给前端渲染
```

**元素映射注入**（Preview Actor 的核心工作）：

OfficeCLI `view html` 输出的 HTML 已包含结构化标签，Preview Actor 负责：
1. 解析 HTML（用 `scraper` 或 `select` crate）
2. 为每个可交互元素注入 `data-path`、`data-type`、`data-editable` 属性
3. 生成元素映射 JSON：`{ path: "/slide[1]/shape[2]", type: "text", bbox: {x,y,w,h}, editable: true }`

```rust
// 元素映射数据结构
struct ElementInfo {
    path: String,           // OfficeCLI 路径如 "/slide[1]/shape[2]/text"
    element_type: String,   // "text" | "shape" | "image" | "table" | "cell"
    editable: bool,         // 是否支持内联编辑
    bbox: Option<BBox>,     // 在页面中的位置（用于高亮）
    current_value: String,  // 当前文本内容（可编辑元素）
    properties: HashMap<String, String>, // 当前格式属性
}
```

### 4.3 内容直接修改（层次2 详细设计）

**交互流程**：

```mermaid
sequenceDiagram
    participant U as 用户
    participant FE as 前端 PreviewPanel
    participant MW as 中间件
    participant Exec as 执行器 Actor
    participant Prev as 预览 Actor

    U->>FE: 双击文本元素 "Q2 报告"
    FE->>FE: 该元素变为 contenteditable
    FE->>FE: 显示编辑工具栏（确认/取消）
    U->>FE: 修改为 "Q3 报告"，点确认或回车
    FE->>MW: invoke("preview_edit", {file, path, newValue: "Q3 报告"})
    MW->>Exec: 执行 officecli set <file> <path> --prop text="Q3 报告"
    Exec-->>MW: 成功
    MW->>Prev: 请求增量渲染该页
    Prev-->>MW: 新 HTML
    MW-->>FE: event("preview:page_updated", {page, html})
    FE->>FE: 更新该页 HTML（不闪烁）
```

**前端编辑组件设计**：

```typescript
// InlineEditor.tsx — 文本原地编辑
interface InlineEditorProps {
  element: ElementInfo;        // 当前选中元素
  onCommit: (newValue: string) => void;  // 确认编辑
  onCancel: () => void;        // 取消
}

// 触发条件：双击 data-editable="true" 的文本元素
// 表现：
//   1. 该 DOM 元素变为 contenteditable
//   2. 文字变为可选中/修改
//   3. 上方浮现小工具栏 [✓ 确认] [✕ 取消]
//   4. 按 Enter = 确认，按 Esc = 取消
//   5. 点击元素外 = 确认并保存
```

**支持编辑的元素类型**：

| 文档类型 | 可编辑元素 | 编辑方式 |
|---------|-----------|---------|
| PPTX | 文本框文字、标题 | contenteditable |
| PPTX | 表格单元格 | contenteditable |
| DOCX | 段落文本 | contenteditable |
| DOCX | 标题 | contenteditable |
| DOCX | 列表项 | contenteditable |
| XLSX | 单元格内容 | input 框 |
| XLSX | 公式 | input 框（显示公式） |

### 4.4 AI 格式调整（层次3 详细设计）

**交互流程**：

```mermaid
sequenceDiagram
    participant U as 用户
    participant FE as 前端 PreviewPanel
    participant MW as 中间件
    participant Agent as Agent Actor
    participant Exec as 执行器 Actor

    U->>FE: 选中元素（单击）
    FE->>FE: 元素高亮 + 显示属性栏
    U->>FE: 点击 "AI 调整" 按钮
    FE->>FE: 弹出 AI 格式对话框（紧邻元素）
    U->>FE: 输入 "改成深蓝色加粗48号"
    FE->>MW: invoke("preview_ai_format", {file, path, instruction, currentProps})
    MW->>Agent: 格式调整请求（含元素当前属性 + 用户指令）
    Agent->>Agent: LLM 生成 office set 命令
    Agent-->>MW: 命令序列
    MW->>Exec: 执行命令序列
    Exec-->>MW: 全部成功
    MW-->>FE: event("preview:format_applied", {commands})
    FE->>FE: 刷新预览 + 对话框显示 "已应用"
```

**AI 格式对话框设计**：

```
┌─────────────────────────────────────┐
│ 📐 AI 格式调整                  ✕   │
│─────────────────────────────────────│
│ 已选中: /slide[1]/shape[1] (标题)  │
│ 当前: 宋体 36pt 黑色 常规          │
│─────────────────────────────────────│
│ 💬 改成深蓝色加粗48号              │
│                                     │
│ 🤖 已应用 3 项变更：               │
│    · 字色 → #1a237e (深蓝)         │
│    · 字重 → bold                    │
│    · 字号 → 48pt                    │
│─────────────────────────────────────│
│ [输入格式调整指令...]        [发送] │
└─────────────────────────────────────┘
```

**Agent 格式调整的 System Prompt 片段**：

```
你是一个格式调整助手。用户选中了文档元素，告诉你想要的格式变化。
你需要生成 officecli set 命令来实现。

当前选中元素：
- 文件: {file}
- 路径: {path}
- 类型: {type}
- 当前属性: {props_json}

用户指令: {instruction}

请输出 JSON 格式的命令序列，例如：
[
  {"action": "set", "file": "...", "path": "...", "props": {"font-color": "#1a237e"}},
  {"action": "set", "file": "...", "path": "...", "props": {"font-bold": "true"}}
]
```

### 4.5 预览面板整体 UI 布局

```
┌─────────────────────────────────────────────────────┐
│ 📄 report.pptx          [< 1/8 >] [🔍 100%] [⚙]  │  ← 工具栏
├─────────────────────────────────────────────────────┤
│ ┌─────────────────────────────┐ ┌─────────────────┐│
│ │                             │ │ 选中: 标题      ││  ← 属性栏
│ │    [文档 HTML/SVG 渲染区]   │ │ 类型: text      ││
│ │                             │ │ 字体: 宋体 36pt ││
│ │   点击元素 → 蓝色边框高亮   │ │ 颜色: #333333   ││
│ │   双击文本 → 进入编辑模式   │ │                 ││
│ │                             │ │ [✏ 编辑内容]   ││
│ │                             │ │ [🤖 AI 调整]   ││
│ │                             │ │ [📋 复制路径]  ││
│ └─────────────────────────────┘ └─────────────────┘│
├─────────────────────────────────────────────────────┤
│ [在系统应用中打开]                   [刷新预览]    │  ← 底部操作
└─────────────────────────────────────────────────────┘
```

## 六、Cargo Workspace 目录结构

```
vibeoffice/
├── Cargo.toml                    # workspace root
├── crates/
│   ├── vibe-protocol/            # 共享协议 crate（所有进程依赖）
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs           # 导出所有协议类型
│   │       ├── rpc.rs           # JSON-RPC 2.0 基础类型
│   │       ├── agent.rs         # Agent 方法 + 参数/返回类型
│   │       ├── executor.rs      # 执行器方法 + 参数/返回类型
│   │       ├── preview.rs       # 预览方法 + 参数/返回类型
│   │       └── domain.rs        # 共享领域值对象 (Message, ToolCall, ElementInfo)
│   │
│   ├── vibe-ipc/                 # IPC 传输层 crate
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── transport.rs     # Unix Socket 读写
│   │       ├── server.rs        # IPC 服务端 (子进程用)
│   │       └── client.rs        # IPC 客户端 (网关用)
│   │
│   ├── vibe-gateway/             # 网关/中间件 (Tauri 主进程)
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs           # Tauri 命令注册
│   │       ├── main.rs          # Tauri 入口
│   │       ├── router.rs        # 前端 invoke -> IPC 路由
│   │       ├── event_bus.rs     # 子进程通知 -> Tauri emit
│   │       ├── process_mgr.rs   # 子进程生命周期管理
│   │       ├── session_store.rs # SQLite 会话存储
│   │       ├── file_watcher.rs  # notify 文件监听
│   │       └── render_cache.rs  # LRU 渲染缓存
│   │
│   ├── vibe-agent/               # Agent 进程 (独立二进制)
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs          # 进程入口 (accept IPC)
│   │       ├── domain/
│   │       │   ├── mod.rs
│   │       │   ├── conversation.rs  # Aggregate: Conversation
│   │       │   ├── message.rs       # VO: Message, ToolCall
│   │       │   └── events.rs        # Domain Events
│   │       ├── application/
│   │       │   ├── mod.rs
│   │       │   ├── chat_handler.rs  # 处理 chat 请求
│   │       │   └── format_handler.rs # 处理 AI 格式调整请求
│   │       ├── infrastructure/
│   │       │   ├── mod.rs
│   │       │   ├── llm_client.rs    # reqwest SSE 流式
│   │       │   ├── sse_parser.rs    # SSE event 解析
│   │       │   └── executor_port.rs # 调用执行器的适配器
│   │       └── services/
│   │           ├── mod.rs
│   │           ├── skill_detector.rs  # 技能检测
│   │           ├── context_mgr.rs     # 上下文压缩
│   │           └── response_fmt.rs    # 回复排版
│   │
│   ├── vibe-executor/            # 执行器进程 (独立二进制)
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs          # 进程入口
│   │       ├── domain/
│   │       │   ├── mod.rs
│   │       │   ├── document_session.rs  # Aggregate
│   │       │   ├── resident.rs          # VO: ResidentFile
│   │       │   └── cli_command.rs       # VO: CLICommand
│   │       ├── application/
│   │       │   ├── mod.rs
│   │       │   └── execute_handler.rs   # 处理执行请求
│   │       └── infrastructure/
│   │           ├── mod.rs
│   │           ├── cli_pool.rs          # OfficeCLI 子进程池
│   │           ├── file_ops.rs          # 文件读写
│   │           └── pdf_ops.rs           # PDF 操作 (lopdf)
│   │
│   └── vibe-preview/             # 预览渲染进程 (独立二进制)
│       ├── Cargo.toml
│       └── src/
│           ├── main.rs          # 进程入口
│           ├── domain/
│           │   ├── mod.rs
│           │   ├── preview_session.rs   # Aggregate
│           │   ├── element.rs           # VO: ElementInfo, ElementPath
│           │   └── render_result.rs     # VO: RenderedPage
│           ├── application/
│           │   ├── mod.rs
│           │   ├── render_handler.rs    # 处理渲染请求
│           │   ├── select_handler.rs    # 处理元素选择
│           │   └── edit_handler.rs      # 处理编辑命令生成
│           └── infrastructure/
│               ├── mod.rs
│               ├── officecli_renderer.rs # 调用 OfficeCLI view html
│               ├── html_parser.rs       # HTML 解析 + data-path 注入
│               ├── cache.rs             # CacheManager: 文件缓存通道
│               └── diff_engine.rs       # 编辑 diff -> CLI 命令
│
├── src/                          # React 前端 (完全重写)
│   ├── App.tsx
│   ├── main.tsx
│   ├── lib/
│   │   ├── types.ts             # 前端类型 (镜像 vibe-protocol)
│   │   └── ipc.ts              # Tauri invoke + listen 统一封装
│   ├── stores/
│   │   ├── chat-store.ts       # 聊天状态 (从后端事件驱动)
│   │   ├── preview-store.ts    # 预览状态
│   │   └── session-store.ts    # 会话列表
│   └── components/
│       ├── chat/
│       │   ├── ChatArea.tsx
│       │   ├── MessageBubble.tsx
│       │   └── ChatInput.tsx
│       ├── sidebar/
│       │   └── Sidebar.tsx
│       ├── settings/
│       │   └── SettingsPanel.tsx
│       └── preview/
│           ├── PreviewPanel.tsx      # 主面板
│           ├── DocCanvas.tsx         # HTML 渲染画布 + 事件代理
│           ├── ElementOverlay.tsx    # 选中高亮 + 属性面板
│           ├── InlineEditor.tsx      # contenteditable 编辑器
│           └── AIFormatDialog.tsx    # AI 格式对话框
│
├── docs/
│   └── DESIGN.md
├── package.json
└── vite.config.ts
```

### Cargo.toml (workspace root)

```toml
[workspace]
members = [
    "crates/vibe-protocol",
    "crates/vibe-ipc",
    "crates/vibe-gateway",
    "crates/vibe-agent",
    "crates/vibe-executor",
    "crates/vibe-preview",
]

[workspace.dependencies]
tokio = { version = "1", features = ["full"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
uuid = { version = "1", features = ["v4"] }
tracing = "0.1"
tracing-subscriber = "0.3"
anyhow = "1"
```

## 七、关键组件详细设计 + 代码

### 7.1 Agent 进程 — LLM SSE 客户端

```rust
// crates/vibe-agent/src/infrastructure/llm_client.rs

use reqwest::Client;
use tokio::sync::mpsc;
use crate::domain::events::DomainEvent;

pub struct LLMClient {
    client: Client,
    base_url: String,
    api_key: String,
    model: String,
}

#[derive(Debug)]
pub enum SSEEvent {
    TextDelta(String),
    ToolCallStart { id: String, name: String },
    ToolCallDelta { id: String, args_chunk: String },
    ToolCallEnd { id: String },
    Done,
}

impl LLMClient {
    pub fn new(base_url: String, api_key: String, model: String) -> Self {
        Self { client: Client::new(), base_url, api_key, model }
    }

    pub async fn stream_chat(
        &self,
        messages: &[vibe_protocol::domain::Message],
        tools: &[vibe_protocol::domain::ToolDef],
        event_tx: mpsc::Sender<SSEEvent>,
    ) -> anyhow::Result<()> {
        let body = serde_json::json!({
            "model": self.model,
            "messages": messages,
            "tools": tools,
            "stream": true,
        });

        let resp = self.client
            .post(format!("{}/chat/completions", self.base_url))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await?;

        let mut stream = resp.bytes_stream();
        let mut buffer = String::new();
        let mut current_tool_calls: Vec<PartialToolCall> = Vec::new();

        while let Some(chunk) = stream.next().await {
            let bytes = chunk?;
            buffer.push_str(&String::from_utf8_lossy(&bytes));

            // Parse SSE lines
            while let Some(line_end) = buffer.find('\n') {
                let line = buffer[..line_end].trim().to_string();
                buffer = buffer[line_end + 1..].to_string();

                if line.starts_with("data: ") {
                    let data = &line[6..];
                    if data == "[DONE]" {
                        event_tx.send(SSEEvent::Done).await?;
                        return Ok(());
                    }
                    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(data) {
                        self.process_chunk(&parsed, &mut current_tool_calls, &event_tx).await?;
                    }
                }
            }
        }
        Ok(())
    }

    async fn process_chunk(
        &self,
        chunk: &serde_json::Value,
        tool_calls: &mut Vec<PartialToolCall>,
        tx: &mpsc::Sender<SSEEvent>,
    ) -> anyhow::Result<()> {
        let delta = &chunk["choices"][0]["delta"];

        // Text content
        if let Some(content) = delta["content"].as_str() {
            if !content.is_empty() {
                tx.send(SSEEvent::TextDelta(content.to_string())).await?;
            }
        }

        // Tool calls
        if let Some(tcs) = delta["tool_calls"].as_array() {
            for tc in tcs {
                let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                if let Some(func) = tc["function"].as_object() {
                    if let Some(name) = func.get("name").and_then(|n| n.as_str()) {
                        // New tool call
                        while tool_calls.len() <= idx {
                            tool_calls.push(PartialToolCall::default());
                        }
                        tool_calls[idx].id = tc["id"].as_str().unwrap_or("").to_string();
                        tool_calls[idx].name = name.to_string();
                        tx.send(SSEEvent::ToolCallStart {
                            id: tool_calls[idx].id.clone(),
                            name: name.to_string(),
                        }).await?;
                    }
                    if let Some(args) = func.get("arguments").and_then(|a| a.as_str()) {
                        if idx < tool_calls.len() {
                            tool_calls[idx].args.push_str(args);
                            tx.send(SSEEvent::ToolCallDelta {
                                id: tool_calls[idx].id.clone(),
                                args_chunk: args.to_string(),
                            }).await?;
                        }
                    }
                }
            }
        }

        // Finish reason
        if chunk["choices"][0]["finish_reason"].as_str() == Some("tool_calls") {
            for tc in tool_calls.drain(..) {
                tx.send(SSEEvent::ToolCallEnd { id: tc.id }).await?;
            }
        }

        Ok(())
    }
}

#[derive(Default)]
struct PartialToolCall {
    id: String,
    name: String,
    args: String,
}
```

### 7.2 执行器进程 — OfficeCLI 进程池

```rust
// crates/vibe-executor/src/infrastructure/cli_pool.rs

use std::process::{Child, Command, Stdio};
use std::io::{BufRead, BufReader, Write};
use tokio::sync::Mutex;

pub struct CLIPool {
    binary_path: String,
    warm_process: Mutex<Option<WarmProcess>>,
}

struct WarmProcess {
    child: Child,
    stdin: std::process::ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
    resident_file: Option<String>,
}

impl CLIPool {
    pub fn new(binary_path: String) -> Self {
        Self {
            binary_path,
            warm_process: Mutex::new(None),
        }
    }

    pub async fn execute(&self, args: Vec<String>) -> Result<String, String> {
        // 对于支持驻留模式的操作，使用热进程
        // 对于 create/batch 等操作，用独立子进程（避免阻塞池）
        let action = args.first().map(|s| s.as_str()).unwrap_or("");

        match action {
            "get" | "set" | "add" | "remove" | "view" | "query" | "move" | "swap" => {
                self.execute_warm(args).await
            }
            _ => {
                self.execute_cold(args).await
            }
        }
    }

    async fn execute_cold(&self, args: Vec<String>) -> Result<String, String> {
        let output = Command::new(&self.binary_path)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("OFFICECLI_BATCH_ALLOW_STDIN_REDIRECT", "1")
            .output()
            .map_err(|e| format!("Failed to execute: {}", e))?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).into_owned())
        }
    }

    async fn execute_warm(&self, args: Vec<String>) -> Result<String, String> {
        // 热进程模式：通过 open/close 保持文件驻留
        // 这里简化处理，实际需要更复杂的状态机
        self.execute_cold(args).await // TODO: 实现热进程复用
    }

    pub async fn ensure_resident(&self, file: &str) -> Result<(), String> {
        let mut pool = self.warm_process.lock().await;
        if let Some(ref proc) = *pool {
            if proc.resident_file.as_deref() == Some(file) {
                return Ok(()); // 已驻留
            }
            // 关闭旧文件
            drop(pool);
            self.execute_cold(vec!["close".into(), proc.resident_file.clone().unwrap()]).await?;
        }
        // 打开新文件
        self.execute_cold(vec!["open".into(), file.into()]).await?;
        Ok(())
    }
}
```

### 7.3 预览渲染进程 — 元素映射

```rust
// crates/vibe-preview/src/infrastructure/html_parser.rs

use scraper::{Html, Selector, ElementRef};
use vibe_protocol::preview::{ElementInfo, ElemType, BBox};

pub struct HtmlParser;

impl HtmlParser {
    /// 解析 OfficeCLI `view html` 输出，注入交互属性
    pub fn parse_and_annotate(raw_html: &str, file_path: &str) -> AnnotatedResult {
        let doc = Html::parse_document(raw_html);
        let mut elements: Vec<ElementInfo> = Vec::new();
        let mut annotated_html = raw_html.to_string();

        // OfficeCLI 输出的 HTML 中，元素通常有 class/id 标识路径
        // 我们解析这些标识，注入 data-path 属性
        let shape_selector = Selector::parse("[class*='shape'], [class*='text-box'], [class*='cell'], [class*='paragraph']").unwrap();

        for (idx, element) in doc.select(&shape_selector).enumerate() {
            let elem_path = Self::extract_path(&element, idx);
            let elem_type = Self::detect_type(&element);
            let text_content = Self::extract_text(&element);
            let editable = matches!(elem_type, ElemType::Text | ElemType::Cell | ElemType::Title);

            elements.push(ElementInfo {
                path: elem_path.clone(),
                element_type: elem_type,
                editable,
                bbox: Self::extract_bbox(&element),
                current_value: if editable { Some(text_content.clone()) } else { None },
                properties: Self::extract_properties(&element),
            });

            // 注入 data 属性到 HTML
            let old_tag = Self::get_opening_tag(&element);
            let new_tag = format!(
                r#"{} data-path="{}" data-type="{:?}" data-editable="{}" data-idx="{}""#,
                &old_tag[..old_tag.len()-1], // 去掉 >
                elem_path, elem_type, editable, idx
            ) + ">";
            annotated_html = annotated_html.replacen(&old_tag, &new_tag, 1);
        }

        AnnotatedResult {
            html: annotated_html,
            elements,
        }
    }

    fn extract_path(element: &ElementRef, fallback_idx: usize) -> String {
        // 从 class/id/data 属性推断 OfficeCLI 路径
        if let Some(id) = element.value().attr("id") {
            if id.starts_with('/') {
                return id.to_string();
            }
        }
        if let Some(class) = element.value().attr("class") {
            // 如 "slide-1-shape-2" -> "/slide[1]/shape[2]"
            if let Some(path) = Self::class_to_path(class) {
                return path;
            }
        }
        format!("/element[{}]", fallback_idx + 1)
    }

    fn class_to_path(class: &str) -> Option<String> {
        // 解析 OfficeCLI HTML class 命名规则
        // 具体规则取决于 OfficeCLI view html 的输出格式
        // 这里给出示例逻辑
        let parts: Vec<&str> = class.split('-').collect();
        if parts.len() >= 4 && parts[0] == "slide" {
            let slide_num = parts[1].parse::<usize>().ok()?;
            let elem_type = parts[2];
            let elem_num = parts[3].parse::<usize>().ok()?;
            Some(format!("/slide[{}]/{}[{}]", slide_num, elem_type, elem_num))
        } else {
            None
        }
    }

    fn detect_type(element: &ElementRef) -> ElemType {
        let tag = element.value().name();
        let class = element.value().attr("class").unwrap_or("");

        if class.contains("title") || class.contains("heading") { ElemType::Title }
        else if class.contains("text") || tag == "p" || tag == "span" { ElemType::Text }
        else if class.contains("image") || tag == "img" { ElemType::Image }
        else if class.contains("table") || tag == "table" { ElemType::Table }
        else if class.contains("cell") || tag == "td" || tag == "th" { ElemType::Cell }
        else { ElemType::Shape }
    }

    fn extract_text(element: &ElementRef) -> String {
        element.text().collect::<Vec<_>>().join("")
    }

    fn extract_bbox(_element: &ElementRef) -> Option<BBox> {
        // 从 style 属性解析 position/width/height
        None // TODO: 解析 inline style
    }

    fn extract_properties(element: &ElementRef) -> std::collections::HashMap<String, String> {
        let mut props = std::collections::HashMap::new();
        if let Some(style) = element.value().attr("style") {
            for part in style.split(';') {
                let kv: Vec<&str> = part.splitn(2, ':').collect();
                if kv.len() == 2 {
                    props.insert(kv[0].trim().to_string(), kv[1].trim().to_string());
                }
            }
        }
        props
    }

    fn get_opening_tag(element: &ElementRef) -> String {
        let html = element.html();
        html.split('>').next().map(|s| format!("{}>", s)).unwrap_or_default()
    }
}

pub struct AnnotatedResult {
    pub html: String,
    pub elements: Vec<ElementInfo>,
}
```

### 7.4 网关 — Tauri 命令注册 + 路由

```rust
// src-tauri/src/gateway.rs — Tauri Commands

use vibe_protocol::{agent, executor, preview};
use vibe_protocol::rpc::RpcRequest;

// === Agent 命令 ===

#[tauri::command]
pub async fn agent_chat(
    pm: tauri::State<'_, ProcessManager>,
    session_id: String,
    message: String,
) -> Result<(), String> {
    let params = serde_json::json!({
        "session_id": session_id,
        "message": message,
    });
    pm.agent_exec(agent::METHOD_CHAT, params).await?;
    Ok(())
}

#[tauri::command]
pub async fn agent_stop(pm: tauri::State<'_, ProcessManager>) -> Result<(), String> {
    pm.agent_exec(agent::METHOD_STOP, serde_json::json!({})).await?;
    Ok(())
}

// === 预览命令 ===

#[tauri::command]
pub async fn preview_open(
    pm: tauri::State<'_, ProcessManager>,
    file: String,
) -> Result<(), String> {
    let params = serde_json::json!({ "file": file, "page": 1 });
    pm.preview_exec(preview::METHOD_RENDER, params).await?;
    Ok(())
}

#[tauri::command]
pub async fn preview_edit(
    pm: tauri::State<'_, ProcessManager>,
    file: String,
    path: String,
    value: String,
) -> Result<(), String> {
    // 1. 让预览进程计算 CLI 命令
    let params = serde_json::json!({ "path": path, "new_value": value });
    let commands = pm.preview_exec(preview::METHOD_EDIT, params).await?;

    // 2. 命令序列转发给执行器执行
    if let Some(cmds) = commands.as_array() {
        for cmd in cmds {
            if let Some(args) = cmd.as_array() {
                let str_args: Vec<String> = args.iter()
                    .filter_map(|a| a.as_str().map(String::from)).collect();
                pm.executor_exec(
                    executor::METHOD_EXEC_OFFICE,
                    serde_json::json!({ "args": str_args }),
                ).await?;
            }
        }
    }
    Ok(())
}
```

### 7.5 前端 — IPC 封装 + 预览画布

```typescript
// src/lib/ipc.ts — Tauri IPC 统一封装

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

// === Agent API ===
export const agentAPI = {
  chat: (sessionId: string, message: string) =>
    invoke('agent_chat', { sessionId, message }),
  stop: () => invoke('agent_stop'),
  reply: (reqId: string, reply: string) =>
    invoke('agent_reply', { reqId, reply }),
};

// === Preview API ===
export const previewAPI = {
  open: (file: string) => invoke('preview_open', { file }),
  close: () => invoke('preview_close'),
  page: (page: number) => invoke('preview_page', { page }),
  edit: (file: string, path: string, value: string) =>
    invoke('preview_edit', { file, path, value }),
  aiFormat: (file: string, path: string, instruction: string, currentProps: Record<string, string>) =>
    invoke('preview_ai_format', { file, path, instruction, currentProps }),
  select: (file: string, path: string) =>
    invoke('preview_select', { file, path }),
  refresh: () => invoke('preview_refresh'),
  readCache: (cacheKey: string) =>            // 通过文件缓存通道读取 HTML
    invoke('read_preview_cache', { cacheKey }),
};

// === Preview Event ===
// rendered 事件不再包含 html，改为 cacheKey + totalPages
export type PreviewEvent =
  | { type: 'rendered'; page: number; cacheKey: string; elements: ElementInfo[]; totalPages: number }
  | { type: 'element_props'; path: string; props: Record<string, string> }
  | { type: 'format_applied'; commands: string[][]; success: boolean }
  | { type: 'edit_saved'; path: string; success: boolean };
```

```typescript
// src/components/preview/DocCanvas.tsx — 核心预览画布组件

import { useCallback, useRef, useEffect } from 'react';
import morphdom from 'morphdom';
import { usePreviewStore } from '../../stores/preview-store';
import { previewAPI } from '../../lib/ipc';

export function DocCanvas() {
  const containerRef = useRef<HTMLDivElement>(null);
  const { html, selectedPath, editingPath, file } = usePreviewStore();

  // 用 morphdom 做 DOM diff patch（替代 dangerouslySetInnerHTML）
  // 优点：保留滚动位置、选中高亮、contenteditable 编辑状态
  useEffect(() => {
    if (!containerRef.current) return;
    if (!html) { containerRef.current.innerHTML = ''; return; }

    const temp = document.createElement('div');
    temp.innerHTML = html;

    morphdom(containerRef.current, temp, {
      childrenOnly: true,
      onBeforeElUpdated(fromEl, toEl) {
        // 正在编辑的元素不更新
        if (fromEl.getAttribute('contenteditable') === 'true') return false;
        // 保留选中高亮
        if (fromEl.getAttribute('data-selected') === 'true') {
          toEl.setAttribute('data-selected', 'true');
        }
        return true;
      },
      onBeforeNodeDiscarded(node) {
        // 正在编辑的节点不丢弃
        if (node instanceof HTMLElement && node.getAttribute('contenteditable') === 'true') {
          return false;
        }
        return true;
      },
    });
  }, [html]);

  // 事件代理：捕获所有点击，通过 data-path 识别元素
  const handleClick = useCallback((e: React.MouseEvent) => {
    if (editingPath) return; // 编辑中不切换选中
    const target = (e.target as HTMLElement).closest('[data-path]');
    if (!target || !file) return;

    const path = target.getAttribute('data-path')!;
    usePreviewStore.getState().selectElement(path);
    previewAPI.select(file, path);
  }, [file, editingPath]);

  // 双击进入编辑模式
  const handleDoubleClick = useCallback((e: React.MouseEvent) => {
    const target = (e.target as HTMLElement).closest('[data-editable="true"]');
    if (!target) return;

    const path = target.getAttribute('data-path')!;
    usePreviewStore.getState().startEditing(path, target.textContent || '');
  }, []);

  return (
    <div
      ref={containerRef}
      className="preview-canvas flex-1 overflow-auto p-4"
      onClick={handleClick}
      onDoubleClick={handleDoubleClick}
    />
  );
}
```

## 八、大对象缓存通道

### 8.1 问题

预览 HTML（500KB+）通过 JSON-RPC Unix Socket 传输，会：
- 阻塞其他消息（chat、tool_call 等），延迟高
- JSON 序列化/反序列化大字符串耗时
- 占用 IPC 缓冲区

### 8.2 方案：文件缓存通道

预览进程将渲染好的 HTML 写入临时文件，IPC 只传递文件路径（cache_key）。前端通过 Tauri 命令读取文件内容。

```rust
// crates/vibe-preview/src/infrastructure/cache.rs

pub struct CacheManager {
    cache_dir: PathBuf,   // $TMPDIR/.vibe_cache/
}

impl CacheManager {
    pub fn new() -> Self {
        let cache_dir = std::env::temp_dir().join(".vibe_cache");
        std::fs::create_dir_all(&cache_dir).ok();
        Self { cache_dir }
    }

    /// 写入 HTML 到缓存文件，返回绝对路径作为 cache_key
    pub fn write(&self, file: &str, page: usize, html: &str) -> Result<String> {
        let key = Self::make_key(file, page);    // 哈希文件名 + 页码
        let path = self.cache_dir.join(&key);
        std::fs::write(&path, html)?;
        Ok(path.to_string_lossy().into_owned())
    }

    /// 读取缓存文件（带路径遍历保护）
    pub fn read(&self, cache_key: &str) -> Result<String> {
        let path = PathBuf::from(cache_key);
        if !path.starts_with(&self.cache_dir) {
            anyhow::bail!("Invalid cache key: path traversal detected");
        }
        Ok(std::fs::read_to_string(&path)?)
    }

    /// 清理超过 1 小时的缓存文件
    pub fn cleanup(&self) { ... }
}
```

### 8.3 数据流

```
Preview 进程                          Gateway (Tauri)                    Frontend
    │                                     │                                │
    │ render HTML (500KB+)                │                                │
    │ cache.write(file, page, html)       │                                │
    │ → cache_key: "/tmp/.vibe_cache/    │                                │
    │   a1b2c3_p1.html"                  │                                │
    │                                     │                                │
    │ IPC: RenderResult {                 │                                │
    │   cache_key, elements, page,        │                                │
    │   total_pages                       │                                │
    │ } ─────────────────────────────────▶│                                │
    │                                     │ Tauri emit:                    │
    │                                     │ preview:rendered               │
    │                                     │ { cacheKey, elements, ... } ──▶│
    │                                     │                                │
    │                                     │                        invoke('read_preview_cache',
    │                                     │ ◀───────────────────────────────│  { cacheKey })
    │                                     │ read file, return HTML          │
    │                                     │ ───────────────────────────────▶│
    │                                     │                         set html state
    │                                     │                         morphdom patch
```

### 8.4 RenderResult 协议变更

```rust
// 旧版：html 直接在 IPC 中传输
pub struct RenderResult {
    pub html: String,           // 500KB+ 阻塞 IPC
    pub elements: Vec<ElementInfo>,
    pub page: usize,
}

// 新版：只传缓存路径
pub struct RenderResult {
    pub cache_key: String,      // 缓存文件绝对路径
    pub elements: Vec<ElementInfo>,
    pub page: usize,
    pub total_pages: usize,
}
```

### 8.5 Tauri 缓存读取命令

```rust
// src-tauri/src/lib.rs

#[tauri::command]
fn read_preview_cache(cache_key: String) -> Result<String, String> {
    let cache_dir = std::env::temp_dir().join(".vibe_cache");
    let path = std::path::PathBuf::from(&cache_key);
    // 路径遍历保护
    if !path.starts_with(&cache_dir) {
        return Err("Invalid cache key".into());
    }
    std::fs::read_to_string(&path).map_err(|e| format!("Cannot read cache: {e}"))
}
```

## 九、构建与部署

```mermaid
flowchart LR
    subgraph Build ["cargo build --release (workspace)"]
        Protocol["vibe-protocol (lib)"]
        IPC["vibe-ipc (lib)"]
        Gateway["vibe-gateway (bin)"]
        Agent["vibe-agent (bin)"]
        Executor["vibe-executor (bin)"]
        Preview["vibe-preview (bin)"]
    end

    subgraph FE ["vite build"]
        Dist["dist/ (HTML+JS+CSS)"]
    end

    Gateway --> Bundle["tauri build"]
    Agent --> Bundle
    Executor --> Bundle
    Preview --> Bundle
    Dist --> Bundle

    Bundle --> DMG["macOS .dmg\n(4 binaries bundled)"]
    Bundle --> MSI["Windows .msi"]
```

**打包**：Tauri 的 sidecar 功能自动将 3 个子进程二进制捆绑到安装包中。

## 十、风险与缓解

| 风险 | 缓解措施 |
|------|---------|
| 多进程调试复杂 | 每个进程独立日志 (tracing)；开发模式下可单进程运行 |
| IPC 序列化开销 | JSON-RPC + Unix socket，延迟 <1ms；大对象走文件缓存通道 |
| OfficeCLI HTML 格式不稳定 | element_map 解析增加容错；版本锁定 OfficeCLI |
| 子进程异常退出 | ProcessManager 自动重启 + 熔断器 + stdin EOF 殉死（网关死亡→子进程自动退出） |
| 前端 XSS (渲染 HTML) | ammonia crate 清洗；Shadow DOM 隔离 |
| Rust 学习曲线 | DDD 分层降低单模块复杂度；每个 crate 独立可测试 |
| IPC 阻塞 | 5s 请求超时 + 熔断器；大 HTML 走文件缓存而非 IPC |
| 缓存文件泄露 | CacheManager 启动时清理 1 小时以上的旧缓存 |

# VibeOffice 技术方案

> 版本：v0.9.0 | 日期：2026-06-01 | 状态：中断机制 + 记忆合并 + 僵尸进程防护

---

## 1. 产品定位

VibeOffice 是一个**面向 Office 用户的桌面 AI 助手**。用户通过自然语言对话，创建、查看、美化和修改 Word/Excel/PowerPoint/PDF 文档。

基于 Tauri 构建桌面应用，Rust 多进程后端 + React 前端。

**参考项目**（MIT License）：
- [OfficeCli](https://github.com/iOfficeAI/OfficeCli) — 文档操作 CLI 能力参考
- [OpenClaude](https://github.com/Gitlawb/openclaude) — Agent 运行时架构参考

**目标用户**：非技术背景的 Office 用户，通过聊天窗口完成文档工作。

---

## 1.1 战略定位

> **护城河在 Office 领域能力，不在 Agent 基础设施。**

Agent/Memory/ToolRegistry 这些基础设施，未来各家产品趋同。真正的竞争壁垒是：

| 能力 | 说明 | 为什么难复制 |
|------|------|------------|
| **模板库** | 覆盖真实场景的高质量模板（季度汇报、年终总结、财务模型、竞品分析...） | 需要领域专家 + 大量用户反馈迭代 |
| **技能库** | 结构化工作流（"做一个可以汇报的 PPT" 不是一句 prompt） | 需要拆解为多步骤操作链 + 质量评估 |
| **风格知识** | 不是"深色科技风"四个字，而是配色、字号、间距参数组合 | 需要设计规范 + A/B 测试 |
| **质量评估** | 生成后自动检查排版对齐、数据一致性、视觉规范 | 需要 Office 渲染引擎深度集成 |
| **最佳实践** | "领导满意的周报"背后的隐性知识 | 需要大量真实反馈沉淀 |

**开发投入原则**：Agent 基础设施够用即可，主要精力投向 Office 领域能力深化。

---

## 1.2 设计原则

### 架构原则

| 原则 | 说明 | 实现 |
|------|------|------|
| **务实 DDD** | 复杂进程（agent）保留四层，薄进程（executor/preview）扁平化 | DDD 是工具不是宗教 |
| **进程级隔离** | 崩溃不传播，每个进程可独立重启；网关死亡子进程殉死 | 独立 OS 进程 + 熔断器 + stdin EOF 殉死 |
| **IPC 总线** | 进程间通过 Unix Socket + JSON-RPC 2.0 通信，协议定义在共享 crate | vibe-protocol 定义所有 method/params/notify |
| **插件化工具** | 新增工具域不修改 Agent 核心循环 | ToolRegistry + ToolDomain，注册即可用 |

### Agent 设计原则

| 原则 | 说明 | 实现 |
|------|------|------|
| **Karpathy 约束** | Token budget / 观察先于修改 / 连续错误限制 / 成本追踪 | constraints.rs，5 个硬约束 |
| **引擎驱动而非 Prompt 驱动** | 创作模式有实际代码逻辑控制 Agent 行为，不只是换 prompt | modes.rs 状态机 + mode_planner.rs LLM 预飞 |
| **LLM 预飞 + 规则 Fallback** | 关键决策用轻量 LLM 调用提升质量，失败回退到纯规则 | plan_genesis/plan_flow ~200-600 tokens |
| **闭环工具执行** | Agent 等待真实工具结果，不用占位符 | IPC request-response + 30s timeout |
| **跨会话记忆** | 学到的经验跨会话持久化，语义召回 + LLM Dream 提炼 | memory.rs + dream.rs + context_compressor.rs |
| **反偷懒引用** | 禁止 "基于你的发现" 等空话，必须给出具体出处 | System Prompt 硬约束 |

### UI/UX 设计原则

| 原则 | 说明 | 实现 |
|------|------|------|
| **即时反馈** | 任何操作点击后立即有视觉变化，不允许"点了没反应" | loading 动画 / 按压缩放 / skeleton |
| **异步可感知** | 长时间操作必须展示进度，用户始终知道"正在动" | 进度条 + 工具调用通知 + streaming 文字 |
| **简洁第一** | 界面元素最少化，不堆功能 | 空状态只有 logo + 模板；模式选择收到下拉 |
| **操作入口统一** | 模式切换同时支持图形下拉和斜杠命令 | ChatInput 常驻下拉 + /genesis、/flow、/normal |
| **失败可恢复** | 操作失败自动 revert，不留脏状态 | 模式切换失败回退到原模式 |

### 记忆系统原则

| 原则 | 说明 | 实现 |
|------|------|------|
| **三路 Dream** | 规则提取零成本 + LLM 深度提炼 + 定期记忆合并 | dream.rs 规则→LLM→consolidate |
| **语义召回 + 时间衰减** | 记忆注入按话题相关性 × 指数衰减排序 | keyword_overlap × time_decay(半衰期3天) |
| **渐进学习** | 重复模式自动增强，低频/陈旧模式自然淘汰 | confidence × sqrt(use_count) × decay |
| **记忆内聚** | 语义重复→合并，冲突→以近为准，宽泛→删除 | LLM 审查（每 5 次 dream），不增不减 |
| **5步上下文管线** | 严重程度递增：budget → snip → micro → collapse → autocompact | context_manager.rs 预算驱动 |
| **显式记忆管理** | 用户可通过自然语言/IPC 增删查改记忆和规则 | manage_memory 信号工具 + IPC |
| **Summary 智能召回** | compressed_summary 按 section 相关性过滤注入 | recall_summary + 位置衰减 |

---

## 2. 系统架构

### 2.1 整体架构

```mermaid
flowchart TB
    subgraph P1 ["进程 1：前端 (Tauri WebView)"]
        ChatUI["Chat UI Layer"]
        PreviewUI["Preview UI Layer (morphdom)"]
        IPCClient["IPC Client (invoke + listen)"]
    end

    subgraph P2 ["进程 2：网关 (Tauri Main / Gateway)"]
        Gateway["Gateway / ProcessManager"]
        CacheCmd["read_preview_cache"]
        ProcMgr["Process Lifecycle + Circuit Breaker"]
    end

    subgraph P3 ["进程 3：Agent (vibe-agent)"]
        AgentLoop["Agent Loop"]
        LLMPort["LLM Client (reqwest SSE)"]
        SkillSvc["Skill Service"]
    end

    subgraph P4 ["进程 4：执行器 (vibe-executor)"]
        CLIPool["OfficeCLI Process Pool"]
        FileOps["File / PDF Operations"]
    end

    subgraph P5 ["进程 5：预览 (vibe-preview)"]
        RenderEngine["Render Engine"]
        CacheMgr["CacheManager (文件缓存)"]
        ElemMapper["Element Mapper"]
    end

    P1 <-->|"Tauri IPC (invoke)"| P2
    P2 <-->|"Unix Socket\nJSON-RPC 2.0"| P3
    P2 <-->|"Unix Socket\nJSON-RPC 2.0"| P4
    P2 <-->|"Unix Socket\nJSON-RPC 2.0"| P5
```

### 2.2 领域边界（进程 = 领域）

| 进程 (crate) | 领域 | 核心职责 | 领域对象 | 分层 |
|------|------|---------|---------|------|
| **vibe-agent** | 对话智能 | Agent 循环、LLM 调用、工具编排、记忆管理、创作模式、上下文管线 | Conversation, Memory, ToolRegistry, CreativeMode, Constraints | 四层（domain/services/infrastructure/application） |
| **vibe-executor** | 文档操作 | OfficeCLI 命令执行、驻留文件管理、文件读写 | DocumentSession, ResidentFile | 三层（domain/infrastructure/application） |
| **vibe-preview** | 文档预览 | HTML 渲染、元素映射、缓存管理、文件变更监听 | PreviewSession, RenderedPage | 三层（domain/infrastructure/application） |
| **vibe-gateway** (src-tauri) | 进程编排 | 子进程生命周期、IPC 路由转发、熔断器、缓存通道 | ProcessSlot, CircuitBreaker | 扁平（Tauri command + gateway 模块） |
| **vibe-protocol** (lib) | 共享协议 | RPC 类型定义、领域值对象、方法常量 | Message, RenderResult, ElementInfo | 纯类型定义（无逻辑） |
| **vibe-ipc** (lib) | 通信基础设施 | Unix Socket 连接、JSON-RPC 序列化、超时控制 | IpcTransport, IpcClient, IpcServer | 纯基础设施 |

### 2.3 架构设计原则

| 原则 | 做法 | 原因 |
|------|------|------|
| 真正多进程 | 5 个独立 OS 进程，crash 互不影响 | Agent/执行器/预览崩溃不影响 UI 和其他进程 |
| DDD 领域边界 | 进程边界 = 领域边界 | 每个 crate 独立可测试，职责清晰 |
| IPC 总线 | Unix Domain Socket + JSON-RPC 2.0 | 低延迟（<1ms），跨平台，安全（无网络端口） |
| 超时 + 熔断 | IpcClient 内置 5s 超时 + Circuit Breaker | 防止子进程挂死导致整个应用"僵尸化" |
| 文件缓存通道 | 大 HTML 写临时文件，IPC 只传路径 | 避免 500KB+ HTML 阻塞 IPC 通道 |
| morphdom 增量更新 | DOM diff patch 替代整体替换 | 保留滚动位置、选中高亮、编辑状态 |
| 批量优先 | 文档创建强制 create + batch 两步完成 | 避免逐行 add 的多轮调用，性能提升 10-50 倍 |
| 驻留自动管理 | Agent 循环自动 open/close 文件 | 无需 LLM 手动管理驻留模式 |

### 2.3 进程间通信

```
用户输入
  → 前端 (React)
  → Tauri invoke("agent_chat") → Gateway ProcessManager
  → ProcessManager.agent_exec() → IPC (Unix Socket) → Agent 进程
  → Agent 内 reqwest SSE 请求 LLM API
  → Agent 流式通知 → Gateway → Tauri emit → 前端渲染
  → 工具执行路径：
    Agent → IPC notify → Gateway
    → Gateway.executor_exec() → IPC → 执行器进程
    → 执行器调用 officecli / PDF 操作 → 返回结果
    → Gateway → 通知 Agent → 继续 Agent 循环
  → 预览路径：
    前端 → invoke("preview_open") → Gateway
    → Gateway.preview_exec() → IPC → 预览进程
    → 预览进程渲染 HTML → CacheManager 写文件 → 返回 cache_key
    → Gateway → Tauri emit("preview:rendered", { cacheKey, elements })
    → 前端 invoke("read_preview_cache", { cacheKey }) → 读取 HTML
    → morphdom 增量更新 DOM
  → 需求确认路径：
    Agent → notify(ask_user) → Gateway → Tauri emit → 前端渲染 QuestionBubble
    → 用户选择 → invoke("agent_reply") → Gateway → IPC → Agent 恢复循环
```

### 2.4 熔断器（Circuit Breaker）

每个 IpcClient 内置熔断器，防止子进程挂死时整个应用卡死：

```
状态转换：
Closed ──(3次连续失败)──▶ Open ──(10s冷却)──▶ HalfOpen
  ▲                                              │
  └────────────(探测请求成功)──────────────────────┘
                                                │
                          (探测请求失败)──▶ Open
```

- **Closed**：正常运行，请求正常通过
- **Open**：拒绝所有请求，等待 10s 冷却
- **HalfOpen**：允许 1 个探测请求，成功→Closed，失败→Open
- 网关检测到 Open 状态时自动重启子进程

### 2.5 大对象缓存通道

预览 HTML（500KB+）不通过 IPC 传输，改用文件缓存：

```
预览进程渲染 HTML → CacheManager 写入 $TMPDIR/.vibe_cache/
→ IPC 只传 cache_key（文件路径）→ 前端通过 read_preview_cache 读取
```

优点：
- IPC 通道不再被大 HTML 阻塞，chat/tool_call 消息延迟低
- 文件系统读取比 IPC 传输 + JSON 序列化快
- 缓存文件自动清理（1 小时过期）

---

## 3. 技术栈

### 3.1 前端（WebView 内）

| 技术 | 版本 | 作用 |
|------|------|------|
| React | 19.x | UI 框架 |
| Vite | 8.x | 构建工具 |
| TailwindCSS | 4.x | 样式 |
| Zustand | 5.x | 状态管理 |
| react-markdown | 10.x | AI 回复 markdown 渲染 |
| rehype-highlight | 7.x | 代码高亮 |
| Lucide React | 1.x | 图标 |

### 3.2 桌面壳

| 技术 | 版本 | 作用 |
|------|------|------|
| Tauri | 2.x | 桌面应用框架（系统 WebView） |
| Rust | 1.95+ | Tauri 后端命令 |

### 3.3 外部依赖

| 依赖 | 作用 |
|------|------|
| officecli | Office 文档 CRUD（单二进制，无运行时依赖） |
| lopdf + pdf-extract | PDF 结构读写 + 文本提取（纯 Rust，无 C 依赖） |
| OpenAI-compatible LLM API | 大模型推理（默认小米 Mimo，兼容 OpenAI / DeepSeek / Ollama） |

---

## 4. Agent 设计

### 4.1 Agent 循环流程

```mermaid
sequenceDiagram
    participant U as 用户
    participant FE as 前端 (React)
    participant GW as 网关 (Tauri Main)
    participant AG as Agent 进程 (vibe-agent)
    participant LLM as LLM API
    participant EX as 执行器 (vibe-executor)

    U->>FE: 输入消息
    FE->>GW: invoke("agent_chat", {sessionId, message})
    GW->>AG: IPC: agent.chat

    Note over AG: 意图检测 → 按需加载技能
    Note over AG: 上下文管理：compactMessages + microCompact

    AG->>LLM: reqwest SSE (messages + tools)

    loop 流式响应
        LLM-->>AG: text chunk
        AG-->>GW: IPC notify: agent.notify.stream_text
        GW-->>FE: Tauri emit("agent:stream_text")
        FE-->>U: 渲染流式文字
    end

    alt LLM 调用 ask_user（需求不明确）
        LLM-->>AG: tool_call(ask_user, {question, options})
        AG-->>GW: IPC notify: agent.notify.ask_user
        GW-->>FE: Tauri emit("agent:ask_user")
        FE-->>U: 显示 QuestionBubble
        U->>FE: 选择选项或输入回复
        FE->>GW: invoke("agent_reply", {reqId, reply})
        GW->>AG: IPC: agent.user_reply
        Note over AG: 注入用户回复，继续循环
    else LLM 调用 office 工具
        LLM-->>AG: tool_call(office, {action: "create", ...})
        AG-->>GW: IPC notify: agent.notify.tool_call
        GW-->>FE: Tauri emit("agent:tool_start")
        FE-->>U: ActionSummary 显示操作摘要

        Note over AG: 驻留模式自动管理：open/close 无需 LLM 关心

        AG->>GW: IPC: executor.office({args})
        GW->>EX: IPC: executor.office
        EX-->>GW: 执行结果
        GW-->>AG: RPC response
        AG-->>GW: IPC notify: agent.notify.tool_result
        GW-->>FE: Tauri emit("agent:tool_result")
        FE-->>U: ActionSummary 更新状态
    end

    Note over AG: 如有更多工具调用，继续循环
    Note over AG: microCompact 压缩旧工具输出

    AG->>LLM: reqwest SSE (messages + tool_result)
    LLM-->>AG: text chunks (总结回复)
    AG-->>GW: IPC notify: agent.notify.done
    GW-->>FE: Tauri emit("agent:done")
    FE-->>U: 渲染最终回复
```

### 4.2 架构演进

VibeOffice 已从早期的 Web Worker + TypeScript Agent 架构，迁移到 Rust 多进程架构：

| 维度 | 旧架构 (已移除) | 新架构 (当前) |
|------|----------------|-------------|
| Agent 运行位置 | Web Worker (浏览器线程) | 独立 Rust 进程 (vibe-agent) |
| 工具执行 | Worker → postMessage → Tauri invoke | Agent → IPC request-response → Gateway → 执行器 |
| 通信方式 | postMessage + Promise | Unix Socket + JSON-RPC 2.0 |
| 状态管理 | Zustand + localStorage | Zustand (前端) + SQLite (网关) + 进程内 Conversation |
| 上下文管理 | 无 | 5步递增管线 (budget→snip→micro→collapse→auto) + 语义召回 + LLM Dream |
| 崩溃隔离 | Agent 崩溃卡死 UI | 进程级隔离，自动重启 |
| LLM 调用 | fetch SSE (浏览器) | reqwest SSE (Rust) |
| 工具体系 | 硬编码 | ToolRegistry 插件化 (ToolDomain × N) |
| ask_user | 无 | oneshot channel 挂起/恢复 + 中断机制（interrupt） |

**当前代码分布**：
- Rust 后端：5 个 crate (protocol / ipc / agent / executor / preview) + gateway
- TypeScript 前端：纯展示层 + IPC 通信 + Zustand 状态管理

### 4.2.1 Agent 记忆系统

Agent 进程内维护五层记忆：

```
┌─────────────────────────────────────────────┐
│ 第 0 层：长期记忆（磁盘持久化）              │
│ agent_memories.json → MemoryStore           │
│ 分类: Preference/ToolPattern/Pitfall/       │
│       Shortcut/Knowledge                    │
│ 评分: confidence×√use_count×decay + 话题相关性 │
├─────────────────────────────────────────────┤
│ 第 1 层：System Prompt（动态构建）           │
│ BASE_SYSTEM_PROMPT                          │
│ + ToolDomain.system_context (Office/File等) │
│ + memory_context (长期记忆摘要)              │
│ + skill_context (按需加载的专业技能)         │
│ + template_context (文档模板骨架)            │
│ + operation_log (最近 30 条文档操作)         │
├─────────────────────────────────────────────┤
│ 第 2 层：消息历史（上下文管理）              │
│ trim_messages: >50 条 → 保留最近 20 条       │
│ microCompact: 旧工具输出 → 头500+尾300       │
│ truncate_tool_output: 按 action 不同阈值     │
├─────────────────────────────────────────────┤
│ 第 3 层：Conversation Aggregate（进程内存）   │
│ session_id → Conversation{messages, skill}  │
│ resident_file 驻留文件追踪                   │
├─────────────────────────────────────────────┤
│ 第 4 层：SQLite 持久化（网关侧）             │
│ sessions + messages 表                       │
│ 前端双写 localStorage + SQLite              │
└─────────────────────────────────────────────┘
```

#### Dream 机制（经验提炼 — 双路架构）

每次 Agent Turn 完成后，双路 Dream 自动运行：

```
Agent Turn 完成
     ↓
┌─── 第 1 路：规则提取（零成本，总是执行） ───────────────┐
│ dream::dream(messages, memory)                           │
│   ├── extract_style_preferences    → Preference           │
│   ├── extract_tool_pitfalls        → Pitfall              │
│   ├── extract_file_patterns        → Shortcut             │
│   └── extract_doc_type_preferences → Preference           │
└──────────────────────────────────────────────────────────┘
     ↓
┌─── 第 2 路：LLM 深度提炼（~300-500 tokens） ───────────┐
│ dream::dream_with_llm(messages, memory, llm)             │
│   ├── 对话 < 6 条 → 跳过（节省 token）                   │
│   ├── 格式化最近 30 条消息为压缩文本                      │
│   ├── LLM 提取 5 类结构化经验（JSON 数组）               │
│   │   preference / tool_pattern / pitfall /               │
│   │   shortcut / knowledge                                │
│   ├── 每条含 category + content + confidence              │
│   └── LLM 失败 → 静默降级（规则 dream 已执行）           │
└──────────────────────────────────────────────────────────┘
     ↓
memory.save() → agent_memories.json (磁盘持久化)
     ↓
┌─── 第 3 路：记忆合并（每 5 次 dream 触发一次） ──────────┐
│ dream::consolidate_memories_if_due(memory, llm)            │
│   ├── 记忆 < 20 条 → 跳过（无需合并）                     │
│   ├── 格式化所有记忆为 ID|cat|conf|used|last|content       │
│   ├── LLM 审查：语义重复 → merge_into，冲突 → 以近为准    │
│   │   过于宽泛 → delete                                    │
│   └── 输出变更 JSON 数组 → 批量 remove/update              │
└──────────────────────────────────────────────────────────┘
     ↓
下次启动 → MemoryStore::open() → 语义召回注入 System Prompt
```

#### 语义记忆召回（含时间衰减）

记忆注入按 **话题相关性 × 时间衰减** 综合评分：

```
用户消息 "帮我做一个深色风格的 PPT"
     ↓
to_system_context_for(current_topic)
     ↓
对每条记忆计算：
  base_score = confidence × sqrt(use_count)
  decay      = e^(-age × ln2 / 259200)          ← 半衰期 3 天，地板 0.1
  relevance  = keyword_overlap(memory.content, topic)  ← bag-of-words
  final_score = base_score × decay + relevance × 2.0
     ↓
按 final_score 降序取 top 100 → 按 category 分组注入 System Prompt
```

衰减曲线：

| 距离上次使用 | decay 系数 | 效果 |
|---|---|---|
| 刚用过 | 1.00 | 完整权重 |
| 1 天前 | 0.79 | 轻微衰减 |
| 3 天前 | 0.50 | 半衰期 |
| 1 周前 | 0.20 | 显著衰减 |
| 2 周+ | 0.10 | 地板值，不完全消失 |

特点：
- **近期记忆优先**：刚学到的经验权重最高
- **话题相关记忆优先**：当前讨论 PPT 时，PPT 相关经验排在前面
- **轻量级**：bag-of-words token overlap + 指数衰减，不需要 embedding 服务器
- **Jaccard 去重**：记忆相似度判断升级为 token Jaccard overlap（阈值 0.7）

#### 显式记忆管理

Agent 提供 `manage_memory` 信号工具，用户可通过自然语言管理记忆：

```
用户："记住我喜欢深色风格"    → manage_memory(add_rule, "用户喜欢深色风格")
用户："忘记关于 PPT 的偏好"   → manage_memory(remove, id="xxx")
用户："我有哪些记忆？"        → manage_memory(list)
用户："清除所有记忆"          → manage_memory(clear)
用户："设一条规则：不要用红色"  → manage_memory(add_rule, "不要在文档中使用红色")
用户："看看我的规则"          → manage_memory(list_rules)
```

两层接入：
1. **信号工具**（`manage_memory`）— Agent 在对话中自动调用
2. **IPC 方法**（`agent.manage_memory`）— 前端设置页面直接调用

#### Compressed Summary 智能召回

compressed_summary 不再无脑注入，而是按 section 相关性过滤：

```
compressed_summary:
  [决策] 用户选了深色风格 PPT
  [操作] 已创建 report.pptx
  [状态] 当前文件 report.pptx 8/10 页
  [偏好] 极简商务风格
  [注意] 第 3 页 batch 失败

用户新消息: "继续做剩下的两页"
     ↓
recall_summary(summary, current_topic)
     ↓
score = keyword_overlap + category_boost + position_recency
  - [状态]+[注意] 自动 +0.3（始终重要）
  - 越靠后的 section 越近期，+0.05×N
  - 过滤 relevance < 0.1
     ↓
只注入相关 section → 节省 token
全部不相关 → 完全跳过
```

#### 记忆系统演进路线（TODO）

**Phase 1 — 记忆导出/导入 & 跨设备同步（v1.0.0）**

- 导出/导入标准 JSON 格式
- 可选同步方案：文件同步 / 云 API / P2P mDNS

### 4.2.2 Karpathy 约束系统

Agent 循环内嵌 Karpathy 风格的安全护栏（`constraints.rs`），防止 Agent 失控：

```
┌─────────────────────────────────────────────────────────┐
│ TurnConstraints (每轮 Agent Turn 初始化)                 │
│                                                         │
│ ① Token Budget    — 每轮最大 30k token（输入+输出）      │
│    超预算 → Verdict::Stop(TokenBudgetExceeded)          │
│                                                         │
│ ② Observation-First — 修改操作前必须先观察               │
│    未 read/view 就 write/set → Verdict::ThinkFirst      │
│    提醒 LLM 先查看文档状态                               │
│                                                         │
│ ③ Consecutive Error Limit — 同一工具连续失败 3 次即停止   │
│    防止蛮力重试：失败→换策略，而非无限重复                │
│                                                         │
│ ④ Tool Call Ceiling — 单轮最多 20 次工具调用              │
│    防止无限循环                                          │
│                                                         │
│ ⑤ Cost Tracking — 实时估算 token 消耗和费用              │
│    budget_hint() 注入到 progress 通知中                  │
└─────────────────────────────────────────────────────────┘
```

约束在 Agent 循环中的嵌入点：

```rust
for round in 0..max_rounds {
    // ① pre_round_check → 预算/成本/次数检查
    match constraints.pre_round_check() { ... }
    
    // LLM call
    // ⑤ record_llm_tokens(estimate)
    
    for tc in tool_calls {
        // ② check_tool_call → observation-first 检查
        // ③ record_success / record_error → 连续错误计数
        // ④ record_tool_call → 调用次数 + token 累计
    }
}
```

### 4.2.3 创作模式（Creative Modes）

Agent 支持三种创作模式。**模式不是 prompt hack，而是真正改变 Agent Loop 控制流的引擎。**

#### 架构概览

```
用户消息
    ↓
pre_process_mode(conversation)     ← 模式引擎在 LLM 调用前运行
    ├── Genesis: 状态机推进 + 生成指令注入
    ├── Flow: 内容分析 + 格式匹配 + 扩写规划
    └── Normal: 无操作
    ↓
返回 mode_injection (Option<String>)
    ↓
注入到 messages[] 作为额外 System 消息
    ↓
LLM 调用（带模式感知的 System Prompt + 引擎指令）
    ↓
工具执行 + 约束检查
```

#### 创世模式 (Genesis) — 状态机驱动

```
GenesisEngine {
    phase: GenesisPhase,      // 5 个阶段的有限状态机
    doc_type: Option<DocType>, // 推断出的文档类型
    slots: Vec<Slot>,          // 动态生成的问题槽位
    plan: Option<CreationPlan> // 编译后的创作方案
}

状态机转移：
┌──────┐  seed_received()  ┌───────┐  record_answer()×N  ┌──────┐
│ Seed │ ───────────────→  │ Probe │ ──────────────────→  │ Plan │
└──────┘                   └───────┘                      └──────┘
                              │  skip_to_plan()               │
                              └───────────────────────────────┘
                                                              │ compile_plan()
                                                              ↓
                                                         ┌───────┐  build_complete()  ┌─────────┐
                                                         │ Build │ ────────────────→  │ Present │
                                                         └───────┘                    └─────────┘
```

**核心逻辑**（LLM 预飞 + 规则 fallback）：

1. **Seed → Probe**：`mode_planner::plan_genesis(spark, llm)` 调用轻量 LLM（~200-500 tokens）
   理解用户灵感，生成：
   - 推断的文档类型（比纯关键词评分更准确）
   - 结合灵感定制的 3-5 个 Slot 问题（不是固定模板）
   - 可选的风格提示
   若 LLM 调用失败，fallback 到 `infer_doc_type_rules` + `generate_slots_rules`。

2. **Probe**：每轮只输出 1 个 Slot 的问题（`current_question()`），
   用户回答后 `record_answer()` 推进到下一个槽位。
   支持"跳过"/"默认"→ 自动填充默认值。
   支持"直接生成"→ `skip_to_plan()` 批量填默认值。

3. **Plan**：`compile_plan()` 把所有 Slot 答案编译为 `CreationPlan`：
   - 文件名（从主题槽位提取）
   - 风格（从风格槽位映射到 officecli 风格名）
   - 文档结构（每个 Slot 变为一个 PlanSection）
   - batch 命令提示

4. **Build → Present**：引擎指示 LLM 执行创建，完成后要求具体汇报。

#### 心流模式 (Flow) — 分析引擎驱动

```
用户零散输入 "AI趋势 大模型 注意力机制 去年增长300%"
        ↓
analyze_flow_input(raw_input) → FlowAnalysis
        │
        ├── split_into_fragments() → ["AI趋势", "大模型", "注意力机制", "去年增长300%"]
        ├── classify_input()       → BulletPoints (avg_len=7, 4 fragments)
        ├── extract_key_points()   → 去重后 4 个要点
        ├── match_format()         → Pptx (score: ppt=1.5, excel=0, word=0.5, conf=75%)
        ├── build_structure()      → [封面, 第2-5页(各含1要点), 总结]
        └── plan_expansion()       → [
              "AI趋势"      → ExpandWithDetails ("内容较简短")
              "大模型"       → ExpandWithDetails
              "注意力机制"   → ExpandWithDetails
              "去年增长300%" → AddTransitions ("补充上下文")
            ]
```

**分析引擎**（LLM 预飞 + 规则 fallback）：

主路径：`mode_planner::plan_flow(raw_input, llm)` 调用轻量 LLM（~300-600 tokens），输出：
- 推荐格式 + 推荐理由（而不只是关键词匹配分数）
- 保留用户原话的核心要点提取
- 上下文感知的文档结构设计
- 每个片段的定制扩写策略 + 理由

Fallback：`analyze_flow_input()` 纯 Rust 规则引擎，包含 6 个组件：

| 组件 | 职责 | 核心算法 |
|------|------|---------|
| `split_into_fragments` | 分割输入为独立片段 | 按行分割 + 去除 bullet 标记 |
| `classify_input` | 判断输入类型 | avg_len > 80 → ParagraphDraft; has_numbers → DataListing; etc. |
| `extract_key_points` | 提取去重后的核心要点 | 大小写归一化 + HashSet 去重 |
| `match_format` | 匹配最佳文档格式 | 关键词评分 + InputType boost → 加权投票 |
| `build_structure` | 规划文档结构 | 按 DocType 生成 section 模板，分配 fragments |
| `plan_expansion` | 制定扩写策略 | len > 80 → PreserveVerbatim; > 30 → AddTransitions; else → ExpandWithDetails |

**扩写策略枚举**：
- `PreserveVerbatim`：原文足够详细，直接保留
- `AddTransitions`：补充过渡语句衔接上下文
- `ExpandWithDetails`：内容简短，需要展开细节
- `StructureAsTable`：结构化为表格
- `SummarizeAsTitle`：概括为标题

#### 技术实现文件

| 文件 | 内容 |
|------|------|
| `modes.rs` | GenesisEngine 状态机 + FlowAnalysis 引擎 + Slot/Plan/Section 类型 + 规则 fallback |
| `mode_planner.rs` | LLM 预飞调用：plan_genesis + plan_flow + JSON 结构化输出解析 |
| `agent_loop.rs::pre_process_mode()` | async 模式控制器：在主 LLM 调用前运行引擎，生成指令注入 |
| `handler.rs` | `agent.set_mode` IPC 方法，初始化引擎实例 |
| `ModePicker.tsx` | 前端三按钮选择器 |
| `ipc.ts` | `agentAPI.setMode()` Tauri 命令 |

**Token 消耗估算**：
| 模式 | 预飞 LLM 调用 | 主 LLM 调用 | 总计 |
|------|--------------|------------|------|
| Normal | 0 | ~2000-5000 | ~2000-5000 |
| Genesis | ~200-500 (plan_genesis) | ~1500-3000 (per question round) | ~4000-8000 |
| Flow | ~300-600 (plan_flow) | ~2000-5000 (generation) | ~2300-5600 |

### 4.2.4 DDD 分层（vibe-agent）

```
crates/vibe-agent/
├── domain/                          ← 领域层：纯业务逻辑，无 IO 依赖
│   ├── conversation.rs              Conversation 聚合根
│   ├── events.rs                    领域事件定义
│   └── mod.rs                       re-export: CreativeMode, Memory, Constraints
│                                    (逻辑上属于 domain，物理上暂在 services，
│                                     通过 pub use 建立领域边界)
├── services/                        ← 应用服务层：编排逻辑
│   ├── agent_loop.rs                Agent 循环（编排 LLM + 工具 + 模式）
│   ├── context_manager.rs           5步递增上下文管线 (budget→snip→micro→collapse→auto)
│   ├── context_compressor.rs        LLM 辅助上下文压缩 (contextCollapse 实现)
│   ├── dream.rs                     Dream 领域服务（经验提取）
│   ├── mode_planner.rs              LLM 预飞调用（Genesis/Flow 意图理解）
│   ├── modes.rs                     创作模式引擎（状态机 + 分析器）
│   ├── constraints.rs               Karpathy 约束策略
│   ├── memory.rs                    记忆存储（含 IO → 未来移至 infrastructure）
│   ├── tool_defs.rs                 工具定义 + 动态 System Prompt 构建
│   └── tool_registry.rs             插件化工具注册
├── infrastructure/                  ← 基础设施层：外部系统交互
│   └── llm_client.rs                LLM API 调用（reqwest SSE）
└── application/                     ← 应用层：IPC 请求处理
    └── handler.rs                   JSON-RPC 路由 + 模式切换 + 生命周期
```

DDD 边界原则（务实 DDD — 工具不是宗教）：
- **domain 层**定义"是什么"（实体、值对象、领域事件）
- **services 层**定义"做什么"（Agent 循环、Dream 提炼、模式控制）
- **infrastructure 层**定义"怎么做"（LLM API、文件 IO）
- **application 层**定义"从哪来"（IPC 请求路由）

**分层深度按复杂度分级**：
- `vibe-agent`（复杂）：保留完整四层（domain/services/infrastructure/application）— 有 Conversation、Memory、Tool 等丰富领域概念
- `vibe-executor`（中等）：保留三层（domain + infrastructure + application）— DocumentSession 有真实驻留文件管理逻辑
- `vibe-preview`（中等）：保留三层 — PreviewSession 管渲染页面状态
- **原则**：不为分层而分层。如果某层只有一个转发 struct，不新增该层。

UI 设计原则：
- **即时反馈**：任何操作点击后立即有视觉变化（loading 动画、状态切换）
- **简洁第一**：空状态只保留 logo + 模板选择，模式切换收到输入框旁常驻下拉
- **可感知**：异步操作期间始终展示进度条或 loading 状态

### 4.2.5 ToolRegistry 插件化

Agent 与具体工具域通过 `ToolRegistry` 解耦：

```rust
ToolRegistry
├── ToolDomain("office")    → routes: {"officecli" → "executor.office"}
├── ToolDomain("file")      → routes: {"read_file" → "executor.file_read", ...}
├── ToolDomain("pdf")       → routes: {"pdf" → "executor.pdf"}
├── SignalTool("ask_user")  → 进程内处理 (AskUserWaiter)
└── SignalTool("think")     → 进程内处理 (纯记录)
```

未来扩展只需注册新的 ToolDomain，无需修改 Agent 核心循环：
- 代码工具域：`ToolDomain("code")` → 代码分析/生成/运行
- 数据工具域：`ToolDomain("data")` → 数据库查询/ETL
- 浏览器工具域：`ToolDomain("browser")` → 网页操作/截图

### 4.3 工具定义

VibeOffice 有 7 个工具，其中 5 个通过 Tauri invoke 执行，2 个为信号工具（无外部执行）：

```mermaid
flowchart LR
    LLM["LLM 决定调用"] --> TC{"工具类型"}

    TC -->|office| OFF["exec_officecli\n文档操作核心"]
    TC -->|pdf| PDF["exec_pdf\nPDF 操作"]
    TC -->|file_read| FR["read_file\n读取 CSV/JSON/文本"]
    TC -->|file_write| FW["write_file\n保存中间数据"]
    TC -->|file_edit| FE["edit_file\n搜索替换"]
    TC -->|ask_user| ASK["⚠ 信号工具\n暂停循环，等待用户回复"]
    TC -->|think| THINK["📝 信号工具\n规划/思考，不执行操作"]

    OFF --> CLI["officecli 子进程\ncreate / view / get / set\nadd / remove / query / batch\nvalidate / load_skill / help"]
    PDF --> PDFCMD["lopdf + pdf-extract\ninfo / extract_text / edit_text\nreorder / delete_pages / merge\nsplit / add_watermark"]
```

#### ask_user — 需求确认工具

**问题**：LLM 遇到模糊需求（如"做个PPT"）时，直接开始执行，结果可能不是用户想要的。

**方案**：新增 `ask_user` 工具，当需求不明确时 LLM 调用它，Agent 循环暂停，UI 显示提问界面，用户回复后循环继续。

- **参数**：`question`（问题文本）、`options`（可选选项列表，最多4个）
- **执行方式**：不调用外部命令，而是发出 `ask_user` 事件给 UI，通过 Promise + Resolver 等待用户回复
- **触发场景**：文档类型不明确、风格偏好不明、内容范围模糊、关键参数缺失
- **高优先中断（Interrupt）**：若用户在 ask_user 等待期间发送新消息，handler 调用 `AskUserWaiter::interrupt()` 强制取消当前等待，Agent 循环收到 `INTERRUPT_SENTINEL` 后中止当前 turn，让新消息正常处理。避免死锁。

#### think — 规划工具

- **参数**：`thought`（思考内容）、`nextAction`（计划执行的下一步操作摘要）
- **执行方式**：纯内部记录，返回确认消息，不执行任何操作
- **用途**：复杂任务前的结构规划、错误分析、进度检查

### 4.4 错误自愈机制

借鉴 OfficeCli 的设计哲学：**错误不是终点，是下一步的提示**。

```mermaid
flowchart TB
    Call["Agent 调用工具"] --> Exec["执行 officecli"]
    Exec -->|成功| OK["结果加入消息历史"]
    Exec -->|失败| ErrParse["解析错误 JSON"]
    ErrParse -->|有 suggestion| SugMsg["构造带建议的错误消息\n'错误: ... 建议: Valid range 1-8'"]
    ErrParse -->|无 suggestion| RawMsg["返回原始错误"]
    SugMsg --> Feed["反馈给 LLM"]
    RawMsg --> Feed
    Feed --> Retry["LLM 自动修正参数，重新调用"]
    OK --> Next["继续或结束"]
```

### 4.5 上下文管理 — 5 步递增预处理管线

类似 Claude 的分级上下文管理，严重程度递增，预算驱动提前退出：

```
用户消息到达 → run_pipeline(messages) → PipelineResult
     │
     ├── Step 1: applyToolResultBudget  [总是执行]
     │   按 tool_name + action 截断每条工具输出 (4k-12k)
     │   → 总字符 ≤ 60k? → 结束
     │
     ├── Step 2: snipCompact  [> 80k 时触发]
     │   裁剪大 JSON 块 (>600字符 → summary marker)
     │   裁剪代码栅栏 (``` → "[snip: N行代码]")
     │   裁剪重复行 (≥6 行相似 → "[snip: N行重复]")
     │   → 总字符 ≤ 60k? → 结束
     │
     ├── Step 3: microCompact  [> 70k 时触发]
     │   保留最近 10 条工具输出原样
     │   更早的 → head(500) + tail(300)
     │   → 总字符 ≤ 60k? → 结束
     │
     ├── Step 4: contextCollapse  [消息 > 40 条时标记]
     │   标记 needs_llm_collapse → 调用方异步 LLM 压缩
     │   LLM 摘要为 [决策]/[操作]/[状态]/[偏好]/[注意]
     │   摘要存入 Conversation.compressed_summary
     │   LLM 失败 → 规则回退（提取用户请求+工具调用+错误）
     │
     └── Step 5: autoCompact  [消息 > 50 条时触发]
         保留所有 System 消息 + 最近 20 条
         被丢弃消息的语义已在 Step 4 的 compressed_summary 中保留
```

| 步骤 | 触发条件 | 策略 | 成本 |
|------|---------|------|------|
| applyToolResultBudget | 总是 | 按 tool+action 截断 (4k-12k) | 零 |
| snipCompact | > 80k chars | 裁剪大 JSON/代码/重复行 | 零 |
| microCompact | > 70k chars | 旧工具输出 head+tail | 零 |
| contextCollapse | > 40 条消息 | LLM 摘要 (~300-600 tokens) | 低 |
| autoCompact | > 50 条消息 | 硬截断，保留最近 20 条 | 零 |

**关键设计**：
- **预算驱动**：每步后检查 `estimate_total_chars ≤ TARGET_BUDGET(60k)`
- **Step 4 异步分离**：管线本体同步执行，LLM 调用通过 flag 由调用方异步执行
- **PipelineResult 可观测**：返回 `initial_chars / final_chars / steps_applied`
- **compressed_summary 增量更新**：新摘要融合已有摘要，不丢失历史上下文

### 4.6 驻留模式自动管理

OfficeCli 的驻留模式（open/close）可大幅提升连续操作性能（10-50 倍），但让 LLM 手动管理容易遗漏 close。Agent 循环自动管理驻留状态：

| 场景 | 自动行为 |
|------|---------|
| 操作文件 A 时 | 如当前驻留文件不是 A，先 close 旧文件，再 open A |
| create 成功后 | 自动记录为驻留文件（CLI 层 create 后文件已打开） |
| 显式 close 时 | 清除驻留状态 |
| Agent 循环结束 | 自动 close 驻留文件 |
| Agent 被中止 | 中止前尝试 close 驻留文件 |

### 4.7 进度追踪

Agent 循环每完成一轮工具调用，发出进度事件：

```
{ type: 'progress', step: 3, total: 15, description: 'add deck.pptx, think 思考规划' }
```

总步数根据检测到的技能动态估算（如 pptx = 15步，pitch-deck = 25步，morph-ppt-3d = 40步）。

---

## 5. 技能系统

### 5.1 六层架构

OfficeCli 内置了丰富的专业技能（9 个 SKILL.md + 50+ PPT 设计风格）。VibeOffice 通过**分层动态加载**避免 system prompt 过大：

```mermaid
flowchart TB
    subgraph always ["第 1 层：始终加载 (~800 token)"]
        Base["角色设定 + 基础命令 + 路径语法 + 错误处理\n+ batch 工作流 + ask_user 规则"]
    end

    subgraph onDemand ["第 2 层：场景技能 (按需 ~2000-4000 token)"]
        PPT["officecli-pptx"]
        Pitch["officecli-pitch-deck"]
        Morph["officecli-morph-ppt"]
        Excel["officecli-xlsx"]
        FinModel["officecli-financial-model"]
        Dashboard["officecli-data-dashboard"]
        Word["officecli-docx"]
        Academic["officecli-academic-paper"]
    end

    subgraph style ["第 3 层：PPT 风格库 (50+ 设计风格)"]
        Dark["dark-- (20 种)"]
        Light["light-- (11 种)"]
        Warm["warm-- (10 种)"]
        Vivid["vivid-- (5 种)"]
        BW["bw-- (4 种)"]
        Mixed["mixed-- (4 种)"]
    end

    subgraph rules ["第 4 层：设计规范 (嵌入技能)"]
        TypoRules["排版：标题≥36pt / 正文≥18pt / 2种字体"]
        ColorRules["配色：主色60% + 辅色 + 强调色"]
        VisualRules["视觉：每页非文字元素 / 对比度 / 边界"]
    end

    subgraph excel ["第 5 层：Excel 能力模式"]
        Formula["公式模式：SUM/VLOOKUP/SUMIF..."]
        Chart["图表指南：趋势→line / 比较→bar / 占比→pie"]
        Pivot["数据透视表模式"]
    end

    subgraph template ["第 6 层：文档模板"]
        PPTTpl["PPT：季度报告 / 产品介绍 / 培训课件 / 路演"]
        WordTpl["Word：会议纪要 / 项目报告 / 商业提案 / 周报"]
    end

    Base --> onDemand
    onDemand --> style
    style --> rules
    rules --> excel
    excel --> template
```

### 5.2 意图检测与技能路由

```mermaid
flowchart LR
    Msg["用户消息"] --> Detect["关键词匹配\n（优先匹配具体技能）"]
    Detect -->|PPT/幻灯片/deck| R1["pptx"]
    Detect -->|融资/路演/pitch| R2["pitch-deck"]
    Detect -->|动画/morph| R3["morph-ppt"]
    Detect -->|3D/模型/GLB| R4["morph-ppt-3d"]
    Detect -->|Excel/表格/xlsx| R5["xlsx"]
    Detect -->|财务/预测/模型| R6["financial-model"]
    Detect -->|仪表盘/dashboard| R7["data-dashboard"]
    Detect -->|Word/文档/报告| R8["docx"]
    Detect -->|论文/academic| R9["academic-paper"]
    Detect -->|表单/form/SDT| R10["word-form"]

    R1 --> Load["officecli load_skill <name>"]
    R2 --> Load
    R3 --> Load
    R4 --> Load
    R5 --> Load
    R6 --> Load
    R7 --> Load
    R8 --> Load
    R9 --> Load
    R10 --> Load
    Load --> Inject["技能内容注入 Agent 上下文\n（作为 system 消息插入）"]
```

**检测优先级**：具体技能（pitch-deck / morph-ppt / financial-model 等）优先匹配，基础技能（pptx / xlsx / docx）最后匹配，避免误路由。

### 5.3 PPT 风格匹配表

| 用户描述 | 推荐风格 |
|---------|---------|
| 科技/AI/SaaS | dark--cyber-future, light--isometric-clean, mixed--chromatic-aberration |
| 投资/融资 | dark--investor-pitch, dark--premium-navy |
| 商务/报告 | light--minimal-corporate, dark--premium-navy |
| 品牌/营销 | warm--brand-refresh, vivid--playful-marketing |
| 教育/培训 | light--training-interactive, warm--playful-organic |
| 极简/专业 | bw--mono-line, bw--swiss-system |
| 奢华/高端 | dark--luxury-minimal, dark--premium-navy |
| 自然/环保 | warm--earth-organic, light--spring-launch |
| 演讲/发布会 | dark--spotlight-stage, dark--liquid-flow |
| 科幻/太空 | dark--space-odyssey, dark--cosmic-neon |

### 5.4 Excel 能力速查

**公式模式**：

| 需求 | 公式 |
|------|------|
| 汇总 | =SUM(range) |
| 条件汇总 | =SUMIF / SUMIFS |
| 查找匹配 | =VLOOKUP / INDEX+MATCH |
| 去重 | =UNIQUE(range) |
| 排名 | =RANK.EQ |
| 同比/环比 | =(current-prev)/prev |
| 条件计数 | =COUNTIF / COUNTIFS |

**图表选择**：

| 数据特征 | 推荐图表 |
|---------|---------|
| 类别比较 | column / bar |
| 时间趋势 | line |
| 占比分布 | pie / doughnut |
| 散点关系 | scatter |
| 多维对比 | radar |
| 累积排序 | pareto |

### 5.5 文档模板

**PPT 模板**：

| 类型 | 幻灯片结构 |
|------|-----------|
| 季度报告 | 封面 → 关键指标 → 业绩分析 → 趋势图 → 下季度计划 → 总结 |
| 产品介绍 | 封面 → 痛点 → 解决方案 → 产品特性 → 客户案例 → CTA |
| 培训课件 | 封面 → 大纲 → 知识点(N页) → 练习 → 总结 → Q&A |
| 融资路演 | 封面 → 问题 → 市场 → 产品 → 商业模式 → 团队 → 财务 → Ask |

**Word 模板**：

| 类型 | 文档结构 |
|------|---------|
| 会议纪要 | 标题 → 参会人 → 议题列表 → 决议 → 待办事项 |
| 项目报告 | 封面 → 摘要 → 背景 → 进展 → 风险 → 下一步 |
| 商业提案 | 封面 → 问题分析 → 方案概述 → 实施计划 → 预算 → 团队 |
| 周报 | 本周完成 → 下周计划 → 风险与阻塞 → 数据指标 |

---

## 6. 项目结构

```
vibeoffice/                            # 项目根目录（Cargo workspace）
├── Cargo.toml                         # workspace root
├── crates/
│   ├── vibe-protocol/                 # 共享协议 crate
│   │   ├── src/
│   │   │   ├── lib.rs                 # 导出所有协议类型
│   │   │   ├── rpc.rs                 # JSON-RPC 2.0 (id: UUID String, 请求/响应/通知)
│   │   │   ├── agent.rs               # Agent 方法常量
│   │   │   ├── executor.rs            # 执行器方法常量
│   │   │   ├── preview.rs             # 预览方法常量
│   │   │   └── domain.rs              # 共享领域值对象 (Message, ToolCall, ElementInfo)
│   │   └── tests/
│   │       └── rpc_tests.rs
│   │
│   ├── vibe-ipc/                      # IPC 传输层 crate
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── transport.rs           # Unix Socket 读写
│   │   │   ├── server.rs              # IPC 服务端（子进程用）
│   │   │   └── client.rs              # IPC 客户端（网关用，5s 超时 + Circuit Breaker）
│   │   └── tests/
│   │       └── ipc_integration.rs
│   │
│   ├── vibe-agent/                    # Agent 进程 (独立二进制, 域无关)
│   │   └── src/
│   │       ├── main.rs                # 进程入口 (accept IPC)
│   │       ├── domain/                # Conversation Aggregate, Events
│   │       ├── application/           # handler (chat/reply/stop + AskUserWaiter)
│   │       ├── infrastructure/        # llm_client (reqwest SSE)
│   │       └── services/
│   │           ├── agent_loop.rs      # 核心循环 (LLM → tool exec → context mgmt)
│   │           ├── tool_defs.rs       # 工具定义 + build_system_prompt
│   │           ├── tool_registry.rs   # ToolDomain 插件注册 + 路由解析
│   │           └── context_manager.rs # microCompact + trim + truncate + op_log
│   │
│   ├── vibe-executor/                 # 执行器进程 (独立二进制)
│   │   ├── src/
│   │   │   ├── main.rs               # 进程入口
│   │   │   ├── lib.rs
│   │   │   ├── domain/               # DocumentSession Aggregate
│   │   │   ├── application/           # execute_handler
│   │   │   └── infrastructure/        # cli_pool, file_ops
│   │   └── tests/
│   │       └── handler_test.rs
│   │
│   └── vibe-preview/                  # 预览渲染进程 (独立二进制)
│       └── src/
│           ├── main.rs                # 进程入口
│           ├── domain/                # PreviewSession Aggregate
│           ├── application/           # render/edit handler
│           └── infrastructure/
│               ├── officecli_renderer.rs
│               ├── html_parser.rs     # HTML 解析 + data-path 注入
│               ├── cache.rs           # CacheManager (文件缓存通道)
│               └── file_watcher.rs    # 文件变更监听
│
├── src-tauri/                         # Tauri 网关（主进程）
│   ├── src/
│   │   ├── main.rs                    # Tauri 入口
│   │   ├── lib.rs                     # Fallback 直接命令 + read_preview_cache + 模板命令
│   │   ├── gateway.rs                 # ProcessManager (路由 + 熔断 + 重启 + 通知转发)
│   │   └── session_store.rs           # SQLite 会话持久化
│   └── resources/
│       └── templates/                 # 文档模板定义 (10 个 JSON 模板 + index.json)
│           ├── index.json             # 模板索引（id/name/keywords/doc_type）
│           ├── pptx-quarterly-report.json
│           ├── pptx-product-intro.json
│           ├── pptx-training.json
│           ├── pptx-pitch-deck.json
│           ├── docx-meeting-notes.json
│           ├── docx-project-report.json
│           ├── docx-proposal.json
│           ├── docx-weekly-report.json
│           ├── xlsx-budget.json
│           └── xlsx-data-dashboard.json
│
├── src/                               # React 前端（纯展示层，无业务逻辑）
│   ├── App.tsx                        # 入口组件，初始化 IPC 事件监听
│   ├── main.tsx
│   ├── lib/
│   │   ├── ipc.ts                     # Tauri IPC 统一封装 (agentAPI / previewAPI / event listeners)
│   │   ├── types.ts                   # 前端类型 (Session, UIMessage, AppConfig)
│   │   └── utils.ts
│   ├── stores/
│   │   └── app-store.ts              # Zustand 状态管理 (含 initAgentEventListener)
│   └── components/
│       ├── chat/                      # ChatArea, MessageBubble, ChatInput, TemplatePicker
│       ├── preview/                   # InteractivePreview, DocCanvas, ElementOverlay, InlineEditor, AIFormatDialog, PreviewPanel
│       ├── sidebar/                   # Sidebar
│       └── settings/                  # SettingsPanel
│
├── docs/
│   ├── DESIGN.md                      # 本技术方案文档（唯一权威文档）
│   └── REFACTOR_PLAN.md               # 多进程架构详细设计参考
├── index.html
├── vite.config.ts
├── package.json
└── README.md
```

> **注意**：`src/worker/` 和 `src/agent/` 目录（旧 Web Worker 架构）已在 v0.5.0 中删除。
> Agent 逻辑已迁移至 `crates/vibe-agent/`，工具执行迁移至 `crates/vibe-executor/`。

---

## 7. 开发与构建

### 7.1 环境要求

| 依赖 | 最低版本 | 安装方式 |
|------|---------|---------|
| Node.js | 18+ | [nodejs.org](https://nodejs.org) |
| Rust | 1.77+ | `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \| sh` |
| officecli | 最新 | `curl -fsSL https://d.officecli.ai/install.sh \| bash` |

### 7.2 开发命令

所有命令在项目根目录 `vibeoffice/` 下执行：

```bash
# 安装依赖
npm install

# 仅前端开发（浏览器 http://localhost:5173，无文件/Office 能力）
npm run dev

# 桌面应用开发（含 Rust 后端，热重载，首次需编译 Rust 约 3-5 分钟）
npm run tauri:dev

# 构建生产安装包
npm run tauri:build
# macOS 产物: src-tauri/target/release/bundle/dmg/VibeOffice_*.dmg
# Windows 产物: src-tauri/target/release/bundle/msi/VibeOffice_*.msi
```

### 7.3 构建流程

```mermaid
flowchart LR
    subgraph frontend ["前端构建"]
        TSC["tsc 类型检查"] --> ViteBuild["vite build"]
        ViteBuild --> Dist["dist/ (HTML+JS+CSS)"]
    end

    subgraph backend ["Rust 构建"]
        Cargo["cargo build --release"] --> Binary["Tauri 二进制"]
    end

    Dist --> Bundle["Tauri 打包"]
    Binary --> Bundle
    Bundle --> DMG["macOS .dmg"]
    Bundle --> MSI["Windows .msi"]
    Bundle --> AppImage["Linux .AppImage"]
```

---

## 8. UI 设计

### 8.1 整体布局

```
┌──────────────────────────────────────────────────────┐
│  VibeOffice                               ⚙  ─ □ ✕ │
├───────────┬──────────────────────────────────────────┤
│           │                                          │
│  + 新任务  │  🤖 你好！我是 VibeOffice               │
│           │  我可以帮你创建和编辑 Office 文档：       │
│  历史记录  │  · "做一个季度报告 PPT"                  │
│  ────────  │  · "帮我看看这个 Excel 的数据"           │
│  季度报告  │  · "提取这个 PDF 的文本内容"             │
│  销售数据  │                                          │
│  会议纪要  │  ──────────────────────────────          │
│           │                                          │
│           │  👤 做一个PPT                             │
│           │                                          │
│           │  🤖 让我先确认一下您的需求：              │
│           │  ┌───────────────────────────┐           │
│           │  │ ❓ 您需要什么类型的PPT？   │           │
│           │  │ [商务汇报] [产品介绍]      │           │
│           │  │ [培训课件] [融资路演]      │           │
│           │  │ ┌─────────────────┐ [发送] │           │
│           │  │ │输入回复...       │       │           │
│           │  │ └─────────────────┘       │           │
│           │  └───────────────────────────┘           │
│           │                                          │
│           │  👤 商务汇报，深色风格                     │
│           │                                          │
│           │  🤖 好的，我来创建...                     │
│           │  ┌───────────────────────────┐           │
│           │  │ ✅ 完成 5 项操作           │ ▸ 展开    │
│           │  └───────────────────────────┘           │
│           │                                          │
│           ├──────────────────────────────────────────┤
│           │  💬 输入消息...                  📎  ➤   │
│  ⚙ 设置   │                                          │
└───────────┴──────────────────────────────────────────┘
```

### 8.2 消息类型与组件

| 类型 | 渲染组件 | 说明 |
|------|---------|------|
| 用户消息 | 用户气泡 | 右侧，白色文字 |
| AI 文字回复 | 助手气泡 | 左侧，markdown 渲染（代码高亮、表格、列表） |
| AI 思考中 | ThinkingDots | 三个动画圆点 + "思考中..." |
| 工具调用聚合 | ActionSummary | 一行摘要（"完成 5 项操作"），可展开查看详情 |
| 需求确认提问 | QuestionBubble | 问题文本 + 选项按钮 + 输入框 |
| 流式输出光标 | streaming-cursor | 闪烁光标动画 |

### 8.3 ActionSummary — 工具调用聚合

**问题**：每次 `load_skill`、`think`、每个 `add`/`set` 都单独展示 ToolStatusBar，信息过载。

**方案**：将同一条消息中的所有工具调用聚合为一个 ActionSummary：

- **静默工具**（不单独展示）：think、load_skill、open、close、refresh
- **可见操作**（聚合展示）：create、add、set、remove、batch 等
- **显示效果**：一行摘要 + 状态图标，可展开查看每个操作的详情

```
执行中状态：  ⏳ 批量操作 deck.pptx (5步) 等 7 项 (3/7)
完成状态：    ✅ 完成 7 项操作
失败状态：    ⚠ 完成 5 项，2 项失败
```

### 8.4 QuestionBubble — 需求确认

当 LLM 调用 `ask_user` 时，在最新一条助手消息底部渲染 QuestionBubble：

```
┌─────────────────────────────────────────┐
│ ❓ 您需要什么类型的文档？                │
│                                         │
│ [Word报告] [Excel表格] [PPT演示]        │
│                                         │
│ ┌───────────────────────────┐  [发送]   │
│ │ 输入回复...                │          │
│ └───────────────────────────┘          │
└─────────────────────────────────────────┘
```

- 用户点击选项或输入文字后，通过 `sendReply()` → Tauri invoke("agent_reply") → 网关 IPC → Agent 进程恢复循环
- 同时将用户回复作为新消息追加到会话中

---

## 9. Token 优化策略

Office 场景容易产生大量 token（文档内容冗长），需要主动控制：

### 9.1 Agent 循环内置优化（5步管线）

| 步骤 | 做法 | 触发条件 | 节省 |
|------|------|---------|------|
| applyToolResultBudget | 按 tool+action 截断 | 总是执行 | 防止单条过长 |
| snipCompact | 裁剪大 JSON/代码/重复行 | > 80k chars | ~30-50% |
| microCompact | 旧工具输出 head+tail | > 70k chars | ~60-70% |
| contextCollapse | LLM 摘要旧对话 | > 40 条消息 | ~50-80% |
| autoCompact | 硬截断保留最近 20 条 | > 50 条消息 | 持续控制 |
| 文档操作记录 | 维护最近 30 条操作摘要 | 有文档操作时 | 防止丢失上下文 |
| 语义记忆召回 | 按话题相关性注入记忆 | 每次 chat | 精准注入 |

### 9.2 工具结果截断阈值

| 工具/操作 | 最大字符数 | 说明 |
|----------|-----------|------|
| office view outline | 12000 | 大纲信息重要，保留较多 |
| office view html | 10000 | HTML 模式用 truncateHtml 保留结构 |
| office get/query | 10000 | 结构化查询结果 |
| office help/load_skill | 12000 | 技能指南需完整 |
| office validate | 10000 | 验证结果 |
| office 其他操作 | 4000 | 创建/修改等结果通常较短 |
| file_read | 12000 | 数据文件需完整 |
| 其他工具 | 8000 | 通用截断 |

### 9.3 System Prompt 优化

| 策略 | 做法 | 效果 |
|------|------|------|
| 动态技能加载 | 基础 prompt ~800 token，技能按需注入 | 避免始终加载 50+ 风格 |
| batch 工作流引导 | 强制 create + batch 两步完成 | 减少多轮 add 调用的 token 开销 |
| ask_user 规则 | 明确列出需确认的场景 | 避免无效执行浪费 token |

### 9.4 资源限制与内存管理

| 资源 | 限制 | 淘汰策略 | 约等于 |
|------|------|---------|--------|
| 长期记忆 | 200 条知识条目 | `confidence × √use_count × time_decay` 评分淘汰 | 40-200 次会话的精华 |
| 会话消息 | 50 条 Message 触发裁切 | 5步管线（budget→snip→micro→collapse→autocompact） | ~10 轮对话 |
| 活跃会话 | 50 个并行 Conversation | 30分钟无活动自动淘汰，超限按空闲时间淘汰 | 50 个打开的聊天窗口 |
| 消息保留 | 裁切后保留最近 20 条 | autoCompact 保留最近 N 条非 System 消息 | ~4 轮完整上下文 |
| Summary | 随 Conversation 淘汰释放 | 注入时按 section 相关性过滤 | 不占额外持久存储 |

关键公式：

```
长期记忆评分 = (confidence × √use_count × time_decay) + keyword_overlap × 2.0
time_decay   = max(e^(-age × ln2 / 259200), 0.1)     # 半衰期 3 天，地板 0.1
```

```
Summary section 评分 = keyword_overlap + category_boost + position_recency
category_boost: [状态]+[注意] = +0.3, 其他 = 0
position_recency: 0 ~ 0.05×N (越靠后越近期)
```

注：

- 一轮对话（含 2 次工具调用）≈ 5 条 Message（User→Assistant(tool)→Tool→Tool→Assistant）
- 一次 Dream 通常提取 0~5 条记忆
- 会话淘汰不影响长期记忆（记忆在 `agent_memories.json` 独立持久化）

---

## 10. MVP 范围与路线图

### MVP — 已完成

- [x] Tauri 桌面窗口 + React 聊天 UI
- [x] 多进程架构（5 个进程：前端/网关/Agent/执行器/预览）
- [x] Cargo Workspace + DDD 领域边界
- [x] IPC 通信（Unix Socket + JSON-RPC 2.0，UUID v4 请求 ID）
- [x] IPC 超时 + 熔断器（5s 超时，Circuit Breaker Closed/Open/HalfOpen）
- [x] 子进程生命周期管理（spawn + 健康检查 + 自动重启 + stdin EOF 殉死）
- [x] 大对象缓存通道（HTML 写文件，IPC 只传 cache_key）
- [x] OpenAI-compatible LLM 调用（reqwest SSE，Rust 端）
- [x] 7 个工具 (office / pdf / file_read / file_write / file_edit / ask_user / think)
- [x] Fallback 直接命令 (exec_officecli / exec_pdf / read_file / write_file / edit_file)
- [x] 网关通知转发（子进程 IPC notify → gateway → Tauri emit → 前端事件驱动）
- [x] 前端 IPC 事件驱动（initAgentEventListener + agentAPI）
- [x] System Prompt (batch 工作流 + ask_user 规则 + PPT 设计规范 + 风格索引)
- [x] 流式 markdown 渲染
- [x] 侧边栏 + 设置面板（默认小米 Mimo）
- [x] PDF 操作支持（lopdf + pdf-extract：提取文本、原文替换、页面重排/删除/合并/拆分、水印）
- [x] 动态技能加载 (officecli load_skill + 意图检测)
- [x] 旧 Web Worker 架构完全移除（src/worker/ + src/agent/ 已删除）
- [x] 前端预览面板组件（InteractivePreview / DocCanvas / InlineEditor / AIFormatDialog / ElementOverlay + preview-store）
- [x] morphdom 增量 DOM patch（DocCanvas 已实现）
- [x] 多 crate workspace 完整编译通过
- [x] 会话持久化（SQLite SessionStore + 前端双写同步）
- [x] UI 术语改造（"新对话" → "新任务" 完成）

### MVP — 最近完成（v0.6.0 → v0.7.0）

- [x] 预览进程完整渲染链路（OfficeCLI render → HTML 解析 → 缓存 → total_pages 检测 → file watcher 自动刷新 → 前端 preview_open/page 返回 RenderResult）
- [x] 文档模板系统（10 个模板定义 JSON + template_list/template_load/template_match 命令 + 前端 TemplatePicker 组件）
- [x] Agent 工具执行闭环（IPC request-response 替代占位符，30s 超时）
- [x] 上下文管理四件套（microCompact / trim_messages / truncate_tool_output / extract_operation_log）
- [x] ask_user 挂起/恢复（AskUserWaiter + oneshot channel，用户回复真正传回 Agent 循环）
- [x] 动态 System Prompt（build_system_prompt 组合 base + domain_contexts + skill + template + op_log）
- [x] ToolRegistry 插件化（ToolDomain + SignalTool 注册，Agent 与工具域解耦）
- [x] think 工具（规划/推理，纯进程内记录）

### v0.8.x — 记忆系统 & 上下文管线（最近完成）

- [x] 跨会话长期记忆（MemoryStore + Dream 双路提炼 + JSON 持久化）
- [x] LLM-assisted Dream（~300-500 tokens 深度经验提炼，规则 fallback）
- [x] 语义记忆召回（keyword_overlap + Jaccard 去重）
- [x] 时间衰减（指数衰减半衰期 3 天，地板 0.1）
- [x] 6 步上下文管线（normalize→budget→snip→micro→collapse→autocompact）
- [x] 消息归一化（修复孤儿 Tool 消息、合并连续同角色消息）
- [x] LLM-assisted 上下文压缩（contextCollapse 异步 LLM 摘要）
- [x] Compressed Summary 智能召回（按 section 相关性 + 位置衰减过滤）
- [x] 显式记忆管理（manage_memory 信号工具 + agent.manage_memory IPC）
- [x] 用户规则（add_rule 创建高置信度 Preference，自动排序靠前）
- [x] 会话空闲淘汰（30分钟无活动自动释放，硬上限 50 个活跃会话）
- [x] Karpathy 约束（Token budget / 观察先于修改 / 连续错误限制）
- [x] 创世模式 + 心流模式（状态机引擎 + LLM 预飞 + 规则 fallback）
- [x] 常驻模式选择器（下拉 + 斜杠命令 /genesis /flow /normal）

### v0.9.0 — 健壮性加固（当前）

- [x] ask_user 高优先中断（`AskUserWaiter::interrupt()` + `INTERRUPT_SENTINEL`）
- [x] 记忆合并（`consolidate_memories_if_due`：每 5 次 dream 触发 LLM 审查，语义重复→merge，冲突→以近为准，宽泛→delete）
- [x] 僵尸进程防护（`stdin(Stdio::piped())` + `wait_for_parent_death()` 所有子进程 stdin EOF 自动退出）

### Phase 2

- 更多 Provider（Anthropic 原生、Gemini）
- 文件拖拽上传
- 用户自定义模板/风格收藏
- 深色/浅色主题切换
- 快捷键
- 导出对话
- 记忆导出/导入 & 跨设备同步
- batch 事务回滚快照（`$TMPDIR` 下 `.bak` 文件，连续错误触发 rollback）

---

## 附录 A：Tauri Rust 命令清单

### Fallback 直接命令（子进程不可用时降级使用）

| 命令 | 参数 | 返回 | 说明 |
|------|------|------|------|
| `exec_officecli` | `args: Vec<String>` | `Result<String, String>` | 子进程调用 officecli，返回 stdout |
| `read_file` | `path: String, max_lines: Option<usize>` | `Result<String, String>` | 读取文件，默认限 200 行 |
| `write_file` | `path: String, content: String` | `Result<(), String>` | 写入文件，自动创建目录 |
| `edit_file` | `path: String, search: String, replace: String` | `Result<String, String>` | 搜索替换（首次匹配） |
| `exec_pdf` | `action: String, file: String, params: Value` | `Result<String, String>` | PDF 操作 |
| `read_preview_cache` | `cache_key: String` | `Result<String, String>` | 读取预览缓存 HTML（带路径遍历保护） |

### 模板命令

| 命令 | 参数 | 返回 | 说明 |
|------|------|------|------|
| `template_list` | 无 | JSON string (TemplateIndex) | 返回所有模板索引 |
| `template_load` | `template_id: String` | JSON string (模板详情) | 加载指定模板的完整定义 |
| `template_match` | `query: String` | JSON string (Vec<TemplateMeta>) | 关键词匹配，返回最多 3 个候选模板 |

### 多进程网关命令（通过 IPC 路由到子进程）

| 命令 | 目标进程 | 说明 |
|------|---------|------|
| `agent_chat` | Agent | 发起对话（session_id + message） |
| `agent_stop` | Agent | 中止当前生成 |
| `agent_reply` | Agent | 回复 ask_user 提问 |
| `preview_open` | Preview | 打开文件预览 |
| `preview_close` | Preview | 关闭预览 |
| `preview_page` | Preview | 翻页 |
| `preview_edit` | Preview → Executor | 编辑元素（预览计算命令→执行器执行） |
| `preview_ai_format` | Preview → Executor | AI 格式调整 |
| `preview_select` | Preview | 选中元素，返回属性 |
| `preview_refresh` | Preview | 刷新预览 |

## 附录 B：IPC 通信协议（JSON-RPC 2.0 over Unix Socket）

### 请求格式

```json
{ "jsonrpc": "2.0", "id": "uuid-v4", "method": "agent.chat", "params": { ... } }
```

- `id: Option<String>` — UUID v4，None 表示通知（不需要回复）
- `method` — 进程名.方法名（如 `agent.chat`、`executor.office`）
- 每条消息用换行符分隔（newline-delimited JSON）

### Agent 进程方法

| 方法 | 参数 | 说明 |
|------|------|------|
| `agent.chat` | `{ session_id, message }` | 发起对话 |
| `agent.stop` | `{}` | 中止当前生成 |
| `agent.user_reply` | `{ req_id, reply }` | 用户回复 ask_user |

### 执行器进程方法

| 方法 | 参数 | 说明 |
|------|------|------|
| `executor.office` | `{ args: Vec<String> }` | OfficeCLI 命令 |
| `executor.file_read` | `{ path, max_lines }` | 读取文件 |
| `executor.file_write` | `{ path, content }` | 写入文件 |
| `executor.pdf` | `{ action, file, params }` | PDF 操作 |

### 预览进程方法

| 方法 | 参数 | 返回 | 说明 |
|------|------|------|------|
| `preview.render` | `{ file, page }` | `{ cache_key, elements, page, total_pages }` | 渲染页面（HTML 写缓存） |
| `preview.select_element` | `{ path }` | `{ properties }` | 选中元素 |
| `preview.compute_edit` | `{ path, new_value }` | `Vec<Vec<String>>` | 计算编辑命令 |
| `preview.compute_format` | `{ path, properties }` | `Vec<Vec<String>>` | 计算格式命令 |

### 生命周期方法

| 方法 | 说明 |
|------|------|
| `lifecycle.ping` | 健康检查（5s 超时，失败触发熔断+重启） |
| `lifecycle.shutdown` | 优雅关闭 |

### 前端事件（Gateway → 前端 Tauri emit）

| 事件名 | payload | 说明 |
|--------|---------|------|
| `agent:stream_text` | `{ content }` | 流式文字 |
| `agent:tool_start` | `{ toolName, args }` | 工具调用开始 |
| `agent:tool_result` | `{ toolName, output, success }` | 工具调用结果 |
| `agent:done` | `{}` | 回复完成 |
| `agent:error` | `{ message }` | 错误 |
| `agent:ask_user` | `{ reqId, question, options }` | 需求确认 |
| `agent:progress` | `{ step, total, description }` | 进度 |
| `preview:rendered` | `{ page, cacheKey, elements, totalPages }` | 渲染完成（含 cacheKey） |
| `preview:element_props` | `{ path, props }` | 元素属性 |
| `preview:format_applied` | `{ commands, success }` | 格式应用结果 |

## 附录 C：CLI 参数映射

`tool-executors.ts` 将 LLM 工具参数映射为 officecli 命令行参数：

| 工具参数 | CLI 参数 | 说明 |
|---------|---------|------|
| `action` | 位置参数1 | 操作类型（如 create、add、set） |
| `file` | 位置参数2 | 文件路径 |
| `path` | 位置参数3（get/set/remove/add 等） | 元素路径 |
| `view_mode` | 位置参数3（view） | 视图模式 |
| `query_selector` | 位置参数3（query） | CSS 选择器 |
| `element_type` | `--type` | 元素类型 |
| `depth` | `--depth` | 展开深度 |
| `props.*` | `--prop key=value`（add/set/remove） | 属性键值对 |
| `commands` | `--commands`（batch） | JSON 命令数组（自动转换 action→command, title→text） |
| `json` | `--json` | JSON 输出 |
| `force` | `--force` | 强制执行 |
| `after/before/index` | `--after/--before/--index` | 位置控制 |
| `xpath/xmlAction/xmlContent` | `--xpath/--action/--xml`（raw-set） | XML 操作 |
| `markName` | `--name`（mark） | 书签名称 |

**batch 命令字段转换**：

| LLM 字段 | CLI 字段 | 说明 |
|----------|---------|------|
| `action` | `command` | 命令类型（默认 add） |
| `title` | `text` | 文本内容 |
| `path`, `type`, `props` 等 | 不变 | 直接传递 |

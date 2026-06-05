# VibeOffice v0.9.0 — 跨 AI 协作的架构改进

> 用 Gemini 做架构 review，ChatGPT 做战略判断，Claude 做实现。一次三方 AI 协作实践。

---

## 背景

VibeOffice 是一个 Rust 多进程 + React 前端的 AI Office 助手，v0.8.x 实现了完整的记忆系统、6 步上下文管线和创作模式。

这轮迭代的起因是一份来自 Gemini 的架构 review。

---

## Gemini 的三个隐患

### 1. ask_user 死锁

**问题**：Agent 通过 `oneshot::recv()` 等待用户回复 QuestionBubble。如果用户不点选项而是直接发了一条新消息（"算了，帮我写个请假条"），Agent 卡在 recv 上，新消息无法处理 → 会话僵死。

**方案**：`AskUserWaiter::interrupt()` — handler 收到新 chat 消息时，先检查 pending ask_user → 有则发送 `INTERRUPT_SENTINEL` 哨兵值 → Agent loop 收到后优雅中止当前 turn。

### 2. 记忆"精神分裂"

**问题**：长期使用后，记忆库积累上百条语义相似但用词不同的偏好（"深色科技风" vs "暗黑赛博风"）。Jaccard 0.7 硬阈值无法识别，导致互相矛盾的偏好同时注入 System Prompt，LLM 生成时逻辑混乱。

**方案**：`consolidate_memories_if_due()` — 每 5 次 dream 触发 LLM 审查全部记忆：

- 语义重复 → 合并为一条（保留更精确表述）
- 互相矛盾 → 以最近使用的为准
- 过于宽泛 → 删除

### 3. 僵尸进程

**问题**：网关进程被强杀（活动监视器/任务管理器）后，它拉起的 vibe-agent、vibe-executor、vibe-preview 进程检测不到父进程死亡，残留在系统中。

**方案**：stdin pipe 绑定 + `wait_for_parent_death()` — 网关 spawn 子进程时 `.stdin(Stdio::piped())`，子进程通过 `tokio::select!` 监听 stdin EOF，网关死亡 → stdin 关闭 → 子进程自动退出。

---

## ChatGPT 的战略洞察

> "如果只能保留一个东西，不是 Memory、Dream、Genesis、Flow，而是 **Office 能力** — 模板库、技能库、风格库、最佳实践。
>
> 因为未来 Agent、Memory、ToolRegistry 大家都差不多。但**怎么生成一个能直接汇报的 PPT、怎么生成一个靠谱财务模型、怎么生成一个领导满意的周报**，这才是领域壁垒。"

这个判断直接影响了项目的投入方向：Agent 基础设施够用即可，主要精力投向 Office 领域能力深化。

---

## DDD 的务实反思

> "DDD 是工具，不是宗教。不要为了分层而分层。"

- `vibe-agent`（复杂）保留完整四层 — 有 Conversation、Memory、Tool 等丰富领域概念
- `vibe-executor` / `vibe-preview`（中等）三层就够 — 不强求"每个 crate 结构一致"
- 原则：如果某层只有一个转发 struct，不新增该层

---

## 改动统计

| 维度 | 数据 |
|------|------|
| 涉及文件 | 8 个代码文件 + 3 个文档 |
| 编译结果 | 0 warnings |
| 新增代码 | ~200 行 Rust |
| 实现耗时 | ~30 分钟 |
| AI 参与 | Gemini (review) + ChatGPT (战略) + Claude (实现) |

---

## 关键代码

**ask_user 中断**（`agent_loop.rs`）：

```rust
pub async fn interrupt(&self) -> bool {
    let mut guard = self.pending.lock().await;
    if let Some((_, tx)) = guard.take() {
        let _ = tx.send(INTERRUPT_SENTINEL.to_string());
        return true;
    }
    false
}
```

**僵尸进程防护**（三个子进程 `main.rs`）：

```rust
async fn wait_for_parent_death() {
    let mut stdin = tokio::io::stdin();
    let mut buf = [0u8; 1];
    let _ = stdin.read(&mut buf).await; // EOF = parent gone
}

tokio::select! {
    result = handler.run(transport) => { result?; }
    _ = wait_for_parent_death() => {
        info!("Parent process died (stdin EOF), shutting down");
    }
}
```

**记忆合并**（`dream.rs`）：

```rust
pub async fn consolidate_memories_if_due(memory: &mut MemoryStore, llm: &LLMClient) {
    let count = CONSOLIDATE_COUNTER.fetch_add(1, Relaxed);
    if count % 5 != 0 || memory.memories.len() < 20 { return; }
    // LLM 审查 → merge/delete actions → 批量执行
}
```

---

## 收获

1. **跨 AI 协作有效** — 不同模型擅长不同层面（Gemini 找问题、ChatGPT 看方向、Claude 写代码）
2. **架构 review 的价值** — 三个隐患都是"当前能工作，但规模化后必翻车"的类型
3. **战略比战术重要** — "Agent 基础设施趋同，领域能力才是壁垒" 这个判断价值 > 全部代码改动
4. **务实 > 教条** — DDD 四层不是每个模块都需要，按复杂度分级才合理

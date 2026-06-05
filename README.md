# VibeOffice

AI 驱动的 Office 文档助手。通过自然语言对话，创建、查看、美化和修改 Word / Excel / PowerPoint / PDF 文档。

基于 [Tauri](https://tauri.app) 桌面应用：Rust 多进程后端 + React 前端。

## 特性

**文档操作**

- PPT 创建与设计 — 多风格、布局与批量生成
- Excel 数据分析 — 公式、图表、数据表
- Word 报告 — 结构化文档与样式
- PDF — 提取文本、编辑、重排/合并/拆分、水印

**Agent 能力**

- 多进程架构 — Agent / Executor / Preview 隔离，网关统一调度
- 跨会话记忆 — Dream 提炼 + 语义召回
- 创世 / 心流模式 — 引导式与续写式创作
- 6 步上下文管线 — 长对话压缩与工具结果预算
- Karpathy 约束 — Token 预算、观察先于修改、连续失败熔断
- `ask_user` 人机确认 — 全局提问条，支持多轮
- 工具步骤摘要 — officecli / pdf 操作可读化展示
- 完成文件可点击 — 聊天步骤内一键打开预览

## 架构

```
┌─── 前端 (Tauri WebView) ──────────────────────┐
│  React Chat / Preview / Settings              │
└───────┬───────────────────────────────────────┘
        │ Tauri Commands + Events
┌───────▼───── 网关 (vibe-gateway) ─────────────┐
│  子进程管理 / IPC 代理 / 通知转发              │
└──┬────────────────┬───────────────────┬───────┘
   │                │                   │
┌──▼──────┐  ┌──────▼──────┐  ┌────────▼───────┐
│ Agent   │  │  Executor   │  │   Preview      │
│ LLM循环 │  │ OfficeCLI   │  │  HTML 渲染     │
│ 记忆/约束│  │ 文件 / PDF  │  │  元素选择/编辑 │
└─────────┘  └─────────────┘  └────────────────┘
```

| crate | 职责 |
|-------|------|
| `vibe-agent` | LLM 对话、工具编排、记忆、模式 |
| `vibe-executor` | OfficeCLI、读写文件、PDF |
| `vibe-preview` | 文档 HTML 预览与交互 |
| `vibe-gateway` (src-tauri) | 进程生命周期、IPC 路由 |
| `vibe-protocol` / `vibe-ipc` | 共享类型与 Unix socket JSON-RPC |

详细设计见 [`docs/DESIGN.md`](docs/DESIGN.md)、[`docs/REFACTOR_PLAN.md`](docs/REFACTOR_PLAN.md)。

## 环境要求

- **Node.js** >= 18
- **Rust** >= 1.77（`rustup` 安装后执行 `source "$HOME/.cargo/env"`）
- **[OfficeCLI](https://github.com/iOfficeAI/OfficeCLI)** — 文档操作引擎（**不包含在本仓库**，需单独安装，见下）

## OfficeCLI 安装

本仓库**不上传** OfficeCLI 二进制（约 30MB+，且分平台）。请从官方仓库获取：

- 项目主页：<https://github.com/iOfficeAI/OfficeCLI>
- 发布页：<https://github.com/iOfficeAI/OfficeCLI/releases>

### 方式一：官方一键安装（推荐）

```bash
# macOS / Linux
curl -fsSL https://raw.githubusercontent.com/iOfficeAI/OfficeCLI/main/install.sh | bash

# Windows (PowerShell)
irm https://raw.githubusercontent.com/iOfficeAI/OfficeCLI/main/install.ps1 | iex
```

确保 `officecli` 在 `PATH` 中：`officecli --version`

### 方式二：下载到 `src-tauri/bin/`（开发 / 打包资源）

```bash
bash scripts/download-officecli.sh
```

或手动从 [Releases](https://github.com/iOfficeAI/OfficeCLI/releases) 下载对应平台文件到 [`src-tauri/bin/`](src-tauri/bin/README.md)。

macOS 开发时建议签名（避免 Gatekeeper 拦截）：

```bash
npm run sign:officecli
# 或指定证书
VIBE_CODESIGN_IDENTITY="Apple Development: you@example.com (TEAMID)" npm run sign:officecli
```

应用启动时会按以下顺序解析 OfficeCLI：`设置路径` → `src-tauri/bin/` → 应用数据目录解压副本 → 系统 `PATH`。

## 快速开始

```bash
git clone <your-repo-url> vibeoffice
cd vibeoffice

npm install

# 安装 OfficeCLI（若尚未安装）
curl -fsSL https://raw.githubusercontent.com/iOfficeAI/OfficeCLI/main/install.sh | bash
# 或: bash scripts/download-officecli.sh && npm run sign:officecli

# 启动桌面开发模式（编译子进程 + 启动 Tauri）
npm run tauri:dev
```

首次使用请在应用**设置**中配置 LLM API Key。

## 开发

```bash
npm run dev              # 仅 Vite 前端（无 Agent）
npm run build:crates     # 编译 agent / executor / preview (debug)
npm run tauri:dev        # 上者 + 签名 officecli + Tauri
npm run sign             # 签名子进程二进制 (macOS)
npm run test:cli         # OfficeCLI 集成测试（需本地配置 CLI 路径）
```

### 子进程

| 二进制 | 用途 |
|--------|------|
| `vibe-agent` | LLM、工具、记忆 |
| `vibe-executor` | OfficeCLI、文件、PDF |
| `vibe-preview` | 文档预览 |

产物位于 `target/debug/` 或 `target/release/`。若报 `Process agent not started`，先执行 `npm run build:crates`。

修改 `crates/` 后需重新编译子进程；修改 `src-tauri/` 会触发热重载。`src-tauri/bin/` 与 `binaries/` 已加入 [`.taurignore`](src-tauri/.taurignore)，避免 codesign 触发无限重启。

## 构建发布

```bash
npm run tauri:build
```

流程：`build:crates:release` → `stage:crates` → `tauri build`。  
发布前请确保 `src-tauri/bin/` 中有所需平台的 OfficeCLI（或依赖用户系统 PATH）。

## 配置

设置面板（侧边栏齿轮）或环境变量：

| 配置项 | 说明 | 默认 |
|--------|------|------|
| LLM Base URL | API 端点 | 见设置 |
| LLM Model | 模型名 | 见设置 |
| API Key | 密钥 | — |
| OfficeCLI Path | 可选，覆盖自动检测 | `officecli` |

```bash
export VIBE_LLM_BASE_URL=https://your-api/v1
export VIBE_LLM_API_KEY=your-key
export VIBE_LLM_MODEL=your-model
export VIBE_DATA_DIR=/path/to/data    # Agent 记忆目录
export VIBE_CODESIGN_IDENTITY="..."   # macOS 开发签名（可选）
export VIBE_SKIP_CODESIGN=1           # CI 跳过签名
```

## 项目结构

```
vibeoffice/
├── src/                 # React 前端
├── src-tauri/           # Tauri 网关 + 资源
│   ├── bin/             # OfficeCLI 占位（README + 本地下载，不提交二进制）
│   └── binaries/        # 打包用子进程 sidecar（本地构建）
├── crates/              # Rust workspace 子进程
├── scripts/             # build / codesign / download-officecli
├── docs/                # 设计文档
└── tests/cli/           # CLI 测试脚本
```

## 参考

- [OfficeCLI](https://github.com/iOfficeAI/OfficeCLI) — 文档操作 CLI（Apache-2.0）
- [Tauri](https://tauri.app) — 跨平台桌面框架

## License

MIT

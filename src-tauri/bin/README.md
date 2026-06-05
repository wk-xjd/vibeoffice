# OfficeCLI 二进制（不随仓库分发）

VibeOffice 依赖 [OfficeCLI](https://github.com/iOfficeAI/OfficeCLI) 操作 Word / Excel / PowerPoint。

本目录**不包含**预置二进制（体积大、平台相关）。请任选一种方式安装：

## 方式一：一键安装（推荐）

```bash
# macOS / Linux
curl -fsSL https://raw.githubusercontent.com/iOfficeAI/OfficeCLI/main/install.sh | bash

# Windows (PowerShell)
irm https://raw.githubusercontent.com/iOfficeAI/OfficeCLI/main/install.ps1 | iex
```

安装后确认：`officecli --version`

## 方式二：下载到本目录（开发打包用）

从 [GitHub Releases](https://github.com/iOfficeAI/OfficeCLI/releases) 下载对应平台文件，放入此目录：

| 平台 | 文件名 |
|------|--------|
| macOS Apple Silicon | `officecli-mac-arm64` |
| macOS Intel | `officecli-mac-x64` |
| Linux x64 | `officecli-linux-x64` |
| Linux ARM64 | `officecli-linux-arm64` |
| Windows x64 | `officecli-win-x64.exe` |
| Windows ARM64 | `officecli-win-arm64.exe` |

或使用项目脚本（macOS / Linux）：

```bash
bash scripts/download-officecli.sh
```

macOS 开发签名（可选）：

```bash
npm run sign:officecli
```

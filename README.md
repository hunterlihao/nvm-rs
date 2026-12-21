# nvm-rs

> 用 Rust 重写的 Windows Node.js 版本管理器 —— 命令行 + 图形界面，便携单目录，不依赖 Node 本身。

- **一个目录装完**：`nvm-rs.exe`（命令行）、`nvm-rs-gui.exe`（图形界面）、`.bin\node.exe` 与 `.bin\proxy.exe`（命令入口包装），解压即用
- **两种接管方式**：`shim`（命令入口包装，切换版本立刻生效）与 `link`（把 Node 目录链接到固定路径，兼容认死路径的工具）
- **可进可退**：`on` / `off` 暂停与恢复接管，`detach` 一次性把 PATH 和环境变量还原干净，之后直接删目录就能卸载
- **自带诊断**：`doctor` 检查并修复常见问题，支持 `--json`

## 组成

| 程序 | 作用 |
|---|---|
| `nvm-rs.exe` | 命令行主体：安装/切换/列出/别名/缓存/配置/诊断 |
| `nvm-rs-gui.exe` | 图形界面（Tauri v2 + Vue 3 + Element Plus） |
| `.bin\node.exe` | `node` 的命令入口包装（shim 模式用） |
| `.bin\proxy.exe` | `npm` / `npx` / `pnpm` 等全局命令的入口包装 |

## 命令

```
install    安装一个或多个 Node.js 版本（不带参数装最新稳定版）
uninstall  卸载一个或多个版本
use        切换默认版本，或切换运行模式（use shim / use link）
pin        把版本写入项目文件（默认 .nvmrc）
list       列出已安装、可下载或已缓存的版本
alias      管理版本别名
default    显示当前默认版本
env        显示环境信息
cache      管理下载缓存
config     查看和修改配置
on / off   启用 / 暂停 Node 版本管理
detach     彻底解除对系统的接管（移除 PATH 与环境变量）
doctor     检查并修复常见问题（--autofix / --list / --json）
reshim     重建命令入口
upgrade    检查 nvm-rs 自身的更新
gui        打开图形界面
```

版本写法支持 `lts`、`latest`、`last` 以及具体版本号（如 `20`、`v20.11.1`）。

## 快速开始

下载 [Releases](../../releases) 里的便携包，解压后：

```powershell
.\nvm-rs.exe install lts        # 装一个 LTS
.\nvm-rs.exe use lts            # 设为默认（shim 模式，立刻生效）
.\nvm-rs.exe list                # 看已装版本
.\nvm-rs.exe doctor              # 有异常就跑一下这个
```

图形界面：双击 `nvm-rs-gui.exe`，或 `nvm-rs.exe gui`。

**不再需要时**：`nvm-rs.exe off` 临时暂停；`nvm-rs.exe detach` 彻底解除接管，然后删掉目录即可，不留痕迹。

## 技术栈

| 层 | 选型 |
|---|---|
| CLI | Rust + `clap`，工作区拆成 `crates/cli`、`crates/core`、`crates/shared`、`crates/shim-node`、`crates/shim-proxy` |
| GUI | Tauri v2 + Vue 3 + TypeScript + Element Plus |
| 系统集成 | `windows-sys`（注册表、环境变量、链接、信任校验）、`winreg` |
| 网络 / 解包 | `ureq`、`zip`、`sevenz-rust2` |

## 从源码构建

需要 Node 18+、Rust stable、[Tauri 前置依赖](https://tauri.app/start/prerequisites/)：

```powershell
npm install
pwsh -File scripts\package-portable.ps1
```

脚本会：构建前端 → 编译 4 个二进制 → 组装 `dist-portable\`（含 `.bin\`）→ 打出 `nvm-rs-portable-<版本>-x64.zip`。

只跑 GUI 开发：

```powershell
npm run tauri dev
```

## 说明

- **会修改系统环境**：`use` / `on` 会写 PATH 与相关环境变量。改动都可通过 `off` / `detach` 撤销，建议先 `env` 看一眼当前状态。
- 切换版本后，**已经打开的终端需要新开一个**才会看到新的 `node`。
- 只在 Windows 10/11 x64 上验证过。
- 便携包里的 exe 未做代码签名，首次运行可能被 SmartScreen 拦一下：点「更多信息」→「仍要运行」。

## 许可

[MITNC-1.0](LICENSE)

# LanDrop

[![Build and package](https://github.com/xiaocheng121380/LanDrop/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/xiaocheng121380/LanDrop/actions/workflows/build.yml)
[![Latest release](https://img.shields.io/github/v/release/xiaocheng121380/LanDrop?display_name=tag&sort=semver&style=flat-square)](https://github.com/xiaocheng121380/LanDrop/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/xiaocheng121380/LanDrop/total?style=flat-square)](https://github.com/xiaocheng121380/LanDrop/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-0f766e?style=flat-square)](LICENSE)
[![Rust 1.93+](https://img.shields.io/badge/rust-1.93%2B-dea584?style=flat-square&logo=rust&logoColor=white)](rust-toolchain.toml)
[![Platform: Windows | Linux](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-2563eb?style=flat-square)](#平台使用说明)

**LanDrop 是一个轻量、跨平台的局域网文件共享工具。** 启动后默认共享当前目录，同一 Wi‑Fi 或局域网内的任何设备只要打开一个 HTTP 链接，就能用浏览器浏览、下载和上传文件；Windows 和 Linux 都带原生桌面窗口，不依赖 Electron、WebView2 或 WebKitGTK。

> 不用装客户端，不用注册账号，也不用先把文件传到云盘：在 Windows 或 Linux 电脑上打开 LanDrop，把窗口里显示的 `http://局域网IP:端口` 发给同一局域网内的手机、平板或另一台电脑，用浏览器打开即可。

<details>
<summary><b>English overview</b></summary>

LanDrop is a lightweight, cross-platform LAN file sharing app written in Rust. Launching it shares the current working directory over HTTP and opens a small native desktop window built with `egui`/`eframe` (no Electron or WebView runtime). Any device on the same local network can browse, download, upload (when enabled) and create folders from a responsive embedded web UI. It supports persistent shares, HTTP Range downloads, streaming multipart uploads, and a loopback + random-token protected admin page. Prebuilt packages are available for Windows x64 and Linux x86_64.

</details>

## 界面预览

| Windows 桌面版 | Ubuntu 22.04 桌面版（XWayland 实测） |
| :---: | :---: |
| ![LanDrop Windows 桌面窗口](docs/screenshots/desktop-windows.png) | ![LanDrop 在 Ubuntu 22.04 桌面实测](docs/screenshots/desktop-ubuntu.png) |

| 浏览器首页 | 目录浏览 | 本机管理页面 |
| :---: | :---: | :---: |
| ![首页](docs/screenshots/web-home.png) | ![目录浏览](docs/screenshots/web-browse.png) | ![管理页面](docs/screenshots/web-admin.png) |

## 快速开始

### 下载

最新版见 **[Releases](https://github.com/xiaocheng121380/LanDrop/releases/latest)**。当前 `v0.1.0` 提供：

| 平台 | 推荐下载 | 其他文件 |
| --- | --- | --- |
| Windows x64 | [LanDrop-0.1.0-windows-x64.zip](https://github.com/xiaocheng121380/LanDrop/releases/latest/download/LanDrop-0.1.0-windows-x64.zip)（桌面版 + 控制台版） | [独立 LanDrop.exe](https://github.com/xiaocheng121380/LanDrop/releases/latest/download/LanDrop-0.1.0-windows-x64.exe) |
| Debian / Ubuntu amd64 | [landrop_0.1.0_amd64.deb](https://github.com/xiaocheng121380/LanDrop/releases/latest/download/landrop_0.1.0_amd64.deb) | [landrop-0.1.0-linux-x86_64.tar.gz](https://github.com/xiaocheng121380/LanDrop/releases/latest/download/landrop-0.1.0-linux-x86_64.tar.gz)（便携版 + headless） |

各文件的大小与 SHA256 见对应 Release 说明。

### 30 秒演示：使用自带 demo 目录

仓库自带一个只包含演示文本的 [`demo/`](demo/README.md) 目录，不含个人文件。克隆后进入 `demo/` 启动任意 LanDrop 可执行文件（解压后的 `LanDrop.exe` 或 `landrop`），程序会按设计自动把当前目录 `demo/` 加入共享：

```bash
git clone https://github.com/xiaocheng121380/LanDrop.git
cd LanDrop/demo

# 然后在当前目录运行你下载/解压/安装的 LanDrop：
# Windows（PowerShell，把路径换成你的实际位置）：
#   & "C:\path\to\LanDrop.exe"
# Linux（已安装或解压后的便携版）：
#   landrop
```

1. 桌面窗口会出现，主地址类似 `http://192.168.x.x:23891`。
2. 在同一局域网的另一台设备用浏览器打开这个地址，进入 `share` 即可看到演示文件。
3. 想体验上传：在桌面窗口打开 `share` 的「允许上传」，回到浏览器拖入一个测试文件即可。

| 演示文件 | 用来体验什么 |
| --- | --- |
| [`welcome.md`](demo/welcome.md) | 下载后阅读的演示首页，包含建议体验顺序 |
| [`docs/使用说明.md`](demo/docs/使用说明.md) | 从找到地址到上传、停止服务的 5 步指南 |
| [`notes/传输小贴士.txt`](demo/notes/传输小贴士.txt) | 中文文件名浏览/下载与纯文本内容 |
| [`data/示例数据.csv`](demo/data/示例数据.csv) | 小型 CSV 文件，可用于下载或上传覆盖测试 |
| [`assets/landrop-mark.svg`](demo/assets/landrop-mark.svg) | SVG 图片下载示例 |

## 特性

- **打开即用**：每次启动自动把当前工作目录加入共享，默认只读；窗口里直接显示 `http://局域网IP:端口`。多网卡时优先真实 Wi‑Fi/有线网卡，Docker、虚拟机网桥只作为备用地址列出。
- **管理共享目录**：桌面窗口点「添加文件夹」调起系统文件夹选择框，也支持把文件夹拖进窗口；每个目录可单独开启「允许上传」，并可随时停止共享。
- **不依赖客户端的传输**：接收方只需要现代浏览器；支持文件夹导航、文件下载、拖拽上传、上传进度与取消、同名覆盖确认、新建文件夹。
- **可断点续传的下载**：下载接口支持 HTTP `Range`，大文件按流传输，不会整个读入内存。
- **跨平台且轻量**：Rust + `axum` + `egui`/`eframe`（OpenGL），单一可执行文件，网页界面内嵌在程序中，无 CDN、无外部静态文件；Linux 还提供不含 GUI 依赖的 `--headless` 构建方式。
- **合理的默认安全边界**：共享目录和上传权限由本机控制；网页管理功能只接受 loopback 来源并校验随机管理令牌；路径穿越和符号链接逃逸会被拦截。
- **自带演示内容**：`demo/` 目录、多张真实运行截图，以及分步体验说明，克隆后可立即验证。
- **可打包、可复现**：Windows 生成独立 `.exe` 和 zip；Linux 生成 `.deb` 与便携 tar.gz；GitHub Actions 自动测试并产出各平台包。

## 平台使用说明

### Windows

1. 从 [Releases](https://github.com/xiaocheng121380/LanDrop/releases/latest) 下载 `LanDrop-0.1.0-windows-x64.zip` 或独立 `.exe`；从源码构建则运行 `dist\LanDrop-0.1.0-windows-x64.exe`。zip 里附带更小的控制台版本 `LanDrop-cli.exe`，用于无窗口/服务器场景。
2. 首次运行时 Windows 防火墙可能询问是否允许网络访问，请只勾选**专用网络**。如果访问不了，可在「Windows Defender 防火墙 → 允许应用通过防火墙」里放行 LanDrop。
3. 窗口第一张卡片会显示可访问的局域网地址，例如 `http://192.168.1.23:23891`。把它发给同一局域网内的设备，用浏览器打开即可。
4. 点击「添加文件夹」选择要共享的目录，打开右侧的「允许上传」才会允许对方写入。关闭窗口即停止服务。

配置保存在 `%APPDATA%\LanDrop\config.json`。首次启动默认监听 `23891`，被占用时会自动选择空闲端口并把新端口记到配置里。仓库的 `demo/` 说明见上方的[30 秒演示](#30-秒演示使用自带-demo-目录)。

### Linux（Debian / Ubuntu）

从 [Releases](https://github.com/xiaocheng121380/LanDrop/releases/latest) 下载 `.deb` 安装，或从 [GitHub Actions](https://github.com/xiaocheng121380/LanDrop/actions) 的 `LanDrop-linux-deb` 制品下载：

```bash
sudo apt install ./landrop_0.1.0_amd64.deb
landrop
```

安装后应用菜单中会出现 **LanDrop**（`Network` / `FileTransfer` 分类）。工作流原生构建的 `.deb` 声明了 X11/Wayland/OpenGL 运行库依赖；Release 中附带的交叉构建版声明的是 X11/OpenGL 运行库依赖。

Release 附件的 Linux 套件（`landrop-0.1.0-linux-x86_64.tar.gz` 与 `landrop_0.1.0_amd64.deb`）是在 Windows 上用 Zig 交叉编译的 **X11/XWayland** 版本（glibc ≥ 2.28，未链接原生 Wayland 库），并通过 XWayland 在 **Ubuntu 22.04.5 的 GNOME 桌面实机**上启动验证：`.deb` 经 `apt-get install` 成功安装到 `/usr/bin/landrop`，桌面窗口与应用菜单入口正常，HTTP 服务在局域网地址可用，跨机器下载、Range 请求、上传和新建文件夹均通过。该版本仍使用 X11/XWayland 后端；推送到 GitHub 后，工作流会在 Ubuntu 22.04 上用默认特性重新构建包含原生 Wayland + X11 支持的版本并运行测试。

### Linux（其他发行版 / 便携运行）

解压 `landrop-0.1.0-linux-x86_64.tar.gz`：

```bash
tar -xzf landrop-0.1.0-linux-x86_64.tar.gz
cd landrop-0.1.0-linux-x86_64
./landrop                       # 直接运行
./landrop-headless --headless --no-open   # 可选：更小的纯服务端版本（不打开桌面窗口）
bash install.sh                 # 可选：安装到 ~/.local/bin 并添加应用菜单项
```

需要系统已有 X11 或 Wayland 桌面会话、OpenGL/EGL 运行库以及 `xdg-open`（后者用于打开浏览器/管理页面）。各发行版的包名通常为 `libgl1` / `libegl1`、`libxkbcommon0`、`libwayland-client0`、`libxkbcommon-x11-0`、`xdg-utils` 等。Fedora、Arch 等可直接使用这个 tar.gz 包。

### 无桌面环境（Windows 或 Linux 服务器）

```bash
landrop --headless --no-open --config ~/.config/landrop/config.json --port 23891
```

启动后终端会打印共享目录、所有局域网访问地址和带令牌的本机管理页面地址；按 `Ctrl+C` 停止。`--no-open` 用于不自动启动浏览器。Windows 的 GUI 版程序使用 `windows` 子系统、没有控制台输出，因此命令行/无窗口运行请改用 zip 中的 `LanDrop-cli.exe`（同一个程序，只是关闭了 `gui` 特性）：

```powershell
.\LanDrop-cli.exe --headless --no-open --port 23891
```

Linux 上 `landrop --headless --no-open` 可直接在终端打印日志。需要更小的服务端程序时，可关闭默认 GUI 特性：

```bash
cargo build --release --no-default-features --locked
```

## 浏览器里能做什么

- 首页列出当前共享目录及是否允许上传；点开卡片进入目录。
- 面包屑导航、返回、刷新；文件夹优先排序；显示大小和修改时间。
- 点击文件或右侧下载按钮下载；支持浏览器/下载工具发起的 `Range` 请求。
- 可写目录下，可点击「上传文件」，或把文件拖到页面上；可一次选择多个文件，显示整体和当前文件进度，可取消。
- 同名文件先弹出确认，确认后覆盖；同名文件夹不会被覆盖。
- 可写目录下可新建文件夹；上传不会创建子目录。
- 页面为单文件内嵌 HTML/CSS/JS，适配手机与桌面，无外部请求。

## 命令行

```text
LanDrop — 轻量的局域网文件共享工具

用法:
  landrop [选项]

选项:
  --headless           不打开桌面窗口，只在后台运行 HTTP 服务
  --no-open            与 --headless 一起使用时，不自动打开管理页面
  --port <PORT>        首选监听端口（默认 23891；被占用时自动改用随机端口）
  --config <PATH>      指定配置文件路径
  -h, --help           显示帮助
  -V, --version        显示版本号

环境变量:
  LANDROP_CONFIG       配置文件路径（可被 --config 覆盖）
```

不指定 `--headless` 时，带 GUI 的构建会打开桌面窗口，HTTP 服务与窗口同生命周期。Linux 上网络接口变化后，窗口内的地址每 3 秒刷新一次。

## 配置文件

- Windows：`%APPDATA%\LanDrop\config.json`
- Linux：`$XDG_CONFIG_HOME/landrop/config.json`，未设置时是 `~/.config/landrop/config.json`
- macOS：`~/Library/Application Support/LanDrop/config.json`（代码可编译，但不在当前打包目标内）
- 可用 `--config <PATH>` 或 `LANDROP_CONFIG` 覆盖。

```json
{
  "port": 23891,
  "shares": [
    {
      "id": "e6c1f55f",
      "name": "启动目录",
      "path": "D:\\work\\share",
      "writable": false
    }
  ]
}
```

每次启动都会执行「当前目录确保已共享」：如果启动时的当前目录不在列表中，会把它加入到最前面并保存；如果已在列表中则保留原有设置。之后在窗口或管理页面里停止共享，不会在本次运行中自动加回来（下次从该目录启动时会再次加入）。停止共享不会删除磁盘文件。

## 安全说明

LanDrop 的定位是**可信局域网内的便捷传输**，不是公网文件服务器：

- 访客访问 HTTP 共享页面**不需要密码**；同一网络内知道地址的人都可以浏览、下载已共享目录。
- 上传权限是每个目录独立的开关，**默认关闭**。开启后，同一局域网内任何访问者都可以上传、覆盖同名文件、新建文件夹（网页端没有删除或重命名共享文件的入口）。
- 数据通过明文 HTTP 传输，没有 TLS。请不要在公共 Wi‑Fi、不可信网络使用，也不要把端口映射到公网。
- 本机管理 API（添加/移除共享、修改上传开关）只接受来自 `127.0.0.1` / `::1` 的连接，并要求每次启动随机生成的 64 位十六进制令牌。令牌只出现在桌面程序生成的本机管理页面 URL 中；浏览器加载后会立即从地址栏移除，API 调用以 `X-LanDrop-Token` 请求头发送。
- 访客接口不会返回共享目录在宿主机上的真实路径；桌面窗口和本机管理页面会显示路径。
- 所有访客路径都按共享根目录校验；`..`、绝对路径、Windows 盘符/UNC 前缀、NUL 字节会被拒绝，解析符号链接后会再次确认仍位于共享目录内，逃逸链接会从列表隐藏并返回 403。
- 上传文件名只取末段，拒绝路径分隔符、控制字符、Windows 保留设备名和尾随点/空格；写入失败或中断时会清理未完成的文件。默认不覆盖已有文件，必须显式带 `overwrite=true` 且经页面确认。
- 响应带 `X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`、`Cache-Control: no-store` 和 CSP。页面中的所有文件名/路径均通过 DOM 文本节点渲染。

如果要在半可信网络使用，建议只在系统防火墙中允许指定私有网段访问端口，或者只在需要时开启上传。可选的访问 PIN、TLS、按目录账号等不在当前 MVP 内。

## 从源码构建

需要 Rust 1.92 及以上（仓库的 `rust-toolchain.toml` 固定为 1.93.0）。

```bash
cargo build --release --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --all -- --check
```

Windows 直接 `cargo build --release`。Linux 上原生编译需要桌面开发库（仅运行时使用 tar.gz 不需要这些开发包）：

```bash
# Debian / Ubuntu
sudo apt-get install -y build-essential pkg-config \
  libgl1-mesa-dev libegl1-mesa-dev \
  libx11-dev libxcursor-dev libxi-dev libxrandr-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev
```

默认特性是 `gui,wayland`（同时支持原生 Wayland 与 X11）。只想要 X11/XWayland 后端时可用 `cargo build --release --no-default-features --features gui`；纯服务端使用 `--no-default-features`。从 Windows 交叉编译 Linux 构建需要 `cargo-zigbuild`、Zig 和 Linux Rust target，并把 `wayland` 特性保持关闭；Release 中的 Linux 包就是这样生成的。

### 本地打包

Windows（PowerShell）：

```powershell
./scripts/package-windows.ps1
```

生成：

- `dist/LanDrop-0.1.0-windows-x64.exe`
- `dist/LanDrop-0.1.0-windows-x64.zip`（含 `LanDrop.exe`、`LanDrop-cli.exe`）

Linux：

```bash
cargo install cargo-deb --locked
bash scripts/package-linux.sh
```

生成：

- `dist/landrop_0.1.0_amd64.deb`（包名可能随后续版本/架构变化）
- `dist/landrop-0.1.0-linux-x86_64.tar.gz`（含桌面版、更小的 `landrop-headless`、`install.sh`、桌面入口与图标）

从 Windows 交叉编译时，可先执行默认特性关闭 `wayland` 的 `cargo zigbuild`，再用 `python scripts/package-linux-cross.py` 组装相同结构的 `.tar.gz` 和 `.deb`（该脚本只依赖 Python 3 标准库）。

### GitHub Actions 自动构建

[`.github/workflows/build.yml`](.github/workflows/build.yml) 在 push、PR 或手动触发时运行：

1. Ubuntu 任务：格式检查、Clippy（`-D warnings`）、全部测试。
2. Windows 任务：构建并上传 `LanDrop-windows-x64` 制品（zip）。
3. Ubuntu 任务：构建并上传 `LanDrop-linux-deb` 和 `LanDrop-linux-portable` 制品。

工作流不依赖特定仓库地址，fork 后可以直接使用；Release 附件由维护者在本地构建并上传。

## 设计取舍

| 方案 | 结论 |
| --- | --- |
| Tauri / WebView2 / WebKitGTK | 界面开发方便，但 Linux 需要 WebKitGTK 运行库，发行包依赖较重 |
| Electron | 体积和内存占用不满足「尽量轻量」 |
| `eframe`/`egui` + `axum` | 纯 Rust 原生窗口，二进制内嵌网页资源，无浏览器引擎运行时；选它 |
| 原生 Win32 API + 手写 Linux GUI | 依赖最少，但跨平台代码量和维护成本高 |

桌面窗口只负责管理；接收方页面是浏览器里的纯 HTML/CSS/JS，不加载框架或外网资源。字体方面，桌面窗口内嵌了 Noto Sans SC 的一个子集（约 2.4 MB，覆盖 GB2312 常用汉字和界面字符），避免 Linux 上缺中文字体；许可与版权见 [`assets/fonts/OFL.txt`](assets/fonts/OFL.txt)。

### 代码结构

```text
src/
  main.rs       CLI、tokio 运行时、端口回退、Ctrl+C 优雅退出
  lib.rs        可复用的库入口（便于集成测试）
  config.rs     配置持久化、共享目录管理、状态锁、局域网地址枚举
  web.rs        axum 路由：访客 API、下载/上传/新建目录、仅本机管理 API、路径校验
  gui.rs        egui/eframe 桌面窗口（文件夹选择、拖入文件夹、上传开关、复制/打开链接）
assets/
  index.html    内嵌的单文件响应式网页（无外部依赖）
  icons/        应用 SVG、PNG 与 Windows ICO 图标
  fonts/        Noto Sans SC 子集与 OFL 许可
demo/           可直接共享的演示目录（文本、CSV、SVG）
docs/
  screenshots/  桌面窗口与浏览器实机截图
  releases/     Release 说明正文
tests/http.rs   9 组端到端 HTTP 测试（真实路由 + 临时目录）
scripts/        Windows / Linux 打包脚本
.github/        CI 与跨平台构建工作流
CHANGELOG.md    版本变更记录
```

### 测试覆盖

- 单元测试：配置读写与端口持久化、启动目录去重、共享增删改校验、Range 解析、文件名清理、Content‑Disposition 编码、Windows/Unix 路径逃逸、临时文件隐藏，以及真实网卡优先于 Docker/虚拟机/WSL 网桥的多网卡排序。
- 集成测试：公开 API 不泄露路径/令牌；管理 API 要求本机与令牌；目录列表；下载与 206/416 响应；中文文件名；路径穿越和符号链接逃逸（Unix）；上传新建/冲突/覆盖/目录保护/中断清理；只读目录拒绝写入；新建文件夹；管理增删改及持久化；安全响应头。
- 手工/浏览器冒烟测试：已用无头 Edge 驱动管理员页面、添加共享、上传文件、新建文件夹、面包屑、浏览器后退和 390 px 移动布局，并检查无横向溢出、无控制台错误。
- GUI 冒烟测试：通过调试构建的 framebuffer 截图验证中文渲染、地址卡片、共享列表与整体布局；并在 Ubuntu 22.04.5 的真实 GNOME 桌面（XWayland）上启动，用 `xwd` 抓取实际窗口确认显示正常。
- Ubuntu 22.04.5 实机局域网验证：headless 服务与桌面版均监听在局域网地址，Windows 主机通过 `http://192.168.0.12:端口` 访问页面、下载文件并收到正确的 206 Range 响应；远程开启上传后，Windows 通过 multipart 上传成功。实机测试还发现并修复了多网卡排序问题：原先把 Docker 网桥 `172.17.0.1` 当作主地址，现在主地址为真实的 `192.168.0.12`，容器/虚拟机网桥降为备用地址。
- Ubuntu 安装包验证：`dpkg-deb --info/--contents` 与 `desktop-file-validate` 通过；`apt-get install` 成功安装 `landrop 0.1.0 amd64`。安装后的 `/usr/bin/landrop` 分别以真实桌面窗口和 `--headless` 模式启动，Windows 跨局域网完成了访问、下载、上传、新建文件夹与内容回读校验。

## 当前限制与后续方向

- 仅在 IPv4 的 `0.0.0.0` 上监听；不枚举 IPv6，也不做 mDNS/Bonjour 自动发现，需要把窗口里显示的地址发给对方（后续可加二维码或局域网发现）。
- 没有系统托盘/开机自启；Windows 和 Linux 都是关闭窗口即停止服务。后台运行请用 `--headless`。
- 网页端上传仅支持文件，不支持拖入整个目录保留层级，也没有文件删除、重命名、移动；手机浏览器可正常浏览/下载/上传，但未在真实手机上做设备测试。
- 不含公网穿透、中继、加密传输、访客认证/权限分组、传输历史与日志轮转。
- Linux 便携 tar.gz 依赖目标发行版已有较新的 glibc 和桌面 OpenGL 环境；较老的发行版建议在对应系统上重新编译。CI 的 Linux 制品在 Ubuntu 22.04 上构建；`.deb` 面向 Debian/Ubuntu 系列。
- Release 中的 Linux 制品是 X11/XWayland 后端，已在 Ubuntu 22.04 GNOME Wayland 会话中通过 XWayland 实测；默认特性中的原生 Wayland 后端已通过 Linux 目标编译检查，但本轮没有单独在原生 Wayland 上启动验证。
- 当前没有内置自动更新；更新请重新下载发行包。

## 更新日志

版本变更见 [CHANGELOG.md](CHANGELOG.md)，各版本的可下载附件见 [Releases](https://github.com/xiaocheng121380/LanDrop/releases)。

## 许可证

本项目代码以 [MIT License](LICENSE) 发布。内嵌的 Noto Sans SC 字体子集以 SIL Open Font License 1.1 发布，详见 [`assets/fonts/OFL.txt`](assets/fonts/OFL.txt)。

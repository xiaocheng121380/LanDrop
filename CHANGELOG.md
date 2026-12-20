# 更新日志

本项目遵循 [语义化版本](https://semver.org/lang/zh-CN/)，重要变更记录在此文件。

## [0.1.0] - 2026-12-20

首个公开版本。

### 新增

- 启动时自动共享当前工作目录（默认只读），添加共享目录持久化保存
- Windows / Linux 原生桌面窗口（`eframe`/`egui`，OpenGL），支持系统文件夹选择框与拖入文件夹
- 单文件内嵌的响应式浏览器界面：目录浏览、面包屑、下载、拖拽/多文件上传、进度与取消
- 下载支持 HTTP `Range` 断点续传；上传流式写盘并支持同名覆盖确认与失败清理
- 新建文件夹；每个共享目录独立的「允许上传」开关
- 仅限本机 loopback + 随机令牌访问的管理 API 与管理页面
- 安全加固：路径穿越/符号链接逃逸防护、Windows 保留设备名与 ADS 防护、安全响应头
- 多网卡主地址排序：优先真实物理网卡，Docker/虚拟机/WSL 网桥降为备用地址
- Windows x64 便携包与独立 `.exe`、Linux `.deb` 与便携 `.tar.gz`、Windows 下无 GUI 的控制台构建
- GitHub Actions：格式检查、Clippy、25 项测试，以及 Windows / Linux 打包
- `demo/` 演示目录、界面截图、详尽 README 与打包脚本

### 已知限制

- 仅支持 IPv4，不含 mDNS 自动发现、公网穿透、TLS、访客账号或按目录密码
- 网页端不提供删除/重命名/移动，上传仅支持文件
- 版次发布时预构建的 Linux 包为 X11/XWayland 后端（已在 Ubuntu 22.04.5 实机验证）；原生 Wayland 后端由默认特性构建并已通过编译检查

[0.1.0]: https://github.com/xiaocheng121380/LanDrop/releases/tag/v0.1.0

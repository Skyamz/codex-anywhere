**Linux 助手 0.4.0 验证记录**

环境为 robot 上的 Ubuntu 24.04.4 x86_64、X11、已有 OpenAI 图形客户端。跨设备使用 Tailscale。Windows 独立客户端版本为 1.1.0。Android 保持 1.5.5，本轮未修改其代码，也未进行手机端专项回归。

| 验证项目 | 结果 |
| --- | --- |
| Linux Rust 单元测试 | 10 项通过 |
| 模拟桌面与文本解析 | 9 项通过 |
| Windows 客户端本地测试 | 3 项通过 |
| Windows 到 Linux 核心联调 | 通过，75.81 秒 |
| Windows 到 Linux 队列联调 | 通过，39.81 秒 |
| Windows 实际界面配对 | 已显示 Tailscale 已连接 |
| 图形版二维码与复制链接 | 图形窗口生成，复制链接可完成配对 |
| 最小化与恢复 | 已实机验证 Iconic 与 Normal 状态 |
| 桌面快捷方式 | 已指向 0.4.0 |
| 原会话 | 已恢复，未修改原会话草稿 |

核心联调使用 Windows 客户端实际的直连网络代码，经过 Linux 的 /api、真实 AT-SPI 和 Codex 窗口。测试创建并使用独立对话，完成文字提交、识别指定回复、检测生成状态、运行中切到其他对话、切回和中断。队列测试验证当前任务停止后，排队消息投递一次，收到指定回复后队列清空。

测试期间修复了 Linux AT-SPI 接口调用、空段落中的嵌入对象占位符、CSS 提示文字混入草稿、编辑器不支持直接写入、Linux 侧栏分组结构、长对话扫描超时、后台扫描与写入争用，以及切换时旧正文的隔离。

Windows 测试 shell 配置了 HTTP_PROXY，早期 curl 测试因经过代理而超时。使用直连后确认 TCP 端口正常。Windows 客户端本身使用 WinHTTP 的 NO_PROXY。Ubuntu UFW 的实际读取结果为 inactive，不能把此次连接失败归结为 UFW。已按用户授权执行过限定 tailscale0 的 47321 允许规则。

Linux 可执行文件 SHA-256 为 ab5e8a34d263c5cf3d851e59b916db953f520e2c1c54b505b81c8f0520dd2efd，已在 Ubuntu 上核实。

完整功能范围和限制见同目录 README.md。图片及文件、模型、审批、目标、命令详情展开等 Windows 扩展尚未移植。本轮通过验证的是当前已实现的文字、运行过程与会话控制功能。Wayland、锁屏、多窗口和 Android 本轮专项回归未验证。后台读取长对话可能有数秒延迟。

Windows 联调测试位于 codex-anywhere-client/codex-anywhere-client-windows/src/linux_e2e.rs，通过显式忽略测试与 LINUX_PAIR 环境变量开启，默认测试不会操作真实 Codex。记录不包含配对密钥。

# Codex Anywhere Windows 客户端 1.1.0

本程序是独立的 Rust 桌面客户端。笔记本不需要安装 Codex。程序没有主机助手、UI Automation 或共享服务。

在主机助手选择「远程 → 局域网电脑共享」或「Tailscale 跨网共享（手机和电脑）」。在此客户端粘贴主机提供的完整链接并回车。链接包含控制密钥，请勿公开。异地连接需要 Windows 上名为 Tailscale 的活动虚拟网卡和对应的路由。

支持查看会话文本、表格、输入消息、回车发送、停止生成、最小化托盘和自动重连。若主机或手机有未处理的草稿，请先处理草稿。点击断开可清除本机连接。要撤销其他设备的访问，请在主机关闭共享。

使用 Rust Windows 工具链和 Windows SDK 的 rc.exe 或 GNU windres 构建。

```powershell
cargo test --release --locked
cargo build --release --locked
```

生成的程序位于 target/release/codex-anywhere-client.exe。

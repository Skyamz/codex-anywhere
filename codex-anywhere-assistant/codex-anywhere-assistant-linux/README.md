**Codex Anywhere Linux 主机助手 0.4.0**

这是已有图形版 Codex 的伴侣程序。已在 Ubuntu 24.04.4 x86_64、X11、OpenAI 图形客户端上测试。Rust 可执行程序内含 GTK 窗口与 AT-SPI 适配代码，运行时使用系统 Python。

直接双击程序或桌面的「Codex Anywhere 助手」。窗口右上角可以最小化。未登录 Codex 时助手仍会启动并显示等待状态。

运行依赖可在 Ubuntu 安装。

~~~sh
sudo apt install python3-gi gir1.2-gtk-3.0 gir1.2-atspi-2.0 libxtst6
~~~

在窗口中填写本机局域网或 Tailscale IPv4 地址，按需勾选双向切换，然后点击开始共享。手机扫描约 280 像素的二维码。Windows 客户端可使用「复制配对链接」。共享使用固定 TCP 47321，停止后配对立即失效。

如果系统防火墙正在启用，只向实际使用的网络放行端口。Tailscale 接口的规则如下。不要为此关闭系统防火墙。

~~~sh
sudo ufw allow in on tailscale0 to any port 47321 proto tcp
~~~

配对链接允许查看当前会话、发送、中断和排队。启用侧栏权限还允许切换并操作其他会话。只将链接交给可信设备。局域网 HTTP 仅用于可信网络，跨网使用 Tailscale。不要公开终端输出或配对文件。

支持的操作包括图形启动、扫码或链接连接、文字与可访问过程同步、文字草稿核对、发送、中断、文本排队、会话双向切换、侧栏运行标记，以及本地额度记录读取。Android 继续使用原有 Windows 通信协议，未改 Android 代码。

队列最多 8 条文字消息。停止当前回复后可继续投递已排队内容。提交结果不明确时会暂停队列并保留消息，避免自动重发。切换到其他会话会暂停原队列，切回后先取回核对。队列只保存在本次进程内，关闭程序后不保留。

X11 下，编辑器不支持直接写入时会核对窗口与焦点，临时使用文字剪贴板输入并恢复。剪贴板包含非文字内容时会拒绝此方式。没有验证 Wayland 上的写入、锁屏和多窗口操作。对话按进程及标题绑定，同名目标会被拒绝。请先展开侧栏和项目。

正文同步使用最近 250 个可访问的文字控件，并限制为 60000 字符，可能包含界面文字。HTTP 轮询直接返回缓存，桌面扫描在后台完成。界面繁忙或长对话时会有数秒延迟。发送、停止和切换优先处理，会中止正在进行的只读扫描。

额度取自当前会话唯一匹配的本地 token_count 记录。额度百分比与重置时间依赖最近记录，可能滞后。当前会话 Token 余量是估算值。缺少记录时不猜测。

Linux 当前不支持图片及文件上传下载、模型切换、目标、审批卡和命令详情展开等 Windows 扩展操作。手机上部分通用入口仍然可见，调用未支持操作会失败。此版本的验证范围是上面列出的文字与会话控制功能。

诊断与命令行启动方式如下。

~~~sh
./codex-anywhere-assistant-linux --version
./codex-anywhere-assistant-linux --probe --sidebar
./codex-anywhere-assistant-linux "$(tailscale ip -4)" --sidebar
~~~

--probe 仅执行一次只读探测。无参数为图形模式，--headless 为本机等待模式。指定私网地址才开启共享。--sidebar 明确开放其他会话的访问权限。

源码构建与测试如下。

~~~sh
cargo test --locked
python3 -m unittest test_controls
cargo build --release --locked
~~~

发布包中的可执行文件为 x86_64 Linux ELF，可直接运行，无需 Rust。源码构建则需要本机 Rust 工具链。

Android 专项测试使用现有 1.5.5，不修改客户端代码。测试顺序为 Tailscale 配对、读取记录、独立测试对话发送、回复、直接打断、侧栏切换、队列和恢复原会话。结果记录于 docs/linux-android-test-report.md。Windows 连续读取平均 413 ms、最大 1149 ms，不代表 Android 实测。侧栏运行标记仍待确认。

0.5.1 新增与 Android 兼容的 models/model/fast/level 接口。已在 Ubuntu 实测模型切换并恢复、快速模式开关及推理强度 2→3→2。真实档位数量由菜单描述读取，当前为 5。其余 Windows 扩展仍待实现，不能视为全部功能完成。

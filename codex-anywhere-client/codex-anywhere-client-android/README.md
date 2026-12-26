# Codex Anywhere Android 1.5.5

Android 使用统一主机协议连接 Windows 和 Linux 助手。macOS 助手仍为预留模块。当前 Windows 为 1.2.3，Linux 为 0.4.0 实验版。本轮不修改客户端代码或 APK。

Linux 已通过 Windows 客户端实机验证发送、回复、停止、切换及文本排队。Android 专项测试待完成。Linux 尚不支持图片、文件、模型、目标、审批和命令详情展开，手机显示通用入口不代表主机已实现。

点击发送时，若任务运行则自动中断并发送，长按发送为排队，方形按钮仅停止。同步操作未结束时可等待后发送，切换会话或修改内容会取消等待。Windows 侧栏授权后支持双向跟随；Linux 需要勾选双向切换或启动时加 --sidebar。

编译在工程根目录的 PowerShell 7 中执行。

~~~powershell
. ./env.ps1
& "$androidDir/build.ps1" -Tools $androidTools
& $adb devices -l
& $adb -s <设备序列号> install -r "$androidDir/build/$apkName"
~~~

安装过程会重启应用，应用数据采用覆盖安装保留。USB 调试仅供安装和测试，正常局域网或 Tailscale 使用不依赖 USB。主机重启共享后需重新扫码。

测试与主机限制参见工程根目录 README.md 及 Linux 模块 README.md。

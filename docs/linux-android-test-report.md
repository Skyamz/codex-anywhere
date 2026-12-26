# Android 到 Linux 专项测试

客户端预期版本 1.5.5，Linux 主机 0.4.0。本轮 Android 代码未修改。

README 已更新。首次设备检查未发现 ADB 设备，尚不能将 Windows 联调结果视为 Android 专项通过。等待恢复可操作的手机连接后执行配对、发送、回复、中断和切换测试。

已检测小米 13，ADB 序列号 1ff6164b，实装 1.5.5 / versionCode 15。应用可启动，配对页可通过 UIAutomator 读取。自动点击与输入被 MIUI 拒绝，报 INJECT_EVENTS 权限错误，等待开启 USB 调试（安全设置）后继续。未修改 Android 代码或 APK。

后续读取确认手机已配对 Linux，界面显示 Tailscale 已连接，主机地址 100.122.180.4，当前对话标题与 Ubuntu 一致，真实消息正文已显示。连接与记录读取通过。发送、中断、切换尚未验证，仍需允许自动输入或用户手动配合。

开启安全调试后的实机进展
- 已允许 ADB 自动点击与输入，Android 仍为 1.5.5，未修改 APK。
- 手机到 Linux 真实发送 Android Linux test，回复 ANDROID-LINUX-OK 已显示，输入框清空。
- 电脑切换到测试对话后手机自动跟随成功。
- 后续连续发送与手机侧栏切换间歇触发 Tailscale 连接重试，未通过稳定性验收。
- Linux 实际编辑器草稿可读，主机直接提交和停止测试通过，不能据此替代手机专项测试。
- 待继续定位主机请求耗时及手机跨网连接中断，侧栏切换和手机直接打断仍未通过。

重新扫码无法连接的后续定位
手机 Tailscale 页面显示 Connected 且路由存在时，ADB shell 访问 Linux TCP 47321 实际超时。通过 Tailscale 官方界面断开并重新连接后，手机到主机 HTTP 恢复响应，Android 应用自动恢复记录同步。没有重启 Linux 共享，没有修改 Android 代码。根因定位到手机 VPN 连接状态异常，未证明最初所有重试均由相同原因造成。

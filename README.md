# Codex Anywhere V1.2

## Linux 与 Android 联调

Linux 0.4.0 已在 Ubuntu 24.04 X11 上通过 Windows 客户端发送、回复、中断、运行中切换和队列测试。30 次连续读取通过。Android 1.5.5 继续使用统一协议，手机专项测试待完成。Linux 尚不支持图片、文件、模型及审批等 Windows 扩展，侧栏运行标记刷新及时性待验证。

[Linux 说明](codex-anywhere-assistant/codex-anywhere-assistant-linux/README.md) · [测试报告](docs/linux-0.4.0-test-report.md) · [继续测试记录](docs/linux-continued-test-report.md)

## 手机切换对话

使用 Windows 助手 1.2.3 和 Android 1.5.5。先在 Codex 展开左侧栏和需要的项目，在助手「远程」中开启 Android 手机共享或 Tailscale 跨网共享。在「共享范围」选「是」后扫码。持有该链接的所有设备都能读取侧栏会话标题，并能切换和操作其他对话。选「否」保留仅当前对话的授权。

手机点左上角侧栏按钮、顶部标题或「更多 → 切换对话」。可按标题搜索 Codex 已加载的会话。点击后电脑也会切换，手机沿用原配对并同步新的记录。重开列表可刷新。重名会话请在电脑上先改名。执行命令或回复时可直接切换，不会发送停止指令。切换前请处理问题、附件、草稿和待发消息。授权侧栏后电脑切换会话，手机自动跟随。旧队列暂停，切回后取回核对。仅共享当前对话时电脑切换会结束共享。手机侧栏显示运行状态，更多菜单中可查看额度和重置时间。

在 Windows 笔记本上运行 Codex 和助手，手机通过局域网或 Tailscale 连接。另一台 Windows 电脑可单独运行客户端。助手通过 Windows UI Automation 操作已打开的 Codex。

| 模块 | 版本 | 工程与说明 |
| --- | --- | --- |
| Linux 图形版主机助手 | 0.4.0 实验版 | [构建与启动](codex-anywhere-assistant/codex-anywhere-assistant-linux/README.md) |
| Windows 主机助手 | 1.2.3 | [codex-anywhere-assistant/codex-anywhere-assistant-windows](codex-anywhere-assistant/codex-anywhere-assistant-windows/README.md) |
| Windows 独立客户端 | 1.1.0 | [codex-anywhere-client/codex-anywhere-client-windows](codex-anywhere-client/codex-anywhere-client-windows/README.md) |
| Android 客户端 | 1.5.5（版本号 15） | [codex-anywhere-client/codex-anywhere-client-android](codex-anywhere-client/codex-anywhere-client-android/README.md) |

以下目录保留给后续平台，不参与本次打包。

- `codex-anywhere-assistant/` 下的 `codex-anywhere-assistant-mac`
- `codex-anywhere-client/` 下的 `codex-anywhere-client-ios`、`codex-anywhere-client-linux` 和 `codex-anywhere-client-mac`
- `codex-anywhere-relay/` 下的 `codex-anywhere-relay-linux` 和 `codex-anywhere-relay-windows`

## 1. 准备环境

在同一个 **PowerShell 7** 窗口中按顺序执行。只部署已有包时，执行本节后跳到第 5 节。在工程根目录运行下面的命令。若已在某个子模块的根目录中，可改用 `. ..\..\env.ps1` 初始化环境，当前工作目录保持不变。

- 本机便携工具链和 Cargo 离线依赖位于工程内的 `work/toolchains/`，仅本机使用，不随源码和发布包分发。环境脚本按自身目录定位工程。两个 Rust 模块各自使用 `target/`，Android 使用模块内的 `build/`。
- 其他电脑可使用已加入 PATH 的 Rust 和 Cargo。MSVC 构建需要 Visual Studio C++ 构建工具与 Windows SDK 的 rc.exe，GNU 构建需要 MinGW 和 windres。首次构建需要获取 Cargo 依赖，缓存齐全时可在两条 cargo 命令后加 `--offline`。
- Android 标准环境需要 JDK 17、SDK Platform 35、Build Tools 35.0.0 和 Platform Tools，并设置 `JAVA_HOME`、`ANDROID_HOME`。工程已包含 ZXing 3.5.3。

```powershell
$ErrorActionPreference = 'Stop'
. .\env.ps1
```

## 2. 测试和编译 Windows

两个 Rust 工程各有独立的 Cargo.lock。以下命令分别测试和构建，遇到错误就停止。默认跳过标记为 ignored 的交互测试。仅构建一个 Windows 模块时，可在该模块根目录初始化环境后运行 `cargo build --release --locked`。

```powershell
foreach ($dir in @($clientDir, $hostDir)) {
    $manifest = "$dir\Cargo.toml"
    cargo test --release --locked --manifest-path $manifest --target-dir "$dir\target"
    if ($LASTEXITCODE) { throw "测试失败 $dir" }
    cargo build --release --locked --manifest-path $manifest --target-dir "$dir\target"
    if ($LASTEXITCODE) { throw "编译失败 $dir" }
}
```

助手输出到 `$hostDir\target\release\codex-anywhere.exe`，独立客户端输出到 `$clientDir\target\release\codex-anywhere-client.exe`。诊断工具 codex-probe 不随客户端分发。

## 3. 编译并签名 Android APK

在 Android 模块根目录也可直接运行 `.\build.ps1`。

[build.ps1](codex-anywhere-client/codex-anywhere-client-android/build.ps1) 会编译、对齐、签名并验证 APK。默认使用 `$env:USERPROFILE\.android\anywhere-test.jks`。密钥不存在时会生成本地测试密钥。可用 `-KeyStore` 指定已有的兼容测试密钥路径。覆盖安装前请确认沿用原签名，勿将密钥提交或打包。此命令用于内部测试分发。

```powershell
& "$androidDir\build.ps1" -Tools $androidTools
Get-Item "$androidDir\build\$apkName"
```

## 4. 打包和校验

每次在 releases 下新建带时间戳的目录，保留正在使用的版本。ZIP 包含两个 EXE、APK、模块说明和 ZXing 许可。随包说明来自 `docs/使用说明.md`。SHA256.txt 与 ZIP 同级。

```powershell
$out = "$root\releases\v1.2.3-$(Get-Date -Format 'yyyyMMdd-HHmmss')"
New-Item -ItemType Directory -Path "$out\Windows","$out\Android" | Out-Null
Copy-Item "$hostDir\target\release\codex-anywhere.exe" "$out\Windows"
Copy-Item "$clientDir\target\release\codex-anywhere-client.exe" "$out\Windows"
Copy-Item "$hostDir\README.md" "$out\Windows\助手.md"
Copy-Item "$clientDir\README.md" "$out\Windows\客户端.md"
Copy-Item "$androidDir\build\$apkName","$androidDir\ZXing-LICENSE.txt" "$out\Android"
Copy-Item "$androidDir\README.md" "$out\Android\使用说明.md"
Copy-Item "$root\docs\使用说明.md" $out
$items = @("$out\Windows","$out\Android","$out\使用说明.md")
$zip = "$out\Codex-Anywhere-V1.2.3.zip"
Compress-Archive -LiteralPath $items -DestinationPath $zip
Get-ChildItem $out -Recurse -File | Where-Object Extension -in '.exe','.apk','.zip' |
    ForEach-Object { (Get-FileHash $_.FullName -Algorithm SHA256).Hash + '  ' + [IO.Path]::GetRelativePath($out, $_.FullName) } |
    Set-Content "$out\SHA256.txt" -Encoding utf8
Get-Content "$out\SHA256.txt"
Get-Item $zip
```

## 5. 部署

刚打包完成时沿用上面的 `$out`。**仅部署已有版本**时，选择实际解压目录，避免误用旧版。

```powershell
$out = (Resolve-Path -LiteralPath (Read-Host "输入含 Windows 和 Android 子目录的发布目录")).Path
```

### Windows 主机和独立客户端

更新前先确认待发消息已处理，撤销共享并从托盘退出旧助手。保留 Codex 打开，进入需要共享的对话。在主机上运行以下命令。希望启动后直接进入托盘时，在 Start-Process 末尾加 `-ArgumentList '--tray'`。

```powershell
Start-Process -FilePath "$out\Windows\codex-anywhere.exe"
```

另一台 Windows 电脑解压发布包后，进入解压目录运行以下命令。只用手机连接本机时可跳过。本机桌面已有的客户端快捷方式使用 `releases\v1.1\Windows` 下的独立客户端。创建带时间戳的包不会自动更新该快捷方式或覆盖已部署的程序。

```powershell
Start-Process -FilePath '.\Windows\codex-anywhere-client.exe'
```

### Android 覆盖安装

手机需 Android 8.0 或更高版本。保存未发送的草稿，启用 USB 调试，连接数据线并在手机授权。先列出设备，再输入状态为 device 的目标序列号。覆盖安装会重启应用。

```powershell
& $adb devices -l
$serial = Read-Host '请输入目标手机序列号'
if (-not $serial) { throw '未选择手机' }
& $adb -s $serial install -r "$out\Android\$apkName"
if ($LASTEXITCODE) { throw '安装失败，请查看上方 ADB 错误' }
& $adb -s $serial shell dumpsys package dev.codex.anywhere |
    Select-String 'versionCode=|versionName='
& $adb -s $serial shell am start -n dev.codex.anywhere/.MainActivity
```

预期显示 `versionName=1.5.4` 和 `versionCode=10`。若出现 `INSTALL_FAILED_UPDATE_INCOMPATIBLE`，请先核对签名，直接卸载会丢失本地数据。安装后可断开 USB 并关闭调试。

## 6. 配对和验收

1. 同一局域网内，主机助手选择「远程 → Android 手机共享」或「局域网电脑共享」。跨网时两端先连接同一个 Tailscale 网络，主机选择「远程 → Tailscale 跨网共享（手机和电脑）」。
2. 在主机核对会话和授权范围。手机用 Codex Anywhere 扫码，独立 Windows 客户端粘贴完整链接后按回车。链接和二维码可控制当前会话，请勿公开。
3. 跨网测试时关闭手机 Wi-Fi，保持移动数据和 Tailscale 开启。可在主机检查网络，命令中的地址取自设备列表。

```powershell
tailscale status
$phoneIP = Read-Host '输入手机的 Tailscale IPv4 地址'
tailscale ping --c 3 $phoneIP
```

4. 在专用测试对话发送一条消息，核对主机只收到一次、手机收到回复，再检查中断和断线重连。真实 Codex 请求会产生用量。网络 ping 只验证连通性。
5. 使用「远程中 → 关闭远程并撤销链接」结束共享。重启助手或重新开启共享后需重新配对。


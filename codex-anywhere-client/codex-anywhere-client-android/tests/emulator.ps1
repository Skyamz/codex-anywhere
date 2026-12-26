$ErrorActionPreference="Stop"
$project=(Resolve-Path "$PSScriptRoot/../../..").Path
$tools=if($env:ANYWHERE_ANDROID_TOOLS){$env:ANYWHERE_ANDROID_TOOLS}else{"$project/work/toolchains/android-tools"}
$adb=if(Test-Path "$tools/adb/platform-tools/adb.exe"){"$tools/adb/platform-tools/adb.exe"}else{"$env:ANDROID_HOME/platform-tools/adb.exe"}
$root=(New-Item -ItemType Directory -Force -Path "$PSScriptRoot/../build/emulator-test").FullName
Set-Location $root
function Send-Device {
    $start=[System.Diagnostics.ProcessStartInfo]::new($adb)
    $start.WorkingDirectory=$root
    $start.UseShellExecute=$false
    $start.CreateNoWindow=$true
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    $start.StandardOutputEncoding=[Text.Encoding]::UTF8
    foreach($arg in @('-s','emulator-5584') + $args){$start.ArgumentList.Add([string]$arg)}
    $child=[Diagnostics.Process]::Start($start)
    try {
        $errTask=$child.StandardError.ReadToEndAsync()
        $output=$child.StandardOutput.ReadToEnd()
        $child.WaitForExit()
        if($errTask.Result){[Console]::Error.Write($errTask.Result)}
        if($child.ExitCode -ne 0){throw "adb failed"}
        $output.TrimEnd()
    } finally { $child.Dispose() }
}
function Tap-Device($x,$y){Send-Device shell input tap $x $y;Start-Sleep -Milliseconds 350}
function Capture-Device($name){Start-Sleep -Milliseconds 500;Send-Device shell screencap -p "/sdcard/$name.png";Send-Device pull "/sdcard/$name.png" "./$name.png" }
$link=[Console]::ReadLine().Trim()
if($link -notmatch '^http://[0-9.]+:[0-9]+/#[a-f0-9]{64}$'){throw 'invalid mock link'}
Send-Device shell settings put secure show_ime_with_hard_keyboard 0
Send-Device shell pm clear dev.codex.anywhere
Send-Device shell am start -W -n dev.codex.anywhere/.MainActivity
Start-Sleep -Seconds 1
Tap-Device 265 1665
Send-Device shell input text $link
Tap-Device 945 1665
Start-Sleep -Milliseconds 650
Send-Device shell uiautomator dump /sdcard/mock.xml|Out-Null
$xml=Send-Device shell cat /sdcard/mock.xml
if($xml -match 'resource-id="android:id/button1"[^>]+bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"'){
    Tap-Device ([int](([int]$Matches[1]+[int]$Matches[3])/2)) ([int](([int]$Matches[2]+[int]$Matches[4])/2))
}else{throw 'confirmation dialog missing'}
Start-Sleep -Seconds 2
function Select-PhoneItem([string]$label){
    Start-Sleep -Milliseconds 500
    $itemPath="/sdcard/ui-$([Guid]::NewGuid().ToString('N')).xml"
    Send-Device shell uiautomator dump $itemPath|Out-Null
    Send-Device pull $itemPath ./ui.xml|Out-Null
    Send-Device shell rm $itemPath
    [xml]$tree=[IO.File]::ReadAllText("$pwd/ui.xml")
    $node=$tree.SelectNodes('//node')|Where-Object {($_.text -like "*$label*" -or $_.'content-desc' -eq $label) -and $_.enabled -eq 'true'}|Select-Object -First 1
    if(!$node -or $node.bounds -notmatch '\[(\d+),(\d+)\]\[(\d+),(\d+)\]'){throw "missing $label"}
    Tap-Device ([int](([int]$Matches[1]+[int]$Matches[3])/2)) ([int](([int]$Matches[2]+[int]$Matches[4])/2))
    "clicked $label"
}
if($env:ANYWHERE_MULTI17 -eq '1'){
    foreach($y in 800,1050,1300){
        Tap-Device 106 2240
        Select-PhoneItem '绘图'
        Send-Device shell input swipe 260 $y 730 1150 320
        Select-PhoneItem '添加'
        Start-Sleep -Milliseconds 700
    }
    Select-PhoneItem '移除附件 2'
    Capture-Device 'a17-batch'
    Select-PhoneItem '附件预览 1 / 2'
    Select-PhoneItem '下一张'
    Capture-Device 'a17-gallery'
    Select-PhoneItem '关闭'
    Tap-Device 971 2240
    Tap-Device 240 2134
    Send-Device shell input text later
    Capture-Device 'a17-actions'
    exit 0
}
if($env:ANYWHERE_GOAL_ONLY -eq '1'){
    Tap-Device 106 2240
    Select-PhoneItem '目标'
    Start-Sleep -Seconds 1
    Capture-Device 'goal-first-tap'
    Send-Device shell uiautomator dump /sdcard/mock.xml | Out-Null
    if(!(Send-Device shell cat /sdcard/mock.xml).Contains('取消目标')){throw 'first goal tap was lost'}
    Send-Device shell input text goalOnce
    Start-Sleep -Seconds 2
    Tap-Device 971 2240
    Start-Sleep -Seconds 5
    Capture-Device 'goal-first-send'
    Send-Device shell uiautomator dump /sdcard/mock.xml | Out-Null
    $final=Send-Device shell cat /sdcard/mock.xml
    if(!$final.Contains('进行中的目标 · goalOnce') -or $final.Contains('取消目标')){throw 'missing active goal'}
    'single tap goal, draft, submit and goal bar OK'
    exit 0
}
if($env:ANYWHERE_UI16 -eq '1'){
    Send-Device shell input swipe 320 480 320 1560 420
    Capture-Device "a16-chat"
    Select-PhoneItem '复制回复'
    Capture-Device 'copy-reply'
    Start-Sleep -Milliseconds 1050
    Capture-Device 'copy-restored' 
    Select-PhoneItem '应用图标.png'
    Capture-Device "a16-preview"
    if($env:ANYWHERE_SAVE16 -eq '1'){
        Send-Device shell 'input tap 540 1120 & sleep 0.15; input tap 540 1120; wait'
        Capture-Device 'a16-zoom'
        if((Get-FileHash ./a16-preview.png).Hash -eq (Get-FileHash ./a16-zoom.png).Hash){throw 'double tap not registered'}
        Send-Device shell 'input tap 540 1120 & sleep 0.15; input tap 540 1120; wait'
        Start-Sleep -Milliseconds 450
        Send-Device shell input swipe 916 1120 120 1120 250
        Select-PhoneItem '上一张'
        Select-PhoneItem '保存原图'
        if(![IO.File]::ReadAllText("$pwd/ui.xml").Contains('1254 × 1254')){throw 'original dimensions missing'}
        Start-Sleep -Seconds 2
        Capture-Device 'a16-save'
        Select-PhoneItem 'SAVE'
        Start-Sleep -Seconds 2
        $received=Send-Device shell 'ls -t /sdcard/Download/*.png | head -1'
        if(!$received.StartsWith('/sdcard/Download/应用图标')){throw 'saved file missing'}
        Send-Device pull $received ./a16-download.png | Out-Null
        if((Get-FileHash ./a16-download.png).Hash -ne (Get-FileHash "$project/codex-anywhere-assistant/codex-anywhere-assistant-windows/assets/codex-anywhere.png").Hash){throw 'wrong saved image'}
        'saved original SHA256 OK'
    }
    Select-PhoneItem '下一张'
    Capture-Device "a16-second"
    Select-PhoneItem '上一张'
    Select-PhoneItem '关闭'
    Select-PhoneItem '已运行 2 条命令'
    Select-PhoneItem 'cargo test'
    Capture-Device "a16-commands"
    Select-PhoneItem '复制命令'
    Capture-Device 'copy-command'
    Select-PhoneItem '已运行 2 条命令'
    Tap-Device 106 2240
    Select-PhoneItem '计划'
    Select-PhoneItem '查看问题'
    Capture-Device 'a16-before'
    Select-PhoneItem '方案二'
    Start-Sleep -Seconds 1
    Capture-Device 'a16-question'
    Select-PhoneItem '提交'
    Start-Sleep -Seconds 1
    Capture-Device 'a16-done'
    exit 0
}
Send-Device shell input swipe 320 480 320 1560 420
Capture-Device "android-chat"
Select-PhoneItem '应用图标'
Select-PhoneItem '关闭'
Send-Device shell input swipe 320 480 320 1560 420
Select-PhoneItem '已运行 2 条命令'
Select-PhoneItem 'cargo test'
Select-PhoneItem '已运行 2 条命令'
Start-Sleep -Milliseconds 500

Tap-Device 260 2134
Send-Device shell input text test01
Tap-Device 971 2240
Start-Sleep -Milliseconds 780
Tap-Device 971 2240
Start-Sleep -Milliseconds 800
Capture-Device "android-stop"
Tap-Device 260 2134
Send-Device shell input text test02
Tap-Device 971 2240
Start-Sleep -Milliseconds 450
Send-Device shell input text queued04
Tap-Device 867 2240
Capture-Device "android-queue"
Send-Device shell input keyevent 3
Start-Sleep -Seconds 8
Send-Device shell am start -W -n dev.codex.anywhere/.MainActivity
Start-Sleep -Seconds 2
Send-Device shell uiautomator dump /sdcard/mock.xml|Out-Null
Send-Device pull /sdcard/mock.xml ./queued.xml|Out-Null
[xml]$view=[IO.File]::ReadAllText("$pwd/queued.xml")
if($view.SelectNodes('//node[@text="queued04" and @class="android.widget.TextView"]').Count -ne 1){throw 'queued send failed'}
'queued send OK' 
Capture-Device "android-end"

Tap-Device 360 2242
Capture-Device "android-model"
Select-PhoneItem 'Mini'
Tap-Device 360 2242
Select-PhoneItem '快速模式'
Tap-Device 360 2242
Select-PhoneItem '推理强度  4'
Tap-Device 980 148
Select-PhoneItem '暂停同步'
Tap-Device 980 148
Select-PhoneItem '恢复同步'
Start-Sleep -Seconds 1
Tap-Device 980 148
Select-PhoneItem '权限 · '
Select-PhoneItem '默认权限'
Select-PhoneItem '确认'
Select-PhoneItem '进行中的目标'
Select-PhoneItem '暂停目标'
Select-PhoneItem '确认'
Select-PhoneItem '目标已暂停'
Select-PhoneItem '继续目标'
Select-PhoneItem '确认'
Tap-Device 106 2240
Capture-Device "android-add"
Select-PhoneItem '绘图'
Send-Device shell input swipe 260 815 730 1150 500
Capture-Device "android-sketch"
Select-PhoneItem '添加'
Start-Sleep -Milliseconds 800
Select-PhoneItem '移除附件'
Tap-Device 106 2240
Select-PhoneItem '计划'
Select-PhoneItem '查看问题'
Capture-Device "android-question"
Select-PhoneItem '方案二'
Start-Sleep -Seconds 1
Select-PhoneItem '提交'
Tap-Device 980 148
Select-PhoneItem '开启后台'
Tap-Device 260 2134
Send-Device shell input text test03
Start-Sleep -Milliseconds 1750
Tap-Device 971 2240
Start-Sleep -Milliseconds 800
Send-Device shell input keyevent 3
Start-Sleep -Seconds 5
$notification=Send-Device shell dumpsys notification
if(-not ($notification -match 'dev.codex.anywhere.*(id=12|\|12\|)')){throw "notification missing"}
"background notification OK"
Send-Device shell am force-stop dev.codex.anywhere
Send-Device shell am start -W -n dev.codex.anywhere/.MainActivity
Start-Sleep -Seconds 2
Capture-Device "android-resume"
Send-Device shell uiautomator dump /sdcard/mock.xml|Out-Null
if(((Send-Device shell cat /sdcard/mock.xml) -join "") -notmatch 'test03'){throw "restore failed"}
"restore ok"
Tap-Device 106 2240
Select-PhoneItem '目标'
Start-Sleep -Seconds 2
Send-Device shell uiautomator dump /sdcard/mock.xml|Out-Null
Send-Device pull /sdcard/mock.xml ./goal.xml|Out-Null
if(![IO.File]::ReadAllText("$pwd/goal.xml").Contains('取消目标')){throw 'goal not activated'}
"goal OK"


Select-PhoneItem '取消目标'
Start-Sleep -Seconds 1

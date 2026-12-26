# Dot-source this file from PowerShell 7. Never change the caller's location.
$root = $PSScriptRoot
$hostDir = "$root\codex-anywhere-assistant\codex-anywhere-assistant-windows"
$clientDir = "$root\codex-anywhere-client\codex-anywhere-client-windows"
$androidDir = "$root\codex-anywhere-client\codex-anywhere-client-android"
$tools = "$root\work\toolchains"
$androidTools = "$tools\android-tools"
$apkName = $null
if (Test-Path "$androidDir\app\src\main\AndroidManifest.xml") {
    $apkVersion = ([xml](Get-Content -Raw -Encoding utf8 "$androidDir\app\src\main\AndroidManifest.xml")).manifest.versionName
    $apkName = "codex-anywhere-android-$apkVersion.apk"
}
# Reset the old shared Cargo target. Each package has its own target directory.
Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
if (Test-Path "$tools\rust\bin\cargo.exe") {
    $gnu = "$tools\rust\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained"
    $env:CARGO_HOME = "$tools\cargo-home"
    $env:WINDRES = "$tools\bin\windres.exe"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "$gnu\x86_64-w64-mingw32-gcc.exe"
    $env:PATH = "$tools\bin;$gnu;$tools\rust\bin;$env:PATH"
}
if (Test-Path "$androidTools\jdk") {
    $env:JAVA_HOME = (Get-ChildItem "$androidTools\jdk" -Directory -Filter 'jdk-17*' | Select-Object -First 1).FullName
    $env:PATH = "$env:JAVA_HOME\bin;$env:PATH"
}
$adb = if (Test-Path "$androidTools\adb\platform-tools\adb.exe") {
    "$androidTools\adb\platform-tools\adb.exe"
} elseif ($env:ANDROID_HOME) { "$env:ANDROID_HOME\platform-tools\adb.exe" } else { 'adb.exe' }
$env:ANYWHERE_CLIENT_EXE = "$clientDir\target\release\codex-anywhere-client.exe"


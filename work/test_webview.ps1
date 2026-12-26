$ErrorActionPreference='Stop'
. "$PSScriptRoot/../env.ps1"
Push-Location $hostDir
try {
 python -X utf8 "$PSScriptRoot/prepare_webview.py"
 if ($LASTEXITCODE) {throw 'Fixture preparation failed'}
 $p=Start-Process -FilePath (Get-Command pwsh.exe).Source -ArgumentList "-NoProfile -NonInteractive -STA -File `"$PSScriptRoot/fixture183.ps1`"" -WindowStyle Hidden -PassThru
 try {
   $env:WV_PID=[string]$p.Id
   Start-Sleep -Seconds 4
   if ($p.HasExited) {throw 'WebView2 fixture unavailable'}
   cargo test --manifest-path "$PSScriptRoot/webview183/Cargo.toml" --release --offline --lib webview_screen_off -- --ignored --nocapture
   if ($LASTEXITCODE) {throw 'WebView2 test failed'}
 } finally {
   if(!$p.HasExited){New-Item -ItemType File -Path "$PSScriptRoot/stop-$($p.Id)" -Force | Out-Null}
   Remove-Item Env:WV_PID -ErrorAction SilentlyContinue
 }
} finally {Pop-Location}
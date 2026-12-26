param([string]$Tools="$PSScriptRoot/../../work/toolchains/android-tools",
      [string]$KeyStore="$env:USERPROFILE/.android/anywhere-test.jks")
$ErrorActionPreference="Stop"
$Tools=[IO.Path]::GetFullPath($Tools, $PWD.Path)
$KeyStore=[IO.Path]::GetFullPath($KeyStore, $PWD.Path)
Push-Location $PSScriptRoot
try {
if(Test-Path "$Tools/jdk"){
$Tools=(Resolve-Path $Tools).Path
$jdk=(Get-ChildItem "$Tools/jdk" -Directory -Filter "jdk-17*"|Select-Object -First 1).FullName
$bin="$jdk/bin"
$bt="$Tools/tools/android-15"
$jar="$Tools/platform/android-35/android.jar"
}else{
    $bin="$env:JAVA_HOME/bin"
    $bt="$env:ANDROID_HOME/build-tools/35.0.0"
    $jar="$env:ANDROID_HOME/platforms/android-35/android.jar"

}
$src="app/src/main"
$lib="app/libs/zxing-core-3.5.3.jar"
$work="build/"+[Guid]::NewGuid().ToString("N")
New-Item -ItemType Directory -Path "$work/classes","$work/gen","$work/dex" -Force|Out-Null
function Invoke-BuildTool($tool) {
    $start=[System.Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $tool).Path)
    $start.WorkingDirectory=$PSScriptRoot
    $start.UseShellExecute=$false
    if ($tool -match "keytool.exe$" -or $args -contains "sign") { $start.Environment["CA_TEST_PASS"]="android" }
    $start.CreateNoWindow=$true
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    foreach($arg in $args){$start.ArgumentList.Add([string]$arg)}
    $child=[Diagnostics.Process]::Start($start)
    try {
        $outTask=$child.StandardOutput.ReadToEndAsync()
        $errTask=$child.StandardError.ReadToEndAsync()
        $child.WaitForExit()
        if($outTask.Result){Write-Output $outTask.Result}
        if($errTask.Result){[Console]::Error.Write($errTask.Result)}
        if($child.ExitCode -ne 0){throw "$tool failed with code $($child.ExitCode)"}
    } finally { $child.Dispose() }
}
Invoke-BuildTool "$bt/aapt2.exe" compile --dir "$src/res" -o "$work/resources.zip"
(Get-Content "$src/AndroidManifest.xml" -Raw).Replace('<manifest ','<manifest package="dev.codex.anywhere" ') |Set-Content "$work/AndroidManifest.xml" -Encoding utf8NoBOM
Invoke-BuildTool "$bt/aapt2.exe" link -o "$work/raw.apk" -I $jar --manifest "$work/AndroidManifest.xml" --java "$work/gen" "$work/resources.zip"
$files=(Get-ChildItem "$src/java","$work/gen" -File -Recurse -Filter *.java).FullName
Invoke-BuildTool "$bin/javac.exe" -encoding UTF-8 -source 8 -target 8 -bootclasspath "$jar;$bt/core-lambda-stubs.jar" -classpath $lib -d "$work/classes" @files
Invoke-BuildTool "$bin/jar.exe" cf "$work/classes.jar" -C "$work/classes" .
Invoke-BuildTool "$bin/java.exe" -cp "$bt/lib/d8.jar" com.android.tools.r8.D8 --release --min-api 26 --lib $jar --output "$work/dex" "$work/classes.jar" $lib
Invoke-BuildTool "$bin/jar.exe" uf "$work/raw.apk" -C "$work/dex" classes.dex
Invoke-BuildTool "$bt/zipalign.exe" -f 4 "$work/raw.apk" "$work/aligned.apk"
$ks=$KeyStore
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $ks) | Out-Null
if(!(Test-Path $ks)){
    Invoke-BuildTool "$bin/keytool.exe" -genkeypair -keystore $ks "-storepass:env" CA_TEST_PASS "-keypass:env" CA_TEST_PASS -alias mobile -dname "CN=Codex Anywhere Local Test" -keyalg RSA -keysize 3072 -validity 3650
}
Invoke-BuildTool "$bin/java.exe" -jar "$bt/lib/apksigner.jar" sign --ks $ks --ks-pass env:CA_TEST_PASS --out "$work/signed.apk" "$work/aligned.apk"
Invoke-BuildTool "$bin/java.exe" -jar "$bt/lib/apksigner.jar" verify --verbose "$work/signed.apk"
$version=([xml](Get-Content "$src/AndroidManifest.xml" -Raw -Encoding utf8)).manifest.versionName
Copy-Item "$work/signed.apk" "build/codex-anywhere-android-$version.apk" -Force
} finally { Pop-Location }


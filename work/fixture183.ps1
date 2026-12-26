$ErrorActionPreference='Stop'
$dir="$env:ProgramFiles\Microsoft Office\root\Office16\ADDINS\Microsoft Power Query for Excel Integrated\bin"
$env:PATH="$dir;$env:PATH"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Path "$dir\Microsoft.Web.WebView2.Core.dll"
Add-Type -Path "$dir\Microsoft.Web.WebView2.WinForms.dll"
Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing,System.ComponentModel.Primitives,System.Drawing.Primitives,System.Windows.Forms.Primitives,System.ComponentModel,System.ComponentModel.TypeConverter,System.Runtime.InteropServices,System.Collections,System.Threading -TypeDefinition @'
public class FixturePicker:System.Windows.Forms.NativeWindow{
 [System.Runtime.InteropServices.DllImport("user32.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
 static extern System.IntPtr CreateWindowEx(int ex,string cls,string text,uint style,int x,int y,int w,int h,System.IntPtr parent,System.IntPtr id,System.IntPtr instance,System.IntPtr param);
 public System.IntPtr edit;
 public bool confirmed;
 public void Open(System.IntPtr owner){
    var h=CreateWindowEx(0x08000080,"#32770","Open",0x90000000,-23000,-23000,420,180,owner,0,0,0);
    if(h==0)throw new System.Exception("fixture dialog creation failed");
    AssignHandle(h);
    edit=CreateWindowEx(0,"Edit","",0x50000000,0,0,380,36,h,1148,0,0);
    var ok=CreateWindowEx(0,"Button","Open",0x50000000,10,50,90,36,h,1,0,0);
    if(edit==0||ok==0)throw new System.Exception("fixture controls missing");
 }
 protected override void WndProc(ref System.Windows.Forms.Message m){
    if(m.Msg==273 && m.WParam.ToInt64()==1){confirmed=true;return;}
    base.WndProc(ref m);
 }
 [System.Runtime.InteropServices.DllImport("user32.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
 static extern int GetWindowText(System.IntPtr h,System.Text.StringBuilder buf,int n);
 public string Value(){
    var b=new System.Text.StringBuilder(2048);
    GetWindowText(edit,b,b.Capacity);
    return b.ToString();
 }
}
public class HiddenFixture183:System.Windows.Forms.Form {
 protected override bool ShowWithoutActivation { get {return true;} }
 protected override System.Windows.Forms.CreateParams CreateParams{
   get{var p=base.CreateParams;p.ExStyle|=0x08000080;return p;}
 }
}
'@
$form=New-Object HiddenFixture183
$form.ShowInTaskbar=$false
$form.StartPosition='Manual'
$form.SetBounds(-24000,-24000,760,680)
$form.Text='Anywhere-WebView-Fixture-183'
$web=New-Object Microsoft.Web.WebView2.WinForms.WebView2
$web.Dock='Fill'
$prop=New-Object Microsoft.Web.WebView2.WinForms.CoreWebView2CreationProperties
$prop.UserDataFolder="$PSScriptRoot\webview-test-profile"
$prop.AdditionalBrowserArguments="--disable-background-networking --force-renderer-accessibility --disable-sync"
$web.CreationProperties=$prop
$form.Controls.Add($web)
$web.add_CoreWebView2InitializationCompleted({
 param($sender,$evt)
 if(!$evt.IsSuccess){[Console]::Error.WriteLine($evt.InitializationException.ToString());$form.Close();return}
 $web.CoreWebView2.add_WebMessageReceived({
   param($sender,$evt)
   if($evt.TryGetWebMessageAsString() -eq 'fixture'){
     $script:picker=New-Object FixturePicker
     $script:picker.Open($form.Handle)
   }
 })
 $web.NavigateToString([IO.File]::ReadAllText("$PSScriptRoot\fixture183.html"))
})
$form.add_Shown({$null=$web.EnsureCoreWebView2Async($null)})
$timer=New-Object Windows.Forms.Timer
$timer.Interval=100
$start=Get-Date
$timer.Add_Tick({
if($script:picker -and $script:picker.confirmed) {
 $ok=$script:picker.Value() -eq "$PSScriptRoot\fixture.png"
 $pair=$script:picker.Value() -ceq ('"'+$PSScriptRoot+'\fixture.png" "'+$PSScriptRoot+'\截图 2.png"')
 $script:picker.DestroyHandle()
 $script:picker=$null
 if($pair){$null=$web.CoreWebView2.ExecuteScriptAsync('attachedPair()')}
 if($ok){$null=$web.CoreWebView2.ExecuteScriptAsync('attached()')}
}
if(((Get-Date)-$start).TotalSeconds -gt 300 -or (Test-Path "$PSScriptRoot\stop-$PID")){$timer.Stop();$form.Close()}})
$timer.Start()
[Windows.Forms.Application]::Run($form)
$web.Dispose()
$form.Dispose()

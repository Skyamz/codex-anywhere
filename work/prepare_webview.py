from pathlib import Path
def read(path):return Path(path).read_text(encoding='utf8')
def write(path,s):Path(path).write_text(s,encoding='utf8')
import shutil
work=Path(__file__).resolve().parent
host=work.parent/'codex-anywhere-assistant'/'codex-anywhere-assistant-windows'
r=work/'webview183'
r.mkdir(exist_ok=True)
for name in ['Cargo.lock','Cargo.toml','build.rs']:
 shutil.copyfile(host/name,r/name)
for d in ['assets','src']:
 shutil.copytree(host/d,r/d,dirs_exist_ok=True)
p=r/'src/send.rs'
s=read(p)
i=s.index('    let locked = matches!(access, Access::Mobile(..)) && background_input();',s.index('unsafe fn deliver('))
s=s[:i]+'''    deliver_controls(access,t,text,send,base,files,echo,&u,h)
}
unsafe fn deliver_controls(access:Access<'_>,t:&Target,text:&str,send:bool,base:Option<&str>,files:&[String],echo:Option<&str>,u:&IUIAutomation,h:HWND)->Checked<()>{
    let check=if send{CHECK}else{DRAFT_CHECK};
'''+s[i:]
s=s.replace('    let check = if send { CHECK } else { DRAFT_CHECK };','')
write(p,s+read(work/'fixture183.rs'))

p=r/'Cargo.toml'
write(p,read(p).replace('name = "codex-anywhere"', 'name = "codex-anywhere-fixture"',1))
write(p,read(p).replace('default-run = "codex-anywhere"', ''))

write(r/"build.rs","fn main() {}")

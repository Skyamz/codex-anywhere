import gi
gi.require_version("Gtk","3.0")
from gi.repository import Gtk, GLib, Pango
import subprocess, threading, sys, re

class App(Gtk.Window):
    def __init__(self):
        super().__init__(title="Codex Anywhere")
        self.set_default_size(720,680)
        self.child=None
        self.busy=False
        header=Gtk.HeaderBar(title="Codex Anywhere")
        header.set_show_close_button(True)
        header.set_decoration_layout(":minimize,maximize,close")
        self.set_titlebar(header)
        box=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=14)
        box.set_border_width(22)
        self.add(box)
        title=Gtk.Label(label="Linux 主机助手",xalign=0)
        title.override_font(Pango.FontDescription("Sans Bold 18"))
        box.pack_start(title,False,False,0)
        self.status=Gtk.Label(label="正在检测 Codex…",xalign=0)
        self.status.set_line_wrap(True)
        box.pack_start(self.status,False,False,0)
        row=Gtk.Box(spacing=10)
        self.ip=Gtk.Entry()
        self.ip.set_placeholder_text("本机局域网或 Tailscale IPv4 地址")
        row.pack_start(self.ip,True,True,0)
        self.button=Gtk.Button(label="开始共享")
        self.button.connect("clicked",self.toggle)
        row.pack_start(self.button,False,False,0)
        box.pack_start(row,False,False,0)
        self.follow=Gtk.CheckButton(label="允许手机和电脑双向切换对话")
        box.pack_start(self.follow,False,False,0)
        self.note=Gtk.Label(label="开启后，扫码设备可查看并操作 Codex。仅向可信设备展示二维码。",xalign=0)
        self.note.set_line_wrap(True)
        box.pack_start(self.note,False,False,0)
        scroll=Gtk.ScrolledWindow()
        self.output=Gtk.TextView(editable=False,monospace=True)
        self.output.set_wrap_mode(Gtk.WrapMode.NONE)
        self.output.override_font(Pango.FontDescription("Monospace 6"))
        from gi.repository import Gdk
        self.output.override_color(Gtk.StateFlags.NORMAL,Gdk.RGBA(0,0,0,1))
        self.output.override_background_color(Gtk.StateFlags.NORMAL,Gdk.RGBA(1,1,1,1))
        scroll.add(self.output)
        box.pack_start(scroll,True,True,0)
        self.connect("destroy",self.close)
        GLib.timeout_add_seconds(4,self.poll)
        self.poll()
        threading.Thread(target=self.find_ip,daemon=True).start()

    def find_ip(self):
        try:
            r=subprocess.run(["tailscale","ip","-4"],capture_output=True,text=True,timeout=4)
            ip=r.stdout.strip()
            if re.fullmatch(r"\d+\.\d+\.\d+\.\d+",ip):
                GLib.idle_add(self.ip.set_text,ip)
        except (OSError,subprocess.TimeoutExpired):
            pass

    def poll(self):
        if self.child and self.child.poll() is not None:
            self.child=None
            self.button.set_label("开始共享")
            self.ip.set_sensitive(True)
            self.follow.set_sensitive(True)
        if not self.busy:
            self.busy=True
            threading.Thread(target=self.probe,daemon=True).start()
        return True

    def probe(self):
        try:
            r=subprocess.run([sys.argv[1],"--probe","--sidebar"],capture_output=True,text=True,timeout=10)
            message=r.stdout.strip() if r.returncode==0 else "等待 Codex 登录、打开对话或启用桌面辅助功能"
        except (OSError,subprocess.TimeoutExpired):
            message="桌面检测暂时不可用，正在重试"
        def update():
            self.status.set_text(message)
            self.busy=False
        GLib.idle_add(update)

    def toggle(self,_):
        if self.child:
            self.child.terminate()
            try:self.child.wait(timeout=3)
            except subprocess.TimeoutExpired:self.child.kill()
            self.child=None
            self.button.set_label("开始共享")
            self.ip.set_sensitive(True)
            self.follow.set_sensitive(True)
            self.output.get_buffer().set_text("共享已停止，原配对已失效。")
            return
        args=[sys.argv[1],self.ip.get_text().strip()]
        if not args[1]:
            self.note.set_text("请输入本机的局域网或 Tailscale IPv4 地址。")
            return
        if self.follow.get_active():args.append("--sidebar")
        self.output.get_buffer().set_text("")
        try:
            child=subprocess.Popen(args,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True)
        except OSError:
            self.note.set_text("无法启动共享服务。")
            return
        self.child=child
        self.ip.set_sensitive(False)
        self.follow.set_sensitive(False)
        self.button.set_label("停止共享")
        def consume():
            for line in child.stdout:
                clean=re.sub(r"\x1b\[[0-9;]*m","",line)
                def append(text=clean):
                    if self.child is child:
                        buf=self.output.get_buffer()
                        buf.insert(buf.get_end_iter(),text)
                GLib.idle_add(append)
        threading.Thread(target=consume,daemon=True).start()

    def close(self,_):
        if self.child:self.child.terminate()
        Gtk.main_quit()

app=App()
app.show_all()
Gtk.main()


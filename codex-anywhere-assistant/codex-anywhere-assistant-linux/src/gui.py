import gi
gi.require_version("Gtk","3.0")
from gi.repository import Gtk, GLib, Pango
import subprocess, threading, sys, re, json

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
        self.qrdata=None
        self.qr=Gtk.Image()
        self.qr.set_size_request(290,290)
        box.pack_start(self.qr,False,False,0)
        self.copy=Gtk.Button(label="复制配对链接")
        self.copy.set_sensitive(False)
        self.copy.connect("clicked",self.copy_link)
        box.pack_start(self.copy,False,False,0)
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

    def copy_link(self,_):
        if self.qrdata:
            from gi.repository import Gdk
            clip=Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
            clip.set_text(self.qrdata["url"],-1);clip.store()
            self.note.set_text("配对链接已复制")

    def paint_qr(self):
        if not self.qrdata:
            self.qr.clear()
            return
        from gi.repository import GdkPixbuf
        n=self.qrdata["size"];cells=self.qrdata["modules"]
        size=n+8
        raw=bytearray([255]*(size*size*3))
        for y in range(n):
            for x in range(n):
                if cells[y*n+x]:
                    k=((y+4)*size+x+4)*3
                    raw[k:k+3]=bytes(3)
        pix=GdkPixbuf.Pixbuf.new_from_bytes(GLib.Bytes.new(bytes(raw)),GdkPixbuf.Colorspace.RGB,False,8,size,size,size*3)
        scale=max(1,280//size)
        self.qr.set_from_pixbuf(pix.scale_simple(size*scale,size*scale,GdkPixbuf.InterpType.NEAREST))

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
        if not self.busy and not self.child:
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
            self.qrdata=None;self.copy.set_sensitive(False);self.paint_qr()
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
                if line.startswith("PAIR_JSON "):
                    try:data=json.loads(line[len("PAIR_JSON "):])
                    except ValueError:continue
                    def display(data=data):
                        if self.child is child:
                            self.qrdata=data;self.copy.set_sensitive(True);self.paint_qr()
                            self.note.set_text("扫码连接。共享端口 47321，仅应向局域网或 Tailscale 放行。")
                    GLib.idle_add(display)
                elif line.startswith("Error:"):
                    def failed(line=line):
                        if self.child is child:self.note.set_text(line.strip())
                    GLib.idle_add(failed)
        threading.Thread(target=consume,daemon=True).start()

    def close(self,_):
        if self.child:self.child.terminate()
        Gtk.main_quit()

app=App()
app.show_all()
Gtk.main()


"""One bounded AT-SPI transaction. No shell, clipboard or global keyboard."""
import json
import signal
import sys
import time


def backend():
    import gi
    gi.require_version("Atspi","2.0")
    from gi.repository import Atspi
    return Atspi


class Node:
    def __init__(self, raw):
        self.raw = raw

    def __iter__(self):
        for i in range(self.childCount):
            child = self.raw.get_child_at_index(i)
            if child is not None:
                yield Node(child)

    @property
    def childCount(self):
        return self.raw.get_child_count()

    @property
    def name(self):
        return self.raw.get_name() or ""

    def getRoleName(self):
        return self.raw.get_role_name()

    def getAttributes(self):
        return [k+":"+v for k,v in (self.raw.get_attributes() or {}).items()]

    def text(self):
        attrs=dict(a.split(":",1) for a in self.getAttributes() if ":" in a)
        if attrs.get("tag","").startswith("::"):
            return ""
        value=backend().Text.get_text(self.raw,0,-1)
        if "\ufffc" not in value:
            return value
        require(self.childCount>0,"无法读取嵌入对象文字")
        return "".join(child.text() for child in self)

    def getState(self):
        return self.raw.get_state_set()


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def one(items, message):
    require(len(items) == 1, message)
    return items[0]


def usage(title):
    """Expose only numeric summaries for a uniquely indexed conversation."""
    import os
    import re
    from pathlib import Path
    root = Path(os.getenv("CODEX_HOME") or Path.home()/".codex")
    try:
        names = {}
        with (root/"session_index.jsonl").open(encoding="utf8") as index:
            for line in index:
                try:
                    row = json.loads(line)
                    names[row["id"]] = row["thread_name"]
                except (ValueError, KeyError, TypeError):
                    continue
        ids = [k for k, v in names.items() if v == title]
        if len(ids) != 1 or not re.fullmatch(r"[\da-fA-F-]{36}", ids[0]):
            return None
        paths = list((root/"sessions").glob("*/*/*/*-"+ids[0]+".jsonl"))
        if len(paths) != 1:
            return None
        with paths[0].open("rb") as f:
            f.seek(max(0, f.seek(0, 2)-4194304))
            lines = f.read(4194304).splitlines()
        for line in reversed(lines):
            if b'"token_count"' not in line:
                continue
            try:
                row = json.loads(line)
                p = row["payload"]
                if p.get("type") != "token_count":
                    continue
                data = {"at": row.get("timestamp"), "windows": []}
                limits = p.get("rate_limits") or {}
                if limits.get("limit_id") in (None, "codex"):
                    for key in ("primary","secondary"):
                        w = limits.get(key)
                        if w and 0 <= w["used_percent"] <= 100:
                            data["windows"].append(dict(remaining=100-w["used_percent"],
                                reset=int(w["resets_at"]), minutes=int(w["window_minutes"])))
                info = p.get("info") or {}
                used = (info.get("last_token_usage") or {}).get("total_tokens")
                if used is not None and info.get("model_context_window"):
                    data["context"] = max(0, info["model_context_window"]-used)
                if data["windows"] or "context" in data:
                    return data
            except (ValueError, KeyError, TypeError, AttributeError):
                continue
    except OSError:
        pass
    return None


def sidebar(root, at):
    rows = []
    for item in walk(root):
        classes = dict(a.split(":", 1) for a in item.getAttributes() if ":" in a).get("class", "")
        if ("sidebar-item" not in classes.split() or "app-action-sidebar-thread-selected" not in classes
                or item.getRoleName() not in ("button", "push button","panel","group") or not item.name.strip()
                or not item.getState().contains(at.StateType.ENABLED)):
            continue
        busy = any(n.getRoleName() in ("status bar", "status", "progress bar")
                   and n.name in ("正在处理","正在运行","Running","Working","Processing") for n in walk(item))
        target=item
        if item.getRoleName() not in ("button","push button"):
            candidates=[n for n in walk(item) if n.getRoleName() in ("button","push button") and n.name==item.name]
            if len(candidates)!=1:
                continue
            target=candidates[0]
        rows.append((item.name.strip(), target, busy))
    return rows


def walk(root, rows=None, reverse=False):
    stack = [root]
    for _ in range(12000):
        if not stack:
            return
        node = stack.pop()
        if node is not root and any(a.startswith("class:") and "sidebar-foreground" in a for a in node.getAttributes()):
            if rows is not None:
                at = backend()
                rows.extend(sidebar(node, at))
            continue
        if node is not root and "xml-roles:navigation" in node.getAttributes():
            if rows is not None:
                at = backend()
                rows.extend(sidebar(node, at))
            continue
        yield node
        if node is not root and node.getRoleName() in ("document web", "document frame"):
            continue
        classes=dict(a.split(":",1) for a in node.getAttributes() if ":" in a).get("class","")
        if node.getRoleName() not in ("menu bar", "tool bar") and "ProseMirror" not in classes.split():
            stack.extend(list(node) if reverse else reversed(list(node)))
    raise ValueError("控件过多，请收起无关面板")


def _snapshot(expected, rows=None):
    at = backend()
    app = one([a for a in Node(at.get_desktop(0)) if a.name.lower() in ("codex", "chatgpt")],
              "请打开一个 Codex 并启用辅助功能")
    app.raw.set_cache_mask(at.Cache.ALL)
    docs = [n for n in walk(app) if n.getRoleName() in ("document web", "document frame")]
    ready = []
    for candidate in docs:
        for n in walk(candidate,reverse=True):
            if "ProseMirror" in dict(a.split(":",1) for a in n.getAttributes() if ":" in a).get("class","").split():
                ready.append(candidate)
                break
    doc = one(ready, "请只打开一个带输入框的 Codex 对话窗口")
    title = doc.name.strip()
    require(title, "无法识别当前对话标题")
    identity = [app.raw.get_process_id(), title]
    require(expected is None or expected == identity, "对话已切换，请重新启动共享")
    actions = {"send": [], "stop": []}
    editors, lines = [], []
    attachment = False
    if rows is not None:
        stack=[Node(doc.raw) if isinstance(doc,Node) else doc]
        for _ in range(12000):
            if not stack:break
            item=stack.pop()
            attrs=item.getAttributes()
            if any(a.startswith("class:") and "sidebar-foreground" in a for a in attrs) or "xml-roles:navigation" in attrs:
                rows.extend(sidebar(item,at))
                continue
            if item.getRoleName() not in ("paragraph","heading","static","text","entry","link"):
                stack.extend(reversed(list(item)))
    for n in walk(doc,reverse=True):
        role = n.getRoleName()
        name = (n.name or "").strip()
        attrs = dict(a.split(":", 1) for a in n.getAttributes() if ":" in a)
        classes = attrs.get("class", "").split()
        if "ProseMirror" in classes or name.lower() in ("和 Codex 一起工作".lower(), "work with codex"):
            if n.getState().contains(at.StateType.EDITABLE):
                editors.append(n)
        if role in ("dialog", "alert dialog"):
            raise ValueError("请先处理桌面弹窗")
        if role in ("push button", "button"):
            if name.startswith(("移除“", "Remove “", 'Remove "')):
                attachment = True
            if n.getState().contains(at.StateType.ENABLED) and n.getState().contains(at.StateType.SHOWING):
                if name.lower() in ("发送","发送消息","提交","send","send message","submit","send prompt"):
                    actions["send"].append(n)
                if name.lower() in ("停止","停止生成","停止响应","stop","stop generating","stop streaming"):
                    actions["stop"].append(n)
            if name.startswith(("已运行","正在执行","Ran ","Running ")):
                lines.append(name)
        if role in ("static", "text", "paragraph", "heading", "link") and not n.childCount:
            if not name and role in ("static","text"):
                name = n.text().strip()
            if name and (not lines or name != lines[-1]):
                lines.append(name)
                if len(lines)>=250 and editors:
                    break
    lines.reverse()
    editor = one(editors, "未识别唯一 Codex 输入框")
    draft = editor.text().replace("\r\n", "\n")
    require(doc.name.strip() == title, "对话正在变化")
    state = dict(title=title, running=bool(actions["stop"]), blocked=attachment, draft=draft.rstrip("\n"),
                 turns=[dict(q="", a="\n".join(lines)[-60000:])])
    return dict(identity=identity, state=state), editor, draft, actions, attachment


def snapshot(expected, rows=None):
    for attempt in range(8):
        try:
            collected=[] if rows is not None else None
            result=_snapshot(expected,collected)
            if rows is not None:rows.extend(collected)
            return result
        except ValueError as error:
            if str(error) not in ("请只打开一个带输入框的 Codex 对话窗口","未识别唯一 Codex 输入框","无法识别当前对话标题") or attempt==7:
                raise
            time.sleep(.12)


def invoke(button):
    action = button.raw
    index = one([i for i in range(backend().Action.get_n_actions(action)) if backend().Action.get_action_name(action,i).lower() in ("click","press","activate")],
                "按钮不支持点击")
    require(backend().Action.do_action(action,index), "点击未确认，请核对 Codex")


def write_text(editor, text, identity):
    api=backend()
    if api.EditableText.set_text_contents(editor.raw,text):
        return
    import os, ctypes as c, ctypes.util
    require(os.getenv("XDG_SESSION_TYPE","x11")!="wayland", "当前桌面不支持辅助写入")
    import gi
    gi.require_version("Gtk","3.0")
    from gi.repository import Gtk,Gdk
    require(api.Component.grab_focus(editor.raw),"无法聚焦输入框")
    time.sleep(.15)
    x=c.CDLL("libX11.so.6")
    xt=c.CDLL("libXtst.so.6")
    x.XOpenDisplay.restype=c.c_void_p
    display=x.XOpenDisplay(None)
    require(display,"无法访问 X11 桌面")
    x.XDefaultRootWindow.argtypes=[c.c_void_p];x.XDefaultRootWindow.restype=c.c_ulong
    x.XInternAtom.argtypes=[c.c_void_p,c.c_char_p,c.c_int];x.XInternAtom.restype=c.c_ulong
    x.XGetWindowProperty.argtypes=[c.c_void_p,c.c_ulong,c.c_ulong,c.c_long,c.c_long,c.c_int,c.c_ulong,c.POINTER(c.c_ulong),c.POINTER(c.c_int),c.POINTER(c.c_ulong),c.POINTER(c.c_ulong),c.POINTER(c.c_void_p)]
    x.XFree.argtypes=[c.c_void_p]
    x.XCloseDisplay.argtypes=[c.c_void_p]
    x.XFlush.argtypes=[c.c_void_p]
    x.XStringToKeysym.argtypes=[c.c_char_p];x.XStringToKeysym.restype=c.c_ulong
    x.XKeysymToKeycode.argtypes=[c.c_void_p,c.c_ulong];x.XKeysymToKeycode.restype=c.c_ubyte
    xt.XTestFakeKeyEvent.argtypes=[c.c_void_p,c.c_uint,c.c_int,c.c_ulong]
    def prop(window,name):
        actual=c.c_ulong();fmt=c.c_int();count=c.c_ulong();left=c.c_ulong();data=c.c_void_p()
        code=x.XGetWindowProperty(display,window,x.XInternAtom(display,name,0),0,1,0,0,c.byref(actual),c.byref(fmt),c.byref(count),c.byref(left),c.byref(data))
        try:
            return c.cast(data,c.POINTER(c.c_ulong))[0] if code==0 and count.value and fmt.value==32 else None
        finally:
            if data.value:x.XFree(data)
    def guard():
        win=prop(x.XDefaultRootWindow(display),b"_NET_ACTIVE_WINDOW")
        require(win and prop(win,b"_NET_WM_PID")==identity[0],"窗口已变化，取消输入")
        require(editor.getState().contains(api.StateType.FOCUSED),"输入框已失焦")
    def chord(key):
        guard()
        codes=[x.XKeysymToKeycode(display,x.XStringToKeysym(k)) for k in (b"Control_L",key)]
        require(all(codes),"键盘映射不可用")
        for k in codes:xt.XTestFakeKeyEvent(display,k,1,0)
        for k in reversed(codes):xt.XTestFakeKeyEvent(display,k,0,0)
        x.XFlush(display)
    def pump():
        end=time.monotonic()+.4
        while time.monotonic()<end:
            while Gtk.events_pending():Gtk.main_iteration_do(False)
            time.sleep(.01)
    clipboard=Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
    old=clipboard.wait_for_text()
    targets=clipboard.wait_for_targets()
    require(old is not None or not targets[0],"剪贴板中有非文字内容，未改变")
    try:
        guard()
        clipboard.set_text(text,-1)
        pump()
        chord(b"a")
        if text:chord(b"v")
        else:
            guard()
            key=x.XKeysymToKeycode(display,x.XStringToKeysym(b"BackSpace"))
            xt.XTestFakeKeyEvent(display,key,1,0);xt.XTestFakeKeyEvent(display,key,0,0);x.XFlush(display)
        pump()
    finally:
        if old is None:clipboard.clear()
        else:
            clipboard.set_text(old,-1);clipboard.store();pump()
        x.XCloseDisplay(display)


def model_nodes(doc):
    doc.raw.clear_cache()
    return [n for n in walk(doc) if n.getState().contains(backend().StateType.SHOWING)]


def menu_action(node, allowed):
    api=backend()
    options=[i for i in range(api.Action.get_n_actions(node.raw)) if api.Action.get_action_name(node.raw,i) in allowed]
    require(options,"菜单不支持操作")
    index=options[0]
    require(api.Action.do_action(node.raw,index),"菜单未响应")
    time.sleep(.18)


def model_control(view, editor, op, args):
    import re
    api=backend()
    raw=editor.raw
    while raw and raw.get_role_name() not in ("document web","document frame"):
        raw=raw.get_parent()
    doc=Node(raw)
    require(not view["state"]["running"],"请先中断任务再切换模型")
    value=args.get("value")
    def nodes():
        require(doc.name==view["identity"][1],"会话已变化")
        return model_nodes(doc)
    def picker():
        return one([n for n in nodes() if n.getRoleName()=="push button" and
                    (n.name.startswith(("GPT-","gpt-")) or n.name in ("Default","Select effort","选择模型"))],"无法识别模型按钮")
    def open_effort():
        if api.Component.grab_focus(editor.raw):
            api.generate_keyboard_event(9,"",api.KeySynthType.PRESSRELEASE)
        menu_action(picker(),("open","click","press","activate"))
        return nodes()
    result={"rows":[],"fast":None,"level":None}
    effort=open_effort()
    fast=[n for n in effort if n.getRoleName()=="check menu item" and n.name in ("Enable fast mode","Disable fast mode","Enable standard mode","启用快速模式","关闭快速模式")]
    power=[n for n in effort if n.getRoleName()=="menu item" and n.name in ("Power","推理强度")]
    def level_info(node):
        m=re.search(r"(\d+) of (\d+)",node.raw.get_description())
        return [int(m[1]),int(m[2])] if m else None
    if fast:result["fast"]=fast[0].getState().contains(api.StateType.CHECKED)
    if power:result["level"]=level_info(power[0])
    if op=="fast":
        n=one(fast,"快速模式不可用")
        require(type(value)==bool,"快速模式参数无效")
        if result["fast"]!=value:menu_action(n,("check","uncheck","click","select"))
        time.sleep(.35)
        current=[n for n in open_effort() if n.getRoleName()=="check menu item" and n.name in ("Enable fast mode","Disable fast mode","Enable standard mode","启用快速模式","关闭快速模式")]
        require(current and current[0].getState().contains(api.StateType.CHECKED)==value,"快速模式结果未确认")
        result["fast"]=value
        return result
    if op=="level":
        n=one(power,"推理强度不可用");info=level_info(n)
        require(info and type(value)==int and 1<=value<=info[1],"推理强度参数无效")
        require(api.Component.grab_focus(n.raw),"无法聚焦推理强度")
        for _ in range(abs(value-info[0])):
            require(n.getState().contains(api.StateType.FOCUSED),"推理强度控件已失焦")
            api.generate_keyboard_event(0xff53 if value>info[0] else 0xff51,"",api.KeySynthType.SYM)
            time.sleep(.1)
        time.sleep(.35)
        fresh=[n for n in open_effort() if n.getRoleName()=="menu item" and n.name in ("Power","推理强度")]
        result["level"]=level_info(one(fresh,"推理强度确认失败"))
        require(result["level"] and result["level"][0]==value,"推理强度结果未确认")
        return result
    def model_rows():
        select=[n for n in nodes() if n.getRoleName()=="menu item" and n.name in ("Select model","选择模型")]
        if not select:
            open_effort()
            select=[n for n in nodes() if n.getRoleName()=="menu item" and n.name in ("Select model","选择模型")]
        menu_action(one(select,"未找到模型列表"),("select","click","activate"))
        rows=[n for n in nodes() if n.getRoleName()=="radio menu item" and n.name.startswith(("GPT-","gpt-","Default"))]
        require(rows,"模型列表为空")
        return rows
    rows=model_rows()
    if op=="model":
        target=one([n for n in rows if n.name==value and n.getState().contains(api.StateType.ENABLED)],"模型不可用")
        if not target.getState().contains(api.StateType.CHECKED):
            menu_action(target,("check","select","click","activate"))
            rows=model_rows()
        require([n.name for n in rows if n.getState().contains(api.StateType.CHECKED)]==[value],"模型切换未确认")
    result["rows"]=[[n.name,n.getState().contains(api.StateType.CHECKED),n.getState().contains(api.StateType.ENABLED)] for n in rows]
    return result


def run(p):
    op = p["op"]
    rows = [] if p.get("sidebar") and op in ("read","threads","switch_thread") else None
    view, editor, draft, actions, files = snapshot(p.get("identity"), rows)
    state = view["state"]
    pid, title = view["identity"]
    if op in ("models","model","level","fast"):
        try:
            return model_control(view,editor,op,p.get("args",{}))
        finally:
            if backend().Component.grab_focus(editor.raw):
                backend().generate_keyboard_event(9,"",backend().KeySynthType.PRESSRELEASE)
    if op == "read":
        if rows is not None:
            state["sidebarCount"] = len(rows)
            state["activeRows"] = [name for name, _, busy in rows if busy]
        if p.get("quota"):
            state["quota"] = usage(title)
        return view
    if op in ("threads", "switch_thread"):
        require(rows, "请展开 Codex 侧栏和项目")
        names = [name for name, _, _ in rows]
        if op == "threads":
            return {"from": title, "items": [dict(title=n, current=n==title, duplicate=names.count(n)>1) for n in names]}
        dest = p["args"].get("title")
        require(p["args"].get("from")==title and dest!=title and not files and draft in ("","\n"),
                "请核对会话、草稿和附件")
        button = one([b for name,b,_ in rows if name==dest], "目标对话不存在或重名")
        require(button.name.strip()==dest, "列表已变化")
        document=editor.raw
        while document and document.get_role_name() not in ("document web","document frame"):
            document=document.get_parent()
        invoke(button)
        for _ in range(20):
            time.sleep(.12)
            try:
                document.clear_cache_single()
                current_title=document.get_name()
            except Exception:
                current_title=""
            if current_title==dest:
                return {"title":dest}
            require(current_title in ("",title,"ChatGPT","Codex"),"桌面已切换其他对话")
        raise ValueError("切换未确认，请刷新")
    if op in ("send","draft"):
        require(not files and not state["blocked"] and not actions["stop"], "请先处理正在执行的任务或附件")
        text = p["text"]
        base = p.get("args",{}).get("base","")
        require(draft.rstrip("\n")==base, "桌面草稿已变化")
        if draft.rstrip("\n") != text:
            write_text(editor,text,view["identity"])
        for _ in range(8):
            time.sleep(.18)
            _, _, draft, actions, files = snapshot(view["identity"])
            require(not files and not actions["stop"], "任务或附件变化，未点击发送")
            if draft in (text, text+"\n"):
                if op=="draft":
                    return {}
                if actions["send"]:
                    break
        else:
            raise ValueError("未确认草稿，未点击发送")
    button = one(actions[op], "操作按钮不可用或不唯一")
    invoke(button)
    for _ in range(8):
        time.sleep(.2)
        current, _, draft, _, _ = snapshot(None if op=="send" else view["identity"])
        if current["identity"]!=view["identity"]:
            require(op=="send" and current["identity"][0]==view["identity"][0] and
                    text in current["state"]["turns"][0]["a"],"对话已变化，提交结果需核对")
        if op == "stop" and not current["state"]["running"]:
            return {}
        if op == "send" and draft in ("","\n") and (current["state"]["running"] or current["state"]["turns"] != view["state"]["turns"]):
            return {}
    raise ValueError("操作结果未确认，请检查桌面，勿重复提交")


if __name__ == "__main__":
    try:
        request=json.load(sys.stdin)
        if hasattr(signal,"alarm"):
            signal.alarm(25 if request.get("op")=="read" else 16)
        print(json.dumps(run(request)))
    except ValueError as e:
        print(json.dumps({"error": str(e)}))
    except Exception as e:
        print(json.dumps({"error": "AT-SPI 读取失败，请检查桌面及依赖 " + type(e).__name__}))


import unittest
from unittest.mock import Mock, patch
from src import desktop as d


class Controls(unittest.TestCase):
    def setUp(self):
        self.btn = Mock()
        self.api=Mock()
        action = self.api.Action
        self.api.EditableText.set_text_contents.return_value=True
        action.get_n_actions.return_value = 1
        action.get_action_name.return_value = "click"
        self.click = action.do_action
        self.editor = Mock()
        self.editor.raw.get_role_name.return_value="document web"
        self.editor.raw.get_name.return_value="other"
        self.scan = Mock()
        for p in (patch.object(d,"backend",return_value=self.api),patch.object(d, "snapshot", self.scan), patch.object(d.time, "sleep")):
            p.start()
            self.addCleanup(p.stop)

    def frame(self, text="", busy=False, files=False):
        view = dict(identity=[1,"chat"], state=dict(running=busy,blocked=bool(text or files)))
        return view,self.editor,text,dict(send=[self.btn],stop=[self.btn] if busy else []),files

    def test_send(self):
        self.scan.side_effect = [self.frame(),self.frame("test"),self.frame(busy=True)]
        d.run(dict(op="send",text="test"))
        self.click.assert_called_once_with(self.btn.raw,0)

    def test_stop(self):
        self.scan.side_effect = [self.frame(busy=True),self.frame()]
        d.run(dict(op="stop"))
        self.click.assert_called_once_with(self.btn.raw,0)

    def test_draft(self):
        self.scan.return_value = self.frame("local")
        self.assertRaises(ValueError,d.run,dict(op="send",text="test"))
        self.editor.raw.set_text_contents.assert_not_called()

    def test_attachment_race(self):
        self.scan.side_effect = [self.frame(),self.frame("test",files=True)]
        self.assertRaises(ValueError,d.run,dict(op="send",text="test"))
        self.click.assert_not_called()


    def test_draft_only(self):
        self.scan.side_effect = [self.frame(),self.frame("text")]
        d.run(dict(op="draft",text="text"))
        self.click.assert_not_called()

    def test_switch_and_verify(self):
        def scan(expected, rows=None):
            v = self.frame(busy=True)
            if rows is not None:
                self.btn.name = "other"
                rows.append(("other",self.btn,True))
            else:
                v[0]["identity"]=[1,"other"]
            return v
        self.scan.side_effect = scan
        self.assertEqual(d.run(dict(op="switch_thread",sidebar=True,
            args={"from":"chat","title":"other"})),{"title":"other"})
        self.click.assert_called_once_with(self.btn.raw,0)

    def test_duplicate(self):
        def scan(expected, rows=None):
            rows.extend([("other",self.btn,False)]*2)
            return self.frame()
        self.scan.side_effect = scan
        self.assertRaises(ValueError,d.run,dict(op="switch_thread",sidebar=True,
            args={"from":"chat","title":"other"}))
        self.click.assert_not_called()

    def test_usage(self):
        import tempfile, os, json
        from pathlib import Path
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ,CODEX_HOME=tmp):
            idx=Path(tmp)/"session_index.jsonl"
            folder=Path(tmp)/"sessions/2026/01/01"
            folder.mkdir(parents=True)
            idx.write_text(json.dumps(dict(id="a"*36,thread_name="test")))
            log=folder/("x-"+"a"*36+".jsonl")
            log.write_text(json.dumps(dict(payload=dict(type="token_count",
                info=dict(model_context_window=200,last_token_usage=dict(total_tokens=51)),
                rate_limits=dict(primary=dict(used_percent=30,resets_at=123,window_minutes=300))))))
            self.assertEqual(d.usage("test")["context"],149)
            self.assertEqual(d.usage("test")["windows"][0]["remaining"],70)
            self.assertIsNone(d.usage("other"))

class AccessibleText(unittest.TestCase):
    def test_empty_prosemirror_ignores_css_placeholder(self):
        def raw(text,children=(),attrs=None):
            n=Mock()
            n.get_child_count.return_value=len(children)
            n.get_child_at_index.side_effect=lambda i:children[i]
            n.get_attributes.return_value=attrs or {}
            n.text=text
            return n
        br=raw(chr(10))
        placeholder=raw("type a message",attrs={"tag":"::before"})
        paragraph=raw(chr(65532)+chr(10),[placeholder,br])
        editor=raw(chr(65532),[paragraph])
        api=Mock();api.Text.get_text.side_effect=lambda n,a,b:n.text
        with patch.object(d,"backend",return_value=api):
            self.assertEqual(d.Node(editor).text(),chr(10))
            self.assertEqual(d.Node(raw("user draft")).text(),"user draft")

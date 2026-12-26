#[test]
#[ignore="local WebView2 fixture only"]
fn webview_screen_off(){
    unsafe{
        use windows::core::w;
        let h=FindWindowW(None,w!("Anywhere-WebView-Fixture-183")).unwrap();
        let mut pid=0;
        GetWindowThreadProcessId(h,Some(&mut pid));
        assert_eq!(pid,std::env::var("WV_PID").unwrap().parse::<u32>().unwrap());
        assert!(IsWindowVisible(h).as_bool());
        CoInitializeEx(None,COINIT_MULTITHREADED).ok().unwrap();
        let u:IUIAutomation=CoCreateInstance(&CUIAutomation8,None,CLSCTX_INPROC_SERVER).unwrap();
        let observe=||{
            for _ in 0..5 {
                match inspect(&u,h,true) {
                    Err(e) if e.code().0 as u32 == 0x80040201 => thread::sleep(Duration::from_millis(90)),
                    other=>return other.unwrap()
                }
            }
            inspect(&u,h,true).unwrap()
        };
        let view=observe();
        println!("fixture documents={} model={} edits={} actions={} draft={}",view["documents"],view["model"],view["edit_candidates"],view["actions"],view["draft"]);
        assert_eq!(view["title"],"Anywhere-Test-UIA-183");
        let t=Target{pid,hwnd:format!("{:p}",h.0),title:view["title"].as_str().unwrap().into(),question:view["turn"]["question"].as_str().unwrap().into()};
        assert_eq!(view["draft"],"\n","reproduce a blank ProseMirror paragraph");
        let rows=sidebar::sidebar_window(&u,h,&t,None,&||true).unwrap();
        assert_eq!(rows["items"].as_array().unwrap().len(),2);
        assert!(sidebar::sidebar_window(&u,h,&t,Some("项目"),&||true).is_err());
        let changed=sidebar::sidebar_window(&u,h,&t,Some("另一个会话"),&||true).unwrap();
        let other=t.switched("另一个会话".into(),changed["question"].as_str().unwrap().into());
        assert_eq!(observe()["title"],"另一个会话");
        sidebar::sidebar_window(&u,h,&other,Some(&t.title),&||true).unwrap();
        assert_eq!(observe()["title"],t.title);
        println!("sidebar list, project rejection and round trip passed");
        if std::env::var_os("ANYWHERE_SIDEBAR_ONLY").is_some() {CoUninitialize();return;}
        use windows::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
        #[repr(C)]
        struct Event{guid:windows::core::GUID,n:u32,state:u32}
        let event=Event{guid:GUID_SESSION_DISPLAY_STATUS,n:4,state:0};
        display_power::receive(WPARAM(PBT_POWERSETTINGCHANGE as usize),LPARAM(&event as *const _ as isize));
        assert!(background_input());
        let send=|msg:&str,files:&[String]|{
            let r=deliver_controls(Access::Mobile(&||true,false),&t,msg,true,Some(""),files,None,&u,h);
            println!("send result={r:?}");
            println!("{:?}", models::nodes(&u,&u.ElementFromHandle(h).unwrap()).unwrap().iter().map(|(_,_,n,_)|n).collect::<Vec<_>>());
            r.unwrap();
            thread::sleep(Duration::from_millis(850));
            let observe=||{
            for _ in 0..5 {
                match inspect(&u,h,true) {
                    Err(e) if e.code().0 as u32 == 0x80040201 => thread::sleep(Duration::from_millis(90)),
                    other=>return other.unwrap()
                }
            }
            inspect(&u,h,true).unwrap()
        };
        let view=observe();
            assert!(blank(view["draft"].as_str().unwrap()));
        };
        send("first",&[]);
        send("第二次",&[]);
        let o=models::run(t.clone(),models::Action::Panel).unwrap();
        assert_eq!(o.rows.len(),2);
        println!("levels {:?}",o.level);
        assert_eq!(o.level,Some((2,4)));
        models::run(t.clone(),models::Action::Level(4)).unwrap();
        println!("level 4 ok");
        for label in ["GPT-Test B","GPT-Test A"]{
            models::run(t.clone(),models::Action::Select(label.into())).unwrap();
            assert_eq!(observe()["model"],label);
            println!("model {label} ok");
        }
        let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("fixture.png");
        attachments::paste_many(t.clone(),&[path.to_str().unwrap().into()],&||true).unwrap();
        thread::sleep(Duration::from_millis(1800));
        let files=observe()["files"].clone();
        assert_eq!(files,json!(["fixture.png"]));
        send("image",&["fixture.png".to_string()]);
        let path2=path.with_file_name("截图 2.png");
        attachments::paste_many(t.clone(),&[path.to_str().unwrap().into(),path2.to_str().unwrap().into()],&||true).unwrap();
        let submit=|msg:&str,names:&[String]|deliver_controls(Access::Mobile(&||true,false),&t,msg,true,Some(""),names,None,&u,h);
        assert!(submit("wrong",&["fixture.png".into()]).is_err());
        send("",&["fixture.png".into(),"截图 2.png".into()]);
        assert!(submit("race",&[]).is_err());
        assert_eq!(observe()["draft"],"desktop edit");
        let root=u.ElementFromHandle(h).unwrap();
        let els=models::nodes(&u,&root).unwrap();
        assert!(els.iter().any(|(_,k,n,_)|*k==UIA_TextControlTypeId&&n=="4"));
        println!("four submissions confirmed including image-only pair, concurrent edit preserved");
    }
}

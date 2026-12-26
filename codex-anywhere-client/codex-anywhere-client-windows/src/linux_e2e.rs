use super::*;
use std::{thread,time::{Duration,Instant}};
fn read(pair:&Pair)->Value{
 let until=Instant::now()+Duration::from_secs(30);
 loop{
 let (code,v)=pair.call(json!({"op":"read","rev":0})).expect("transport");
 if code==200 && v["state"]["loading"]!=true{return v}
 assert!(Instant::now()<until,"read status {code}");
 thread::sleep(Duration::from_millis(400));
 }
}
fn action(pair:&Pair,op:&str,text:Option<&str>){
 let v=read(pair);
 let (code,result)=pair.call(json!({"op":op,"rev":v["rev"],"nonce":v["nonce"],"text":text,"args":{"base":""}})).expect("transport");
 assert_eq!(code,200,"action status {code}, error={}",result["error"]);
}
#[test]
#[ignore="explicit live Ubuntu desktop test, requires LINUX_PAIR"]
fn live_linux_roundtrip(){
 let pair=Pair::parse(&std::env::var("LINUX_PAIR").expect("pair env")).expect("pair format");
 let v=read(&pair);
 assert_eq!(v["state"]["title"],"Confirm Linux connection");
 assert_eq!(v["state"]["blocked"],false);
 assert_eq!(v["state"]["running"],false);
 assert!(v["state"]["draft"].as_str().unwrap_or("").trim().is_empty());
 println!("Windows transport connected to Linux");
 action(&pair,"send",Some("Connectivity probe. Reply with the lowercase word obtained from WINDOWS-LINUX-ACK."));
 let until=Instant::now()+Duration::from_secs(60);
 loop{
 let v=read(&pair);
 if v["state"]["running"]==false && v["state"]["turns"][0]["a"].as_str().is_some_and(|s|s.contains("windows-linux-ack")){
 println!("Windows send and streamed reply confirmed");break;
 }
 assert!(Instant::now()<until,"reply not confirmed");
 thread::sleep(Duration::from_millis(500));
 }
 action(&pair,"send",Some("Interruption test only. Output numbers from 1 to 5000, one per line. Do not use tools."));
 let until=Instant::now()+Duration::from_secs(20);
 loop{
 let v=read(&pair);
 if v["state"]["running"]==true{break}
 assert!(Instant::now()<until,"generation not observed");
 thread::sleep(Duration::from_millis(200));
 }
 let live=read(&pair);
 println!("Running markers {}",live["state"]["activeRows"].as_array().map_or(0,Vec::len));
 let (status,listed)=pair.call(json!({"op":"threads","rev":live["rev"],"nonce":live["nonce"]})).unwrap();
 assert_eq!(status,200);
 let current=live["state"]["title"].as_str().unwrap().to_owned();
 let other=listed["result"]["items"].as_array().unwrap().iter().find(|r|r["title"]!=current&&r["duplicate"]!=true).unwrap()["title"].as_str().unwrap().to_owned();
 for (from,to) in [(&current,&other),(&other,&current)]{
     let now=read(&pair);
     let (status,result)=pair.call(json!({"op":"switch_thread","rev":now["rev"],"nonce":now["nonce"],"args":{"from":from,"title":to}})).unwrap();
     assert_eq!(status,200,"switch error {}",result["error"]);
     assert_eq!(read(&pair)["state"]["title"],to.as_str());
 }
 println!("Windows switched away and returned");
 let now=read(&pair);
 if now["state"]["running"]==true{ action(&pair,"stop",None); }
 assert_eq!(read(&pair)["state"]["running"],false);
 println!("Windows stop confirmed; Linux is idle");
}

#[test]
#[ignore="explicit live Ubuntu queue test"]
fn live_linux_queue(){
 let pair=Pair::parse(&std::env::var("LINUX_PAIR").expect("pair env")).unwrap();
 let v=read(&pair);
 assert_eq!(v["state"]["title"],"Confirm Linux connection");
 assert_eq!(v["state"]["running"],false);
 assert!(v["outbox"]["items"].as_array().unwrap().is_empty());
 action(&pair,"send",Some("Queue integration test. Output integers from 1 to 5000, one per line. Do not use tools."));
 let v=read(&pair);
 let prompt="Queued connectivity probe. Reply with the lowercase word obtained from QUEUE-LINUX-ACK.";
 let (status,out)=pair.call(json!({"op":"queue","rev":v["rev"],"nonce":v["nonce"],"text":prompt,"args":{"text":prompt,"base":""}})).unwrap();
 assert_eq!(status,200,"queue error {}",out["error"]);
 assert_eq!(out["outbox"]["items"].as_array().unwrap().len(),1);
 println!("Queue accepted once");
 action(&pair,"stop",None);
 let until=Instant::now()+Duration::from_secs(70);
 loop{
 let v=read(&pair);
 let text=v["state"]["turns"][0]["a"].as_str().unwrap_or("");
 if v["outbox"]["items"].as_array().is_some_and(Vec::is_empty) && v["state"]["running"]==false && text.contains("queue-linux-ack"){
     assert_eq!(text.matches("Queued connectivity probe.").count(),1);
     println!("Queue delivered once after stop; reply and empty queue confirmed");break;
 }
 assert!(v["outbox"]["error"].is_null(),"queue error {}",v["outbox"]["error"]);
 assert!(Instant::now()<until,"queued reply not observed");
 thread::sleep(Duration::from_millis(500));
 }
}

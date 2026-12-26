use codex_anywhere::probe;
fn main() {
    let report = probe::live();
    let u = &report["windows"][0]["uia"];
    let turns = u["turns"].as_array().expect("turns");
    println!("visible {} away {}", turns.len(), u["away"]);
    for (i, t) in turns.iter().enumerate().rev().take(5) {
        let Some(q) = t["question"].as_str() else {
            continue;
        };
        let groups = &t["commands"];
        println!(
            "{} qlen={} groups={} summary={}",
            i,
            q.len(),
            groups.as_array().map_or(0, Vec::len),
            t["reply"].as_str().is_some_and(|r| r.contains("用时 "))
        );
        if std::env::var("CHECK_GROUP").ok().as_deref() == Some(&i.to_string()) {
            for j in 0..3 {
                let r = probe::read_commands(
                    u["pictureWindow"].as_u64().unwrap() as usize,
                    u["title"].as_str().unwrap(),
                    q,
                    Some(j),
                );
                println!(
                    "group {} result {:?}",
                    j,
                    r.map(|v| v
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|g| g[1].as_array().map_or(0, Vec::len))
                        .collect::<Vec<_>>())
                );
            }
        }
    }
}

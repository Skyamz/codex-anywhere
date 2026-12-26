use codex_anywhere::probe::{live, models, target};
fn main() {
    let t = target(&live()).expect("open conversation");
    for i in 1..=5 {
        match models::run(t.clone(), models::Action::Panel) {
            Ok(o) => println!(
                "{}: {:?}, fast={:?}, level={:?}",
                i,
                o.rows.len(),
                o.fast,
                o.level
            ),
            Err(e) => println!("{}: {}", i, e),
        }
    }
}

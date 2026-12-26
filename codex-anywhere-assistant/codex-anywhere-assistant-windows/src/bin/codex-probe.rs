fn main() {
    let report = codex_anywhere::probe::run();
    println!("{report}");
    if report.get("error").is_some() {
        std::process::exit(1)
    }
    if report["found"] != true {
        std::process::exit(2)
    }
}

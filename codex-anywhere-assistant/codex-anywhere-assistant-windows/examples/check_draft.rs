fn main() {
    println!("locked={:?}", codex_anywhere::probe::session_locked());
    let v = codex_anywhere::probe::live();
    let u = &v["windows"][0]["uia"];
    println!(
        "draft(len,canonical,cr,lf)={:?} running={} away={} files={:?}",
        u["draft"].as_str().map(|d| (
            d.chars().count(),
            codex_anywhere::probe::sync_text(d).chars().count(),
            d.contains('\r'),
            d.ends_with('\n')
        )),
        codex_anywhere::probe::responding(u),
        u["away"],
        u["files"].as_array().map(|a| a.len())
    );
}

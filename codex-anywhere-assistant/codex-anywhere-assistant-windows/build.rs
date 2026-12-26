#[path = "src/background.rs"]
mod background;
use std::{env, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=src/background.rs");
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/codex-anywhere.ico");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let target = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let file = out.join("icon.res");
        assert!(background::command("rc.exe")
            .args(["/nologo", "/fo"])
            .arg(&file)
            .arg("assets/app.rc")
            .status()
            .expect("Windows SDK rc.exe required")
            .success());
        file
    } else {
        let file = out.join("icon.o");
        let mut cmd =
            background::command(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()));
        // This resource contains no macros. The bundled Windows linker lacks cc1.
        if cfg!(windows) {
            cmd.args(["--preprocessor=cmd.exe /d /c type", "-i", r"assets\app.rc"]);
        } else {
            cmd.args(["-i", "assets/app.rc"]);
        }
        assert!(cmd
            .args(["-O", "coff", "-o"])
            .arg(&file)
            .status()
            .expect("MinGW windres required")
            .success());
        file
    };
    println!(
        "cargo:rustc-link-arg-bin=codex-anywhere={}",
        target.display()
    );
}

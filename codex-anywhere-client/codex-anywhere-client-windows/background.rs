use std::{ffi::OsStr, process::Command};

// GUI apps and GUI-subsystem test binaries may have no console to inherit.
// A console child must never request a fresh Windows Terminal in that case.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

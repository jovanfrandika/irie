//! Copying text to the system clipboard.

use anyhow::{Context, Result, bail};
use std::io::Write;
use std::process::{Command, Stdio};

pub fn copy(text: &str) -> Result<()> {
    if cfg!(target_os = "macos") {
        // pbcopy reads its input in the locale's encoding.
        let mut cmd = Command::new("/usr/bin/pbcopy");
        cmd.env("LC_ALL", "en_US.UTF-8");
        feed(cmd, text.as_bytes())
    } else if cfg!(windows) {
        let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        feed(Command::new("clip.exe"), &utf16)
    } else {
        bail!("not supported on this system")
    }
}

fn feed(mut cmd: Command, bytes: &[u8]) -> Result<()> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    child.stdin.take().context("no stdin")?.write_all(bytes)?;
    if !child.wait()?.success() {
        bail!("the clipboard command failed");
    }
    Ok(())
}

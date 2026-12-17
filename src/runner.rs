//! Spawning commands and measuring wall time, CPU time and peak memory of one run.

use anyhow::{bail, Context, Result};
use std::process::{Command, Stdio};
use std::time::Instant;

/// How commands are executed.
#[derive(Debug, Clone)]
pub enum Exec {
    /// Run through a shell: `<shell> -c <command>` (`cmd /C` on Windows).
    Shell(String),
    /// Split the command into words and execute it directly.
    Direct,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Measurement {
    pub wall: f64,
    pub user: Option<f64>,
    pub system: Option<f64>,
    pub max_rss: Option<u64>,
    pub exit_code: Option<i32>,
}

impl Measurement {
    pub fn success(&self) -> bool {
        self.exit_code == Some(0)
    }
}

/// Whether peak-memory measurement is available on this platform.
pub fn memory_supported() -> bool {
    cfg!(unix)
}

pub fn build_command(exec: &Exec, command: &str) -> Result<Command> {
    match exec {
        Exec::Shell(shell) => {
            let mut c = Command::new(shell);
            if cfg!(windows) && shell.to_ascii_lowercase().contains("cmd") {
                c.arg("/C");
            } else {
                c.arg("-c");
            }
            c.arg(command);
            Ok(c)
        }
        Exec::Direct => {
            let words = crate::split_words(command).map_err(anyhow::Error::msg)?;
            let Some((prog, args)) = words.split_first() else {
                bail!("empty command");
            };
            let mut c = Command::new(prog);
            c.args(args);
            Ok(c)
        }
    }
}

/// Run a command once and measure it.
pub fn run_once(exec: &Exec, command: &str, show_output: bool) -> Result<Measurement> {
    let mut cmd = build_command(exec, command)?;
    cmd.stdin(Stdio::null());
    if show_output {
        cmd.stdout(Stdio::inherit()).stderr(Stdio::inherit());
    } else {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let start = Instant::now();
    let child = cmd.spawn().with_context(|| format!("failed to start: {command}"))?;
    wait_measure(child, start)
}

#[cfg(unix)]
fn wait_measure(child: std::process::Child, start: Instant) -> Result<Measurement> {
    let pid = child.id() as libc::pid_t;
    let mut status: libc::c_int = 0;
    // SAFETY: rusage is plain-old-data; zeroed is a valid initial value.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: wait4 on our own child's pid with valid pointers. Using wait4 instead of
        // Child::wait gives us the rusage (CPU time and peak RSS) of exactly this child,
        // including descendants it waited for.
        let r = unsafe { libc::wait4(pid, &mut status, 0, &mut usage) };
        if r == pid {
            break;
        }
        let err = std::io::Error::last_os_error();
        if err.kind() != std::io::ErrorKind::Interrupted {
            return Err(err).context("wait4 failed");
        }
    }
    let wall = start.elapsed().as_secs_f64();
    // The child has been reaped by wait4; dropping the handle does not wait again.
    drop(child);
    let tv = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    // ru_maxrss is in kilobytes on Linux/BSD and in bytes on macOS.
    let rss_mult: u64 = if cfg!(any(target_os = "macos", target_os = "ios")) { 1 } else { 1024 };
    let exit_code = if libc::WIFEXITED(status) { Some(libc::WEXITSTATUS(status)) } else { None };
    Ok(Measurement {
        wall,
        user: Some(tv(usage.ru_utime)),
        system: Some(tv(usage.ru_stime)),
        max_rss: Some(usage.ru_maxrss.max(0) as u64 * rss_mult),
        exit_code,
    })
}

#[cfg(not(unix))]
fn wait_measure(mut child: std::process::Child, start: Instant) -> Result<Measurement> {
    // Peak memory and CPU time are not measured on this platform (reported as "n/a").
    let status = child.wait().context("wait failed")?;
    Ok(Measurement {
        wall: start.elapsed().as_secs_f64(),
        user: None,
        system: None,
        max_rss: None,
        exit_code: status.code(),
    })
}

/// Run an auxiliary (prepare/cleanup) command; fails if it exits non-zero.
pub fn run_aux(exec: &Exec, command: &str, what: &str) -> Result<()> {
    let mut cmd = build_command(exec, command)?;
    let status = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .status()
        .with_context(|| format!("failed to start {what} command: {command}"))?;
    if !status.success() {
        bail!("{what} command failed ({status}): {command}");
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn measures_exit_code_and_memory() {
        let m = run_once(&Exec::Shell("sh".into()), "exit 3", false).unwrap();
        assert_eq!(m.exit_code, Some(3));
        assert!(m.wall > 0.0);
        let m = run_once(&Exec::Direct, "true", false).unwrap();
        assert!(m.success());
        assert!(m.max_rss.unwrap() > 0);
    }

    #[test]
    fn peak_rss_reflects_allocation() {
        if std::process::Command::new("python3").arg("-c").arg("1").status().is_err() {
            return; // python3 not installed; skip
        }
        let small = run_once(&Exec::Direct, "python3 -c pass", false).unwrap();
        let big = run_once(
            &Exec::Direct,
            "python3 -c \"b = bytearray(200*1024*1024); b[::4096] = b'x' * len(b[::4096])\"",
            false,
        )
        .unwrap();
        assert!(big.success());
        let diff = big.max_rss.unwrap() as i64 - small.max_rss.unwrap() as i64;
        assert!(diff > 150 * 1024 * 1024, "diff was {diff}");
    }
}

//! Install the `lyricq` command line tool that ships next to the app (no Tauri types here).
//!
//! The app copies its own CLI into a per-user folder and records the copy's hash in a receipt.
//! A `lyricq` that does not match the receipt was put there by someone else (Homebrew, cargo, a
//! manual copy) and is only replaced when the user confirms, and never removed.
use crate::ops::Result;
use lyricq_core::models::sha256_file;
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

pub const EXE: &str = if cfg!(windows) {
    "lyricq.exe"
} else {
    "lyricq"
};

pub struct Paths {
    /// CLI shipped with the app.
    pub bundled: PathBuf,
    /// Where it is installed.
    pub dest: PathBuf,
    /// Record of what the app installed.
    pub receipt: PathBuf,
}

impl Paths {
    /// `home` and `local_data` are the user's folders, `app_data` the app's own.
    pub fn new(home: &Path, local_data: &Path, app_data: &Path) -> Result<Self> {
        let exe = std::env::current_exe().map_err(|e| format!("cannot locate the app: {e}"))?;
        let dir = if cfg!(windows) {
            local_data.join("Programs").join("LyricQ").join("bin")
        } else {
            home.join(".local").join("bin")
        };
        Ok(Self {
            // Tauri puts external binaries next to the app's executable; so does cargo.
            bundled: exe.with_file_name(EXE),
            dest: dir.join(EXE),
            receipt: app_data.join("cli-install.json"),
        })
    }
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    path: PathBuf,
    sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Nothing at the destination.
    Missing,
    /// Installed by the app and identical to the bundled CLI.
    Current,
    /// Installed by the app, but the app now ships another build.
    Outdated,
    /// Something the app did not install.
    Foreign,
}

#[derive(Serialize)]
pub struct Status {
    pub state: State,
    /// Version the app ships; `None` when this build has no CLI next to it.
    pub bundled_version: Option<String>,
    pub installed_version: Option<String>,
    pub dest: PathBuf,
    /// The destination folder is on the terminal's `PATH`.
    pub on_path: bool,
    /// Command that adds the folder to `PATH`; `None` on Windows.
    pub path_command: Option<String>,
    /// Another `lyricq` on `PATH`, and whether a terminal finds it before ours.
    pub other: Option<PathBuf>,
    pub other_first: bool,
}

pub fn state(p: &Paths) -> Result<State> {
    if std::fs::symlink_metadata(&p.dest).is_err() {
        return Ok(State::Missing);
    }
    let receipt: Option<Receipt> = std::fs::read(&p.receipt)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    // A link is never ours: the app writes a plain file.
    let is_file = std::fs::symlink_metadata(&p.dest).is_ok_and(|m| m.is_file());
    let Some(receipt) = receipt.filter(|r| is_file && r.path == p.dest) else {
        return Ok(State::Foreign);
    };
    let installed = sha256_file(&p.dest).map_err(|e| e.to_string())?;
    if installed != receipt.sha256 {
        return Ok(State::Foreign);
    }
    Ok(match sha256_file(&p.bundled) {
        Ok(h) if h != installed => State::Outdated,
        _ => State::Current,
    })
}

pub fn status(p: &Paths) -> Result<Status> {
    let state = state(p)?;
    let dir = p.dest.parent().unwrap_or(Path::new("."));
    let path = terminal_path();
    let (other, other_first) = find_other(&path, &p.dest);
    Ok(Status {
        state,
        // Both come from the same workspace version. Do not run it to ask: in a downloaded app
        // macOS blocks the quarantined file, and the CLI would look missing.
        bundled_version: p
            .bundled
            .is_file()
            .then(|| env!("CARGO_PKG_VERSION").to_string()),
        installed_version: (state != State::Missing)
            .then(|| version_of(&p.dest))
            .flatten(),
        dest: p.dest.clone(),
        on_path: path.iter().any(|d| d == dir),
        path_command: path_command(&std::env::var("SHELL").unwrap_or_default()),
        other,
        other_first,
    })
}

/// Copy the bundled CLI to the destination. `replace` allows overwriting a foreign file.
pub fn install(p: &Paths, replace: bool) -> Result<()> {
    if !p.bundled.is_file() {
        return Err("this build of the app does not include the command line tool".into());
    }
    if state(p)? == State::Foreign && !replace {
        return Err(format!(
            "{} exists and was not installed by LyricQ",
            p.dest.display()
        ));
    }
    let dir = p.dest.parent().ok_or("invalid destination")?;
    let fail = |what: &Path, e: std::io::Error| format!("cannot write {}: {e}", what.display());
    std::fs::create_dir_all(dir).map_err(|e| fail(dir, e))?;
    // Write next to the destination and rename, so an interrupted copy never leaves a broken
    // command and a running one is not modified in place.
    let tmp = dir.join(format!(".lyricq-install-{}{}", std::process::id(), EXE));
    let copy = || -> Result<String> {
        // Copy the bytes only. `fs::copy` would also carry over macOS's quarantine mark from a
        // downloaded app, and the command would be blocked although the app itself was approved.
        let mut from = std::fs::File::open(&p.bundled).map_err(|e| fail(&tmp, e))?;
        let mut to = std::fs::File::create(&tmp).map_err(|e| fail(&tmp, e))?;
        std::io::copy(&mut from, &mut to).map_err(|e| fail(&tmp, e))?;
        drop(to);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| fail(&tmp, e))?;
        }
        if version_of(&tmp).is_none() {
            return Err("the copied command line tool does not start; nothing was changed".into());
        }
        let sha = sha256_file(&tmp).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p.dest).map_err(|e| fail(&p.dest, e))?;
        Ok(sha)
    };
    let sha256 = copy().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    let receipt = Receipt {
        path: p.dest.clone(),
        sha256,
    };
    if let Some(d) = p.receipt.parent() {
        std::fs::create_dir_all(d).map_err(|e| fail(d, e))?;
    }
    let json = serde_json::to_vec_pretty(&receipt).map_err(|e| e.to_string())?;
    std::fs::write(&p.receipt, json).map_err(|e| fail(&p.receipt, e))
}

/// Remove the CLI if the app installed it.
pub fn uninstall(p: &Paths) -> Result<()> {
    match state(p)? {
        State::Missing => {}
        State::Foreign => {
            return Err(format!(
                "{} was not installed by LyricQ, so it was left alone",
                p.dest.display()
            ))
        }
        State::Current | State::Outdated => std::fs::remove_file(&p.dest)
            .map_err(|e| format!("cannot remove {}: {e}", p.dest.display()))?,
    }
    let _ = std::fs::remove_file(&p.receipt);
    Ok(())
}

/// `lyricq 0.1.0` → `0.1.0`; `None` when it is missing or does not run.
fn version_of(exe: &Path) -> Option<String> {
    if !exe.is_file() {
        return None;
    }
    let mut cmd = Command::new(exe);
    cmd.arg("--version");
    let out = output_within(cmd, Duration::from_secs(10))?;
    out.trim().strip_prefix("lyricq ").map(str::to_string)
}

/// Folders on the `PATH` a new terminal would have. An app started from the macOS Dock or a Linux
/// desktop does not inherit it, so ask the login shell; when started from a terminal, ours is it.
fn terminal_path() -> Vec<PathBuf> {
    let own = std::env::var_os("PATH").unwrap_or_default();
    let shell = std::env::var_os("SHELL").filter(|s| !s.is_empty());
    let asked = match shell {
        Some(shell) if cfg!(unix) && !std::io::stdin().is_terminal() => {
            let mut cmd = Command::new(shell);
            // `env` prints PATH the same way whatever the shell's own syntax is.
            cmd.args(["-ilc", "/usr/bin/env"]);
            output_within(cmd, Duration::from_secs(5)).and_then(|o| {
                o.lines()
                    .rev()
                    .find_map(|l| l.strip_prefix("PATH=").map(Into::into))
            })
        }
        _ => None,
    };
    std::env::split_paths(&asked.unwrap_or(own)).collect()
}

/// Start `cmd`, waiting a moment if its file is still busy. Linux refuses to run a file that is open
/// for writing, and a process started by another thread while we copied the CLI holds on to our
/// handle for an instant.
fn spawn(cmd: &mut Command) -> Option<Child> {
    for _ in 0..100 {
        match cmd.spawn() {
            Err(e) if e.kind() == ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(20));
            }
            started => return started.ok(),
        }
    }
    None
}

/// Stdout of `cmd` if it succeeds in time; a shell startup file can hang.
fn output_within(mut cmd: Command, limit: Duration) -> Option<String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = spawn(&mut cmd)?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stdout, &mut buf);
        let _ = tx.send(buf);
    });
    let out = rx.recv_timeout(limit).ok();
    if out.is_none() {
        let _ = child.kill();
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    out.filter(|_| ok)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// First `lyricq` on `path` other than `dest`, and whether it comes before `dest`'s folder.
fn find_other(path: &[PathBuf], dest: &Path) -> (Option<PathBuf>, bool) {
    let ours = path.iter().position(|d| Some(d.as_path()) == dest.parent());
    let other = path
        .iter()
        .enumerate()
        .find(|(i, d)| Some(*i) != ours && d.join(EXE) != dest && d.join(EXE).is_file());
    match other {
        Some((i, d)) => (Some(d.join(EXE)), ours.is_none_or(|o| i < o)),
        None => (None, false),
    }
}

fn path_command(shell: &str) -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let line = r#"export PATH="$HOME/.local/bin:$PATH""#;
    Some(match shell.rsplit('/').next().unwrap_or("") {
        "fish" => "fish_add_path ~/.local/bin".into(),
        "zsh" => format!("echo '{line}' >> ~/.zshrc"),
        "bash" if cfg!(target_os = "macos") => format!("echo '{line}' >> ~/.bash_profile"),
        "bash" => format!("echo '{line}' >> ~/.bashrc"),
        _ => format!("echo '{line}' >> ~/.profile"),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn script(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn setup(name: &str) -> Paths {
        let d = std::env::temp_dir().join(format!("lyricq-cli-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let p = Paths {
            bundled: d.join("app/lyricq"),
            dest: d.join("home/.local/bin/lyricq"),
            receipt: d.join("data/cli-install.json"),
        };
        script(&p.bundled, "echo lyricq 0.1.0");
        p
    }

    #[test]
    fn install_update_remove() {
        let p = setup("cycle");
        assert_eq!(state(&p).unwrap(), State::Missing);
        install(&p, false).unwrap();
        assert_eq!(state(&p).unwrap(), State::Current);
        assert_eq!(version_of(&p.dest).as_deref(), Some("0.1.0"));

        script(&p.bundled, "echo lyricq 0.2.0");
        assert_eq!(state(&p).unwrap(), State::Outdated);
        install(&p, false).unwrap();
        assert_eq!(state(&p).unwrap(), State::Current);
        assert_eq!(version_of(&p.dest).as_deref(), Some("0.2.0"));

        uninstall(&p).unwrap();
        assert_eq!(state(&p).unwrap(), State::Missing);
        assert!(!p.receipt.exists());
        // Only the command itself was ever left in the folder.
        assert_eq!(
            std::fs::read_dir(p.dest.parent().unwrap()).unwrap().count(),
            0
        );
    }

    #[test]
    fn foreign_files_need_consent_and_are_never_removed() {
        let p = setup("foreign");
        script(&p.dest, "echo lyricq 9.9.9");
        assert_eq!(state(&p).unwrap(), State::Foreign);
        assert!(install(&p, false).unwrap_err().contains("not installed by"));
        assert!(uninstall(&p).is_err());
        assert_eq!(version_of(&p.dest).as_deref(), Some("9.9.9"));

        // A link is replaced, not written through.
        let target = p.dest.with_file_name("elsewhere");
        std::fs::rename(&p.dest, &target).unwrap();
        std::os::unix::fs::symlink(&target, &p.dest).unwrap();
        assert_eq!(state(&p).unwrap(), State::Foreign);
        install(&p, true).unwrap();
        assert_eq!(state(&p).unwrap(), State::Current);
        assert_eq!(version_of(&target).as_deref(), Some("9.9.9"));

        // Replaced behind the app's back: no longer ours.
        script(&p.dest, "echo lyricq 3.0.0");
        assert_eq!(state(&p).unwrap(), State::Foreign);
        assert!(uninstall(&p).is_err());
    }

    #[test]
    fn broken_or_missing_bundle_changes_nothing() {
        let p = setup("broken");
        install(&p, false).unwrap();
        script(&p.bundled, "exit 1");
        assert!(install(&p, false).unwrap_err().contains("does not start"));
        assert_eq!(version_of(&p.dest).as_deref(), Some("0.1.0"));
        assert_eq!(
            std::fs::read_dir(p.dest.parent().unwrap()).unwrap().count(),
            1
        );
        std::fs::remove_file(&p.bundled).unwrap();
        assert!(install(&p, false).unwrap_err().contains("does not include"));
        assert_eq!(state(&p).unwrap(), State::Current);
    }

    #[test]
    fn other_command_on_path() {
        let p = setup("path");
        install(&p, false).unwrap();
        let brew = p.bundled.parent().unwrap().to_path_buf();
        let ours = p.dest.parent().unwrap().to_path_buf();
        let find = |path: &[PathBuf]| find_other(path, &p.dest);
        assert_eq!(find(std::slice::from_ref(&ours)), (None, false));
        let other = Some(brew.join("lyricq"));
        assert_eq!(find(&[brew.clone(), ours.clone()]), (other.clone(), true));
        assert_eq!(find(&[ours, brew.clone()]), (other.clone(), false));
        assert_eq!(find(&[brew]), (other, true));
    }

    #[test]
    fn waits_for_a_file_that_is_still_open_for_writing() {
        let p = setup("busy");
        let open = std::fs::OpenOptions::new()
            .append(true)
            .open(&p.bundled)
            .unwrap();
        let closer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(open);
        });
        assert_eq!(version_of(&p.bundled).as_deref(), Some("0.1.0"));
        closer.join().unwrap();
    }

    #[test]
    fn hanging_command_times_out() {
        let mut cmd = Command::new("/bin/sleep");
        cmd.arg("30");
        let t = std::time::Instant::now();
        assert!(output_within(cmd, Duration::from_millis(100)).is_none());
        assert!(t.elapsed() < Duration::from_secs(5));
    }
}

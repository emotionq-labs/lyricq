//! In-app updates. The app asks the project's GitHub releases for `latest.json`, downloads the
//! package for this system and installs it only when its signature matches the key in
//! `tauri.conf.json`. Nothing is downloaded or installed until the user asks for it.
use crate::ops::Result;
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

/// The update found by the last check, and its package once downloaded and verified.
#[derive(Default)]
pub struct Pending(Mutex<Option<(Update, Option<Vec<u8>>)>>);

#[derive(Serialize)]
pub struct Status {
    /// This copy of the app can update itself.
    pub supported: bool,
    pub current: String,
    /// Newer version, if there is one.
    pub version: Option<String>,
    pub notes: Option<String>,
}

/// Only an installed app may replace itself. Under `cargo run` the updater would treat the whole
/// `target` folder as the app.
fn installed(exe: &Path, bundled: bool) -> bool {
    if cfg!(target_os = "macos") {
        exe.parent().is_some_and(|d| {
            d.ends_with("Contents/MacOS")
                && d.ancestors()
                    .nth(2)
                    .is_some_and(|a| a.extension().is_some_and(|e| e == "app"))
        })
    } else {
        bundled
    }
}

fn supported(app: &AppHandle) -> bool {
    let has_key = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|c| c.get("pubkey")?.as_str())
        .is_some_and(|k| !k.is_empty());
    let bundled = tauri::utils::platform::bundle_type().is_some();
    has_key && std::env::current_exe().is_ok_and(|exe| installed(&exe, bundled))
}

fn message(e: Error) -> String {
    match e {
        Error::ReleaseNotFound => "no release information was found".into(),
        Error::Reqwest(_) => format!("cannot reach the update server ({e})"),
        Error::TargetNotFound(_) | Error::TargetsNotFound(_) => {
            "the new version has no package for this system".into()
        }
        Error::Minisign(_) => "the package's signature is not valid; nothing was installed".into(),
        e => e.to_string(),
    }
}

/// `look` false only reports whether this copy can update itself, without using the network.
pub async fn check(app: AppHandle, look: bool) -> Result<Status> {
    let mut status = Status {
        supported: supported(&app),
        current: app.package_info().version.to_string(),
        version: None,
        notes: None,
    };
    if !status.supported || !look {
        return Ok(status);
    }
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(message)?;
    let found = updater.check().await.map_err(message)?;
    if let Some(u) = &found {
        status.version = Some(u.version.clone());
        status.notes = u.body.clone();
    }
    *app.state::<Pending>().0.lock().unwrap() = found.map(|u| (u, None));
    Ok(status)
}

/// Download the update found by `check`; its signature is verified before it is kept.
pub async fn download(app: AppHandle) -> Result<()> {
    let mut update = match &*app.state::<Pending>().0.lock().unwrap() {
        Some((_, Some(_))) => return Ok(()),
        Some((u, None)) => u.clone(),
        None => return Err("check for updates first".into()),
    };
    // The check's short limit would cut off a large package on a slow line.
    update.timeout = Some(Duration::from_secs(60 * 60));
    let (mut got, mut shown) = (0u64, None);
    let bytes = update
        .download(
            |chunk, total| {
                got += chunk as u64;
                let pct = total.filter(|t| *t > 0).map(|t| (got * 100 / t).min(100));
                if pct != shown {
                    shown = pct;
                    let _ = app.emit("update://progress", pct);
                }
            },
            || {},
        )
        .await
        .map_err(message)?;
    *app.state::<Pending>().0.lock().unwrap() = Some((update, Some(bytes)));
    Ok(())
}

/// Install the downloaded update and restart. On success this does not return.
pub fn install(app: &AppHandle) -> Result<()> {
    // Keep the package if installing fails, so that trying again does not download it again.
    let state = app.state::<Pending>();
    let pending = state.0.lock().unwrap();
    let Some((update, Some(bytes))) = &*pending else {
        return Err("download the update first".into());
    };
    update.install(bytes).map_err(message)?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_installed_app_updates_itself() {
        let app = Path::new("/Applications/LyricQ.app/Contents/MacOS/lyricq-gui");
        let dev = Path::new("/repo/target/release/lyricq-gui");
        if cfg!(target_os = "macos") {
            assert!(installed(app, true));
            assert!(!installed(dev, true));
        } else {
            assert!(installed(dev, true));
            assert!(!installed(dev, false));
        }
    }
}

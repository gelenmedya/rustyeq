//! Installing and updating, through Velopack and GitHub Releases, the way rustyfiles does it.
//!
//! The repository is private for now: without a public release feed the check finds nothing and says nothing.

use std::path::Path;
use std::sync::mpsc::Sender;

use velopack::sources::GithubSource;
use velopack::{UpdateCheck, UpdateManager, VelopackApp};

/// Where releases are published. The owner's repository; correct it here if it moves.
pub const REPO: &str = "https://github.com/gelenmedya/rustyeq";
/// How long after the window opens the one update check of a run is made.
const CHECK_AFTER: std::time::Duration = std::time::Duration::from_secs(5);

/// The first thing `main` does: Velopack's own start-up work (it runs the app briefly during install, update and
/// uninstall, and those runs end inside this call).
pub fn startup() {
    VelopackApp::build().run();
}

/// Whether `exe` is the copy that rustyfiles' add-on store unpacked: `...\rustyfiles-addons\rustyeq\<version>\rustyeq.exe`, or
/// `...\addons\rustyeq\<version>\rustyeq.exe` for a test copy and the portable copy of rustyfiles (its `addons.rs`). Only the
/// folders are looked at, never the file name: a plain `...\addons\rustyeq.exe` is not the store's.
fn runs_as_addon(exe: &Path) -> bool {
    let folders: Vec<String> = exe
        .parent()
        .into_iter()
        .flat_map(|dir| dir.components())
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    folders.windows(2).any(|pair| (pair[0] == "rustyfiles-addons" || pair[0] == "addons") && pair[1] == "rustyeq")
}

/// The store updates an add-on copy (a new version folder beside the old one), so it must not also update itself: two updaters
/// would fight over one copy, and Velopack has no install to update here anyway.
fn is_addon_copy() -> bool {
    std::env::current_exe().is_ok_and(|exe| runs_as_addon(&exe))
}

fn manager() -> Option<UpdateManager> {
    UpdateManager::new(GithubSource::new(REPO, None, false), None, None).ok()
}

/// Looks once for a newer release and downloads it. Sends the new version when it is ready to be started into.
/// No network, no release, a private repository, a copy that was not installed: all end quietly.
pub fn check_in_background(ready: Sender<String>) {
    // no check means no version is ever sent, so the window's "restart into the new version" button never appears either
    if is_addon_copy() {
        return;
    }
    let spawned = std::thread::Builder::new().name("rustyeq-update".into()).spawn(move || {
        std::thread::sleep(CHECK_AFTER);
        let Some(um) = manager() else { return };
        match um.check_for_updates() {
            Ok(UpdateCheck::UpdateAvailable(info)) => match um.download_updates(&info, None) {
                Ok(()) => {
                    let _ = ready.send(info.TargetFullRelease.Version.clone());
                }
                Err(e) => log::warn!("the update could not be downloaded: {e}"),
            },
            Ok(_) => log::info!("no newer release"),
            Err(e) => log::info!("the update check found nothing to read: {e}"),
        }
    });
    if let Err(e) = spawned {
        log::warn!("the update check could not start: {e}");
    }
}

/// Closes the app and starts the downloaded release in its place. Returns only if that could not be arranged.
pub fn restart_into_update() {
    let Some(um) = manager() else { return };
    let Some(asset) = um.get_update_pending_restart() else { return };
    match um.wait_exit_then_apply_updates(&asset, false, true, Vec::<String>::new()) {
        Ok(()) => std::process::exit(0),
        Err(e) => log::warn!("the update could not be applied: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Manual, needs the network and a published, public release: `cargo test -p eq-app --lib installer -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn the_release_feed_answers() {
        let um = manager().expect("an update manager needs an installed copy of the app");
        println!("{:?}", um.check_for_updates().map(|c| matches!(c, UpdateCheck::UpdateAvailable(_))));
    }

    #[test]
    fn the_stores_two_layouts_are_add_on_copies() {
        assert!(runs_as_addon(Path::new(r"C:\Users\u\AppData\Local\rustyfiles-addons\rustyeq\0.2.0\rustyeq.exe")));
        assert!(runs_as_addon(Path::new(r"C:\Users\u\AppData\Local\Test\addons\rustyeq\0.2.0\rustyeq.exe")));
    }

    #[test]
    fn other_places_are_not() {
        // the Velopack install
        assert!(!runs_as_addon(Path::new(r"C:\Users\u\AppData\Local\rustyeq\current\rustyeq.exe")));
        // the word only in the file name
        assert!(!runs_as_addon(Path::new(r"C:\Users\u\AppData\Local\rustyfiles-addons\rustyeq.exe")));
        assert!(!runs_as_addon(Path::new(r"C:\tools\addons\rustyeq.exe")));
        // another add-on's folder
        assert!(!runs_as_addon(Path::new(r"C:\Users\u\AppData\Local\rustyfiles-addons\hypertask\0.1.0\rustyeq.exe")));
    }

    #[test]
    fn a_copy_that_was_not_installed_checks_nothing_and_does_not_panic() {
        // under `cargo test` there is no Velopack install around the executable: the manager cannot be made
        assert!(manager().is_none());
        restart_into_update();
    }
}

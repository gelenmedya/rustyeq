//! Installing and updating, through Velopack and GitHub Releases, the way rustyfiles does it.
//!
//! The repository is private for now: without a public release feed the check finds nothing and says nothing.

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

fn manager() -> Option<UpdateManager> {
    UpdateManager::new(GithubSource::new(REPO, None, false), None, None).ok()
}

/// Looks once for a newer release and downloads it. Sends the new version when it is ready to be started into.
/// No network, no release, a private repository, a copy that was not installed: all end quietly.
pub fn check_in_background(ready: Sender<String>) {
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
    fn a_copy_that_was_not_installed_checks_nothing_and_does_not_panic() {
        // under `cargo test` there is no Velopack install around the executable: the manager cannot be made
        assert!(manager().is_none());
        restart_into_update();
    }
}

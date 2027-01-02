//! Checking for, downloading and installing a newer version (see `crate::update`), as
//! SharePoint Term Store Manager does: at startup, unless Settings › About says not to, and from
//! Settings › About › Check for updates. A newer version is downloaded in the background, then
//! offered; installing it closes the app (after asking about unsaved changes, as closing does),
//! and the launcher replaces the app's files and opens the new version. Or it is installed once
//! the user closes the app, which then stays closed (see `update::install_on_close`).

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::*;
use crate::update::{self, Found, Update};

/// How often the window shows how far a download has got.
const TICK: Duration = Duration::from_millis(400);
/// `update_progress` until the download starts.
const NOT_DOWNLOADING: u8 = u8::MAX;

/// Where the check for a newer version is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum UpdateState {
    /// Not checked in this window.
    #[default]
    Idle,
    Checking,
    /// Downloading the newer version: this percent done.
    Downloading(u8),
    UpToDate,
    /// Downloaded, and waiting to be installed.
    Ready(Update),
    /// Why the check failed.
    Failed(String),
}

impl Editor {
    /// At startup: tidies up after an update, then checks for a newer one, unless Settings says
    /// not to. Only the first window checks: one opened from File › New Window has the same
    /// news.
    pub(super) fn start_updates(&mut self, context: &ComponentContext<Self>) {
        update::clean_up();
        let new_window = std::env::var_os(NEW_WINDOW).is_some();
        if self.options.check_updates && !new_window && self.self_test.is_none() {
            self.check_for_updates(false, context);
        }
    }

    /// Checks GitHub for a newer version and downloads it. `asked`: from Settings, not at
    /// startup. Once a version is downloaded, the button installs it instead.
    pub(super) fn check_for_updates(&mut self, asked: bool, context: &ComponentContext<Self>) {
        match &self.update {
            UpdateState::Checking | UpdateState::Downloading(_) => return,
            UpdateState::Ready(update) if asked => {
                let update = update.clone();
                self.offer_update(update);
                return;
            }
            _ => {}
        }
        self.update = UpdateState::Checking;
        self.update_progress.store(NOT_DOWNLOADING, Ordering::Relaxed);
        let progress = Arc::clone(&self.update_progress);
        self.update_task = Some(context.spawn_background(move |_| {
            let found = update::check_and_download(|percent| {
                progress.store(percent, Ordering::Relaxed);
            });
            Msg::UpdateChecked(asked, found)
        }));
        self.schedule_update_tick(context);
    }

    /// Shows how far the download has got, and comes back while it goes on.
    pub(super) fn update_tick(&mut self, context: &ComponentContext<Self>) {
        if !matches!(
            self.update,
            UpdateState::Checking | UpdateState::Downloading(_)
        ) {
            self.update_tick = None;
            return;
        }
        let percent = self.update_progress.load(Ordering::Relaxed);
        if percent != NOT_DOWNLOADING {
            self.update = UpdateState::Downloading(percent);
        }
        self.schedule_update_tick(context);
    }

    fn schedule_update_tick(&mut self, context: &ComponentContext<Self>) {
        self.update_tick = Some(context.spawn_background(|_| {
            std::thread::sleep(TICK);
            Msg::UpdateTick
        }));
    }

    /// A check finished. A newer version is offered at once, unless something else is being
    /// asked; then the status bar says where to install it from.
    pub(super) fn update_checked(&mut self, asked: bool, found: Result<Found, String>) {
        self.update_task = None;
        self.update_tick = None;
        match found {
            Ok(Found::UpToDate) => self.update = UpdateState::UpToDate,
            Ok(Found::Ready(update)) => {
                self.update = UpdateState::Ready(update.clone());
                if !asked && update::is_scheduled(update.version) {
                    // Chosen before, and not closed since in a way that installed it.
                } else if self.dialog.is_none() {
                    self.offer_update(update);
                } else {
                    self.update_later(&update);
                }
            }
            // Shown in Settings › About (where the user asked, if they did), not over the page:
            // a check at startup that fails is no reason to interrupt.
            Err(error) => {
                crate::log::log!("update check (asked: {asked}): {error}");
                self.update = UpdateState::Failed(error);
            }
        }
    }

    /// Asks whether to install the downloaded version now.
    fn offer_update(&mut self, update: Update) {
        self.dialog = Some(Dialog {
            kind: DialogKind::Update(update),
            fields: Vec::new(),
        });
    }

    /// The update dialog's Update when I close, or, once that is chosen, Don't update on close.
    pub(super) fn toggle_update_on_close(&mut self, update: &Update) {
        let result = if update::is_scheduled(update.version) {
            update::unschedule()
        } else {
            update::schedule(update)
        };
        if let Err(error) = result {
            self.report(error);
        }
    }

    /// The update dialog's Later, which leaves what was chosen before as it is.
    pub(super) fn update_later(&mut self, update: &Update) {
        self.status = format!(
            "Version {} is ready to install. Go to Settings › About to update.",
            update.version
        );
    }

    /// Installs the downloaded version, which closes the app: first every other window of it
    /// must be closed, and this one's changes saved or let go.
    pub(super) fn install_update(&mut self, update: Update) {
        let others = update::other_windows();
        if others > 0 {
            let windows = if others == 1 {
                "the other Marimba Markdown window".to_string()
            } else {
                format!("the {others} other Marimba Markdown windows")
            };
            self.report(format!(
                "Close {windows}, then install the update: every window has to close before the \
                 app can be replaced."
            ));
            return;
        }
        self.confirm_discard(Pending::Update(update));
    }

    /// Starts the launcher that installs the update, then closes.
    pub(super) fn start_installing(&mut self, update: &Update) {
        match update::install(update) {
            Ok(()) => {
                self.close_guard.allow.set(true);
                _ = self.window.request_close();
            }
            Err(error) => self.report(error),
        }
    }
}

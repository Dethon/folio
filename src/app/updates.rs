//! Offering new versions of Folio: when to look, and what to say.

use std::path::PathBuf;
use std::time::Duration;

use iced::Task;

use super::{App, Message, Tone};
use crate::update::{self, Available, Found, Version};
use crate::{instance, web};

/// Looking for a new version waits until starting up is long done.
const DELAY: Duration = Duration::from_secs(10);

/// What there is to say about new versions.
#[derive(Debug, Default)]
pub struct Updates {
    pub available: Option<Available>,
    pub checking: bool,
    /// What came of the last look the user asked for.
    pub status: Option<String>,
    /// Whether to announce what is available, over the page.
    pub announced: bool,
}

/// Has the app look for a new version, once: there is no timer, as a window
/// is seldom open for long.
pub(super) fn schedule() -> Task<Message> {
    Task::perform(tokio::time::sleep(DELAY), |()| Message::UpdatesDue)
}

impl App {
    fn downloads(&self) -> Option<PathBuf> {
        update::downloads(self.store.directory())
    }

    /// Offers what was found the last time, and looks again if that has been
    /// a while.
    pub(super) fn updates_due(&mut self) -> Task<Message> {
        let downloads = self.downloads();

        if let Some(downloads) = &downloads {
            update::clean_up(downloads);
        }

        // Another window may have looked since this one opened.
        self.settings = self.store.settings();

        if !self.settings.check_for_updates || self.updates.checking {
            return Task::none();
        }

        let known = self
            .settings
            .latest_version
            .as_deref()
            .and_then(|version| version.parse::<Version>().ok())
            .and_then(|version| update::known(version, downloads.as_deref()));

        // Its installer should be here by now, so downloading it failed.
        let undelivered = downloads.is_some()
            && known
                .as_ref()
                .is_some_and(|available| available.installer.is_none());

        if let Some(available) = known {
            self.offer(available);
        }

        if undelivered || update::is_due(self.settings.updates_checked) {
            return self.check_for_updates(false);
        }

        Task::none()
    }

    /// Looks for a new version; `asked`, if the user wants to hear whatever
    /// comes of it.
    pub(super) fn check_for_updates(&mut self, asked: bool) -> Task<Message> {
        if self.updates.checking {
            return Task::none();
        }

        self.updates.checking = true;
        self.updates.status = None;

        Task::perform(update::check(self.downloads()), move |found| {
            let found = found.unwrap_or_else(|_| Found::Failed("no thread to look on".into()));

            Message::UpdateFound { found, asked }
        })
    }

    pub(super) fn update_found(&mut self, found: Found, asked: bool) {
        self.updates.checking = false;

        let latest = match &found {
            Found::UpToDate => None,
            Found::Newer(available) => Some(available.version.to_string()),
            Found::Failed(error) => {
                // One made unasked fails quietly, and the next window tries
                // again.
                if asked {
                    self.updates.status = Some(format!("Could not check for updates. {error}"));
                }
                return;
            }
        };

        // Should this not be saved, the next window looks again: no harm.
        let _ = self.store.change(|settings| {
            settings.updates_checked = update::now();
            settings.latest_version = latest;
        });

        match found {
            Found::Newer(available) => self.offer(available),
            _ => {
                self.updates.available = None;
                self.updates.announced = false;
                self.updates.status = asked.then(|| "Folio is up to date.".into());
            }
        }
    }

    /// Announces a new version, unless that has been closed before.
    fn offer(&mut self, available: Available) {
        let dismissed = self.settings.dismissed_version.as_deref()
            == Some(available.version.to_string().as_str());

        self.updates.announced = !dismissed;
        self.updates.available = Some(available);
    }

    pub(super) fn dismiss_update(&mut self) {
        self.updates.announced = false;

        if let Some(available) = &self.updates.available {
            let version = available.version.to_string();

            self.change_settings(|settings| settings.dismissed_version = Some(version.clone()));
        }
    }

    /// Whether the document is being exported or printed.
    pub fn is_working(&self) -> bool {
        self.toast
            .as_ref()
            .is_some_and(|toast| toast.progress.is_some())
    }

    /// Hands over to the installer, which waits for Folio to quit, and starts
    /// the new version with the same document.
    pub(super) fn install_update(&mut self) -> Task<Message> {
        let Some(installer) = self
            .updates
            .available
            .as_ref()
            .and_then(|available| available.installer.clone())
        else {
            return Task::none();
        };

        if self.is_working() {
            return Task::none();
        }

        // They would keep the installer from replacing the program.
        if instance::others() {
            self.notify(
                "Close the other Folio windows first, then try again.",
                Tone::Error,
            );
            return Task::none();
        }

        self.remember_place();

        match update::install(&installer, self.document().map(|doc| doc.path.as_path())) {
            Ok(()) => iced::exit(),
            Err(error) => {
                self.notify(format!("Could not start the update. {error}"), Tone::Error);
                Task::none()
            }
        }
    }

    /// Opens the page of the new version, or of them all if there is none.
    pub(super) fn open_release_page(&self) {
        let page = self.updates.available.as_ref().map_or_else(
            || update::RELEASES.to_owned(),
            |available| available.version.page(),
        );

        if let Some(address) = web::Address::parse(&page) {
            address.open();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Options;
    use crate::store::tests::Scratch;

    fn boot(scratch: &Scratch) -> App {
        App::boot(Options {
            store: scratch.0.clone(),
            ..Options::default()
        })
        .0
    }

    fn newer() -> Available {
        Available {
            version: "999.0.0".parse().unwrap(),
            installer: None,
        }
    }

    #[test]
    fn a_new_version_is_announced_until_dismissed() {
        let scratch = Scratch::new("announced");
        let mut app = boot(&scratch);

        app.update_found(Found::Newer(newer()), false);
        assert!(app.updates.announced);

        // Another window knows without looking.
        let mut other = boot(&scratch);
        let _ = other.updates_due();

        assert!(!other.updates.checking && other.updates.announced);
        assert_eq!(other.updates.available, Some(newer()));

        // Once dismissed it is only in the settings.
        other.dismiss_update();

        let mut third = boot(&scratch);
        let _ = third.updates_due();

        assert!(!third.updates.announced);
        assert_eq!(third.updates.available, Some(newer()));

        // Until there is a newer one still.
        let newest = Available {
            version: "999.0.1".parse().unwrap(),
            ..newer()
        };

        third.update_found(Found::Newer(newest), false);
        assert!(third.updates.announced);
    }

    #[test]
    fn only_says_what_it_was_asked() {
        let scratch = Scratch::new("asked");
        let mut app = boot(&scratch);

        app.update_found(Found::Failed("No network.".into()), false);
        assert_eq!(app.updates.status, None);
        assert_eq!(scratch.0.settings().updates_checked, 0, "to be tried again");

        app.update_found(Found::Failed("No network.".into()), true);
        assert!(app.updates.status.take().unwrap().contains("No network."));

        app.update_found(Found::UpToDate, false);
        assert_eq!(app.updates.status, None);
        assert!(!update::is_due(scratch.0.settings().updates_checked));

        app.update_found(Found::UpToDate, true);
        assert_eq!(app.updates.status.as_deref(), Some("Folio is up to date."));
    }

    #[test]
    fn does_not_look_when_told_not_to() {
        let scratch = Scratch::new("unchecked");
        let mut app = boot(&scratch);

        // By another window, since this one opened.
        scratch
            .0
            .change(|settings| settings.check_for_updates = false)
            .unwrap();

        let _ = app.updates_due();
        assert!(!app.updates.checking);
    }
}

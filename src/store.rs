//! What Folio remembers between runs: the settings, and where the reader was
//! in the documents read lately.
//!
//! Every window is a process of its own, and they share these files. So
//! nothing is held on to: a change reads the file, makes the change and
//! writes it back, and a file only ever appears whole.

use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::ui::viewer::Place;

const SETTINGS: &str = "settings.json";
const PLACES: &str = "places.json";

/// Documents whose place is remembered.
pub const PLACES_LIMIT: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub light: bool,
    /// Keep the reader's place in each document.
    pub remember_places: bool,
    pub check_for_updates: bool,
    /// When GitHub last answered what the latest version is, in seconds
    /// since 1970.
    pub updates_checked: u64,
    /// The latest version, as it answered then.
    pub latest_version: Option<String>,
    /// The version whose announcement was closed.
    pub dismissed_version: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            light: false,
            remember_places: true,
            check_for_updates: true,
            updates_checked: 0,
            latest_version: None,
            dismissed_version: None,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Entry {
    path: PathBuf,
    place: Place,
}

/// The folder all of it is kept in. Without one, as by default, nothing is
/// remembered.
#[derive(Debug, Clone, Default)]
pub struct Store {
    directory: Option<PathBuf>,
}

impl Store {
    #[cfg(test)]
    pub fn at(directory: PathBuf) -> Self {
        Self {
            directory: Some(directory),
        }
    }

    /// The store of whoever is running Folio.
    pub fn of_user() -> Self {
        let set = |name| std::env::var_os(name).filter(|value| !value.is_empty());

        let directory = if cfg!(windows) {
            set("LOCALAPPDATA").map(|local| PathBuf::from(local).join("Folio"))
        } else {
            set("XDG_STATE_HOME")
                .map(PathBuf::from)
                .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".local/state")))
                .map(|state| state.join("folio"))
        };

        Self { directory }
    }

    pub fn directory(&self) -> Option<&Path> {
        self.directory.as_deref()
    }

    pub fn settings(&self) -> Settings {
        self.read(SETTINGS)
    }

    /// Changes the settings as they are on disk now.
    pub fn change(&self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let mut settings = self.settings();

        change(&mut settings);
        self.write(SETTINGS, &settings)
    }

    /// Where the reader was in a document, if that is to be remembered.
    pub fn place(&self, document: &Path) -> Option<Place> {
        if !self.settings().remember_places {
            return None;
        }

        let path = key(document)?;

        self.read::<Vec<Entry>>(PLACES)
            .into_iter()
            .find(|entry| entry.path == path)
            .map(|entry| entry.place)
    }

    /// Remembers where the reader is in a document, unless told not to.
    pub fn remember(&self, document: &Path, place: Place) -> io::Result<()> {
        // Asked of the file, since another window may have turned it off.
        if self.directory.is_none() || !self.settings().remember_places {
            return Ok(());
        }

        let Some(path) = key(document) else {
            return Ok(());
        };

        let mut entries: Vec<Entry> = self.read(PLACES);

        entries.retain(|entry| entry.path != path);
        entries.insert(0, Entry { path, place });
        entries.truncate(PLACES_LIMIT);

        self.write(PLACES, &entries)
    }

    pub fn forget_places(&self) -> io::Result<()> {
        let Some(directory) = &self.directory else {
            return Ok(());
        };

        match std::fs::remove_file(directory.join(PLACES)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Reads a file; one that is missing or makes no sense counts as empty.
    fn read<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        self.directory
            .as_ref()
            .and_then(|directory| std::fs::read(directory.join(name)).ok())
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    fn write(&self, name: &str, value: &impl Serialize) -> io::Result<()> {
        let Some(directory) = &self.directory else {
            return Ok(());
        };

        let json = serde_json::to_vec_pretty(value)?;
        // Named after this window, so no two write to the same one.
        let partial = directory.join(format!("{name}.{}", std::process::id()));

        std::fs::create_dir_all(directory)?;

        let written = std::fs::write(&partial, json)
            .and_then(|()| std::fs::rename(&partial, directory.join(name)));

        if written.is_err() {
            let _ = std::fs::remove_file(&partial);
        }

        written
    }
}

/// What a document is remembered by. Worked out from its path alone, since
/// asking the disk could hold up the window. Its contents may change, as when
/// it is typeset anew: the place in it is still the best guess.
fn key(document: &Path) -> Option<PathBuf> {
    let path = std::path::absolute(document).ok()?;

    Some(if cfg!(windows) {
        path.to_string_lossy().to_lowercase().into()
    } else {
        path
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ui::viewer::Fit;

    /// A store in a folder of its own, which goes when this does.
    pub(crate) struct Scratch(pub Store);

    impl Scratch {
        pub(crate) fn new(name: &str) -> Self {
            let directory =
                std::env::temp_dir().join(format!("folio-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&directory);

            Self(Store::at(directory))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            if let Some(directory) = self.0.directory() {
                let _ = std::fs::remove_dir_all(directory);
            }
        }
    }

    fn place(page: u32) -> Place {
        Place {
            page,
            top: 12.5,
            zoom: 1.25,
            fit: Fit::Manual,
            two_up: true,
        }
    }

    #[test]
    fn settings_are_kept() {
        let scratch = Scratch::new("settings");
        let store = &scratch.0;

        assert_eq!(store.settings(), Settings::default());

        store.change(|settings| settings.light = true).unwrap();
        store
            .change(|settings| settings.check_for_updates = false)
            .unwrap();

        assert_eq!(
            store.settings(),
            Settings {
                light: true,
                check_for_updates: false,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn a_file_that_makes_no_sense_is_started_afresh() {
        let scratch = Scratch::new("damaged");
        let store = &scratch.0;
        let directory = store.directory().unwrap();

        std::fs::create_dir_all(directory).unwrap();
        std::fs::write(directory.join(SETTINGS), "{\"light\": tr").unwrap();
        std::fs::write(directory.join(PLACES), "[{}]").unwrap();

        assert_eq!(store.settings(), Settings::default());
        assert_eq!(store.place(Path::new("a.pdf")), None);

        store.change(|settings| settings.light = true).unwrap();
        store.remember(Path::new("a.pdf"), place(3)).unwrap();

        assert!(store.settings().light);
        assert_eq!(store.place(Path::new("a.pdf")), Some(place(3)));

        // Settings of another version of Folio are read as far as they go.
        std::fs::write(
            directory.join(SETTINGS),
            "{\"light\": true, \"unheard_of\": 1}",
        )
        .unwrap();

        assert!(store.settings().light && store.settings().remember_places);
    }

    #[test]
    fn places_are_kept_for_the_documents_read_last() {
        let scratch = Scratch::new("places");
        let store = &scratch.0;
        let document = |number: usize| PathBuf::from(format!("{number}.pdf"));

        for number in 0..=PLACES_LIMIT {
            store
                .remember(&document(number), place(number as u32))
                .unwrap();

            // Reading the second all along keeps it among them.
            store.remember(&document(1), place(1000)).unwrap();
        }

        assert_eq!(store.place(&document(0)), None);
        assert_eq!(store.place(&document(1)), Some(place(1000)));
        assert_eq!(store.place(&document(2)), Some(place(2)));
        assert_eq!(
            store.place(&std::env::current_dir().unwrap().join("2.pdf")),
            Some(place(2)),
            "however it is named"
        );

        store.forget_places().unwrap();
        store.forget_places().unwrap();

        assert_eq!(store.place(&document(1)), None);
    }

    #[test]
    fn places_are_neither_kept_nor_used_when_turned_off() {
        let scratch = Scratch::new("no-places");
        let store = &scratch.0;
        let (first, second) = (Path::new("a.pdf"), Path::new("b.pdf"));

        store.remember(first, place(1)).unwrap();
        store
            .change(|settings| settings.remember_places = false)
            .unwrap();
        store.remember(second, place(2)).unwrap();

        assert_eq!(store.place(first), None);

        store
            .change(|settings| settings.remember_places = true)
            .unwrap();

        assert_eq!(store.place(first), Some(place(1)));
        assert_eq!(store.place(second), None);
    }

    #[test]
    fn nothing_is_kept_without_a_folder() {
        let store = Store::default();

        store.change(|settings| settings.light = true).unwrap();
        store.remember(Path::new("a.pdf"), place(1)).unwrap();
        store.forget_places().unwrap();

        assert_eq!(store.settings(), Settings::default());
        assert_eq!(store.place(Path::new("a.pdf")), None);
    }
}

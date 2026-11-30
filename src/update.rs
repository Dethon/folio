//! New versions of Folio, as published on its GitHub releases page.
//!
//! Where Folio was put by its installer, the new installer is downloaded
//! ahead and runs when the user asks. Elsewhere they are pointed to the
//! release page.

use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::str::FromStr;
use std::time::{Duration, SystemTime};

use iced::futures::channel::oneshot;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const LATEST: &str = "https://api.github.com/repos/Dethon/folio/releases/latest";

/// Every release with its notes, newest first.
pub const RELEASES: &str = "https://github.com/Dethon/folio/releases";

/// Names, for a copy of Folio started by its installer, the document to open.
pub const REOPEN: &str = "FOLIO_REOPEN";

/// How long to go between looks for a new version.
const INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// How long GitHub has to connect, and then to answer.
const PATIENCE: Duration = Duration::from_secs(30);

/// How long an installer may take to download.
const DOWNLOAD_PATIENCE: Duration = Duration::from_secs(30 * 60);

/// More than an installer will ever be.
const INSTALLER_LIMIT: u64 = 256 * 1024 * 1024;

/// What an unfinished download's name ends in.
const PARTIAL: &str = ".part";

/// How old an unfinished download has to be to have been given up on.
const ABANDONED: Duration = Duration::from_secs(24 * 60 * 60);

/// A release number such as 0.4.1, compared part by part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    /// The version of this build.
    pub fn current() -> Self {
        env!("CARGO_PKG_VERSION")
            .parse()
            .expect("the package version is a plain release number")
    }

    /// The release's web page, with its notes and downloads.
    pub fn page(self) -> String {
        format!("{RELEASES}/tag/v{self}")
    }

    fn installer_name(self) -> String {
        format!("Folio-{self}-setup.exe")
    }
}

impl FromStr for Version {
    type Err = ();

    /// Reads `1.2.3` or `v1.2.3`, and nothing else: not a pre-release.
    fn from_str(text: &str) -> Result<Self, ()> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut next = || parts.next().and_then(|part| part.parse().ok()).ok_or(());
        let version = Self([next()?, next()?, next()?]);

        match parts.next() {
            Some(_) => Err(()),
            None => Ok(version),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;

        write!(f, "{major}.{minor}.{patch}")
    }
}

/// A version newer than this copy of Folio.
#[derive(Debug, Clone, PartialEq)]
pub struct Available {
    pub version: Version,
    /// Its installer, verified and ready to run. There is none where Folio
    /// does not update itself, or if the download failed.
    pub installer: Option<PathBuf>,
}

/// What came of looking for a new version.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    UpToDate,
    Newer(Available),
    Failed(String),
}

/// The release as GitHub describes it.
#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    /// What GitHub worked out when the file was uploaded: `sha256:` and the
    /// checksum in hex.
    digest: Option<String>,
}

/// Where installers are downloaded to, if this copy of Folio updates itself:
/// one that its installer put where it is, and so can replace. To a copy
/// unpacked elsewhere, the installer would only add a second one.
pub fn downloads(data: Option<&Path>) -> Option<PathBuf> {
    let installed = cfg!(windows)
        && std::env::current_exe()
            .is_ok_and(|program| program.with_file_name("uninstall.exe").is_file());

    data.filter(|_| installed).map(|data| data.join("updates"))
}

/// Whether it is time to look again, `checked` being when GitHub last
/// answered, in seconds since 1970.
pub fn is_due(checked: u64) -> bool {
    // A clock that has been set back counts as due.
    now()
        .checked_sub(checked)
        .is_none_or(|passed| passed >= INTERVAL.as_secs())
}

pub fn now() -> u64 {
    SystemTime::UNIX_EPOCH
        .elapsed()
        .map_or(0, |since| since.as_secs())
}

/// What is known of a version without asking again: whether it is newer, and
/// whether its installer has been downloaded.
pub fn known(version: Version, downloads: Option<&Path>) -> Option<Available> {
    (version > Version::current()).then(|| Available {
        version,
        installer: downloads
            .map(|downloads| downloads.join(version.installer_name()))
            .filter(|installer| installer.is_file()),
    })
}

/// Looks for a new version on a thread of its own, and downloads it if that
/// is called for.
pub fn check(downloads: Option<PathBuf>) -> oneshot::Receiver<Found> {
    let (sender, receiver) = oneshot::channel();

    // If it cannot be started the sender is dropped, which says as much.
    let _ = std::thread::Builder::new()
        .name("updates".into())
        .spawn(move || {
            let _ = sender.send(look(LATEST, Version::current(), downloads.as_deref()));
        });

    receiver
}

fn look(latest: &str, current: Version, downloads: Option<&Path>) -> Found {
    let agent = agent();

    let found = release(&agent, latest).and_then(|release| {
        let version = release
            .tag_name
            .parse::<Version>()
            .map_err(|()| format!("the latest release is called {:?}", release.tag_name))?;

        Ok((release, version))
    });

    match found {
        Ok((_, version)) if version <= current => Found::UpToDate,
        Ok((release, version)) => Found::Newer(Available {
            version,
            // If this fails, the release page still has it.
            installer: downloads
                .and_then(|downloads| download(&agent, &release, version, downloads).ok()),
        }),
        Err(error) => Found::Failed(error),
    }
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder();

    #[cfg(windows)]
    let tls = tls
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier);

    ureq::Agent::config_builder()
        .tls_config(tls.build())
        // The tests have a server of their own, without encryption.
        .https_only(!cfg!(test))
        // GitHub turns away those that do not say who they are.
        .user_agent(concat!("Folio/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(PATIENCE))
        .timeout_recv_response(Some(PATIENCE))
        .timeout_global(Some(DOWNLOAD_PATIENCE))
        .build()
        .into()
}

fn release(agent: &ureq::Agent, url: &str) -> Result<Release, String> {
    let json = agent
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .config()
        .timeout_global(Some(PATIENCE))
        .build()
        .call()
        .and_then(|mut response| response.body_mut().read_to_vec())
        .map_err(|error| error.to_string())?;

    serde_json::from_slice(&json).map_err(|error| error.to_string())
}

/// Downloads the installer and checks it against its checksum. It only takes
/// its final name once it has passed, so one already there will do.
fn download(
    agent: &ureq::Agent,
    release: &Release,
    version: Version,
    directory: &Path,
) -> Result<PathBuf, String> {
    let name = version.installer_name();
    let path = directory.join(&name);

    if path.is_file() {
        return Ok(path);
    }

    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == name)
        .ok_or("the release has no installer")?;
    let expected = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .ok_or("the installer has no checksum")?;

    fs::create_dir_all(directory).map_err(|error| error.to_string())?;

    // Another window may be downloading it at the same time.
    let partial = directory.join(format!("{name}.{}{PARTIAL}", std::process::id()));

    let saved = save(agent, &asset.browser_download_url, &partial).and_then(|actual| {
        if actual.eq_ignore_ascii_case(expected) {
            fs::rename(&partial, &path).map_err(|error| error.to_string())
        } else {
            Err("the download does not match its checksum".into())
        }
    });

    if let Err(error) = saved {
        let _ = fs::remove_file(&partial);
        return Err(error);
    }

    Ok(path)
}

/// Writes a download to a file as it arrives, and returns its SHA-256 in hex.
fn save(agent: &ureq::Agent, url: &str, path: &Path) -> Result<String, String> {
    let mut response = agent.get(url).call().map_err(|error| error.to_string())?;
    let mut body = response
        .body_mut()
        .with_config()
        .limit(INSTALLER_LIMIT)
        .reader();

    let mut copy = || -> io::Result<String> {
        let mut file = fs::File::create(path)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0; 64 * 1024];

        loop {
            let read = body.read(&mut buffer)?;

            if read == 0 {
                break;
            }

            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read])?;
        }

        file.sync_all()?;

        Ok(hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    };

    copy().map_err(|error| error.to_string())
}

/// Deletes installers that have done their job, being of this version or
/// older, and downloads that were given up on.
pub fn clean_up(downloads: &Path) {
    let Ok(entries) = fs::read_dir(downloads) else {
        return;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();

        let done = name
            .strip_prefix("Folio-")
            .and_then(|name| name.strip_suffix("-setup.exe"))
            .and_then(|version| version.parse::<Version>().ok())
            .is_some_and(|version| version <= Version::current());

        let abandoned = name.ends_with(PARTIAL)
            && entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age >= ABANDONED));

        if done || abandoned {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Starts an installer, without its pages. It waits for this copy of Folio to
/// quit, which is up to the caller, and then starts the new one, which opens
/// `document`.
pub fn install(installer: &Path, document: Option<&Path>) -> io::Result<()> {
    let mut command = Command::new(installer);

    command.args(["/S", "/relaunch"]);

    // What the installer starts inherits this. Passing a path through the
    // installer itself would cut a long one short.
    match document.map(std::path::absolute) {
        Some(Ok(document)) => command.env(REOPEN, document),
        _ => command.env_remove(REOPEN),
    };

    command.spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    use super::*;

    const INSTALLER: &[u8] = b"not really an installer";

    fn version(text: &str) -> Version {
        text.parse().unwrap()
    }

    fn checksum() -> String {
        Sha256::digest(INSTALLER)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("folio-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);

            Self(path)
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();

            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Plays GitHub: says the latest release is 9.8.7, with an installer of
    /// the given checksum. Returns where to ask.
    fn github(digest: Option<String>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());

        let json = serde_json::json!({
            "tag_name": "v9.8.7",
            "html_url": "https://example.com/",
            "assets": [
                { "name": "notes.txt", "browser_download_url": "", "digest": null },
                {
                    "name": "Folio-9.8.7-setup.exe",
                    "browser_download_url": format!("{address}/setup"),
                    "digest": digest,
                },
            ],
        })
        .to_string();

        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();

                // The rest of the request, to the blank line that ends it.
                while lines
                    .next()
                    .is_some_and(|line| line.is_ok_and(|line| !line.is_empty()))
                {}

                let (status, body) = if request.starts_with("GET /latest ") {
                    ("200 OK", json.as_bytes())
                } else if request.starts_with("GET /setup ") {
                    ("200 OK", INSTALLER)
                } else {
                    ("404 Not Found", &b""[..])
                };

                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
            }
        });

        address
    }

    #[test]
    fn versions_compare_part_by_part() {
        assert!(version("0.10.0") > version("0.9.9"));
        assert!(version("v1.0.0") > version("0.99.99"));
        assert_eq!(version("v0.4.1"), version("0.4.1"));
        assert_eq!(version("v0.4.1").to_string(), "0.4.1");

        for text in ["", "v", "0.4", "0.4.1.2", "0.5.0-beta", "x.4.1", "../0.1.2"] {
            assert!(text.parse::<Version>().is_err(), "{text}");
        }
    }

    #[test]
    fn looks_once_a_day() {
        assert!(is_due(0));
        assert!(!is_due(now()));
        assert!(!is_due(now() - INTERVAL.as_secs() + 60));
        assert!(is_due(now() - INTERVAL.as_secs()));
        assert!(is_due(now() + 60), "the clock was set back");
    }

    #[test]
    fn downloads_a_newer_version() {
        let folder = Folder::new("update");
        let latest = format!("{}/latest", github(Some(format!("sha256:{}", checksum()))));
        let installer = folder.0.join("Folio-9.8.7-setup.exe");

        assert_eq!(
            look(&latest, version("9.8.7"), Some(&folder.0)),
            Found::UpToDate
        );
        assert!(folder.names().is_empty());

        // Where it cannot update itself it only says so.
        let newer = |installer| {
            Found::Newer(Available {
                version: version("9.8.7"),
                installer,
            })
        };

        assert_eq!(look(&latest, version("9.8.6"), None), newer(None));
        assert_eq!(
            look(&latest, version("9.8.6"), Some(&folder.0)),
            newer(Some(installer.clone()))
        );
        assert_eq!(fs::read(&installer).unwrap(), INSTALLER);
        assert_eq!(folder.names(), ["Folio-9.8.7-setup.exe"]);

        // And knows of it without asking again.
        assert_eq!(
            known(version("9.8.7"), Some(&folder.0)).map(|known| known.installer),
            Some(Some(installer))
        );
        assert_eq!(known(Version::current(), Some(&folder.0)), None);
    }

    #[test]
    fn keeps_no_download_it_cannot_verify() {
        for digest in [
            None,
            Some("md5:0123".to_owned()),
            Some(format!("sha256:{}", "0".repeat(64))),
        ] {
            let folder = Folder::new("unverified");
            let latest = format!("{}/latest", github(digest));

            assert_eq!(
                look(&latest, version("0.0.1"), Some(&folder.0)),
                Found::Newer(Available {
                    version: version("9.8.7"),
                    installer: None
                })
            );
            assert!(folder.names().is_empty(), "{:?}", folder.names());
        }
    }

    #[test]
    fn says_when_it_could_not_look() {
        let missing = format!("{}/missing", github(None));

        assert!(matches!(
            look(&missing, version("0.0.1"), None),
            Found::Failed(error) if error.contains("404")
        ));
    }

    #[test]
    fn cleans_up_what_is_no_longer_needed() {
        let folder = Folder::new("clean-up");
        let current = Version::current().installer_name();

        fs::create_dir_all(&folder.0).unwrap();

        for name in [
            current.as_str(),
            "Folio-0.0.1-setup.exe",
            "Folio-999.0.0-setup.exe",
            "Folio-999.0.0-setup.exe.1.part",
            "Folio-999.0.0-setup.exe.2.part",
            "something else",
        ] {
            fs::write(folder.0.join(name), "").unwrap();
        }

        fs::File::options()
            .write(true)
            .open(folder.0.join("Folio-999.0.0-setup.exe.1.part"))
            .unwrap()
            .set_modified(SystemTime::now() - 2 * ABANDONED)
            .unwrap();

        clean_up(&folder.0);

        assert_eq!(
            folder.names(),
            [
                "Folio-999.0.0-setup.exe",
                "Folio-999.0.0-setup.exe.2.part",
                "something else"
            ]
        );
    }

    /// Asks the real GitHub, and downloads the real installer:
    /// `cargo test -- --ignored`.
    #[test]
    #[ignore = "needs the network"]
    fn downloads_the_latest_release() {
        let folder = Folder::new("latest");

        match look(LATEST, version("0.0.1"), Some(&folder.0)) {
            Found::Newer(Available {
                installer: Some(installer),
                ..
            }) => assert!(installer.is_file()),
            found => panic!("{found:?}"),
        }
    }
}

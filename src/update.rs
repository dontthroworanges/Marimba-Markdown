//! Updates from the project's GitHub releases, as SharePoint Term Store Manager has them.
//!
//! A release is a folder, zipped:
//!
//! ```text
//! MarimbaMarkdown\
//!     MarimbaMarkdown.exe    the launcher (launcher/): run this
//!     app\                            the app, with the Windows App SDK runtime beside it
//!         MarimbaMarkdown.exe
//! ```
//!
//! `check_and_download` asks GitHub for the latest release (by its tag, such as "v0.8.0"). When it
//! is newer than this copy, its .zip is downloaded, checked against the SHA-256 digest GitHub
//! publishes for it, and unpacked, ready to install. A running app cannot replace its own files,
//! so `install` starts the launcher from the downloaded release with `--apply-update`, and the
//! app closes: the launcher waits for it, swaps the install folder's app\ for the new one, and
//! starts the new version. `schedule` has the same done once the last window of the app closes,
//! without starting it again. Only a copy in a release folder can update itself; a build from
//! target\ cannot.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::download::{self, Failure, Request};

/// The app's name as release .zips have it; requests say they come from it. (Releases before
/// 0.8.1 were named SharePointKBArticleManager, for the repository.)
const REPO: &str = "MarimbaMarkdown";
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/dontthroworanges/SharePointKBArticleManager/releases/latest";
/// The releases on GitHub, for a copy that cannot update itself.
pub const RELEASES_URL: &str = "https://github.com/dontthroworanges/SharePointKBArticleManager/releases";

/// The app's own folder in a release folder; the launcher has the same name for it.
const APP_FOLDER: &str = "app";
/// The app's exe, and the launcher's: they have the same name.
const EXE_NAME: &str = "MarimbaMarkdown.exe";
/// Written in a download's folder once it is unpacked and checked, so a download that stopped
/// part way is never installed.
const COMPLETE: &str = "complete";
/// The file beside the downloads that has the version to install when the app closes. A file, as
/// each window is a process of its own, and so that it is still known after a restart.
const ON_CLOSE: &str = "install-on-close";

/// The largest release downloaded, and the most its download may take.
const MAX_PACKAGE_BYTES: u64 = 1024 * 1024 * 1024;
const PACKAGE_TIME: Duration = Duration::from_secs(30 * 60);

/// A version, as "major.minor.patch"; anything after a '-' or '+' in a tag is left out.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Version(pub u64, pub u64, pub u64);

impl Version {
    /// "v1.2.3", "1.2", "Beta-v1.2.3", "v1.2.3-rc.1": 1.2.3 (missing parts are 0).
    pub fn parse(tag: &str) -> Option<Self> {
        let text = tag.trim();
        // The app's beta tags have a name before the version ("Beta-v0.5.0").
        let start = text.find(|c: char| c.is_ascii_digit())?;
        let text = &text[start..];
        let text = text.split(['-', '+', ' ']).next().unwrap_or_default();
        let mut parts = text.split('.').map(|part| part.parse::<u64>());
        let major = parts.next()?.ok()?;
        let minor = parts.next().transpose().ok()?.unwrap_or(0);
        let patch = parts.next().transpose().ok()?.unwrap_or(0);
        Some(Self(major, minor, patch))
    }

    /// This copy's version (Cargo.toml's).
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("Cargo.toml has a version")
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// A newer release, downloaded, checked and unpacked, ready to install.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Update {
    pub version: Version,
    /// The release's page on GitHub.
    pub page: String,
    /// What the release says about itself, if anything.
    pub notes: Option<String>,
    /// The unpacked release: the launcher, with app\ beside it.
    package: PathBuf,
}

/// What a check found.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Found {
    /// This copy is the latest version, or newer (or there are no releases yet).
    UpToDate,
    /// A newer version is downloaded and ready to install.
    Ready(Update),
}

/// The release folder this copy runs from (the one holding the launcher and app\), or None when
/// it is not laid out that way, as a build in target\ is not.
pub fn install_folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?;
    let named_app = app
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(APP_FOLDER));
    let folder = app.parent()?;
    (named_app && folder.join(EXE_NAME).is_file()).then(|| folder.to_path_buf())
}

/// Where downloads are kept until they are installed: one folder for each version.
fn downloads() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(local)
            .join(crate::app::APP_NAME)
            .join("Updates"),
    )
}

/// Asks GitHub for the latest release. When it is newer than this copy, downloads its .zip (or
/// takes one downloaded before), checks it, and unpacks it. `progress` hears the percent
/// downloaded. The error is for the user.
pub fn check_and_download(mut progress: impl FnMut(u8)) -> Result<Found, String> {
    let Some(release) = latest_release()? else {
        return Ok(Found::UpToDate);
    };
    let current = Version::current();
    let Some(latest) = Version::parse(&release.tag).filter(|&latest| latest > current) else {
        return Ok(Found::UpToDate);
    };
    let folder = downloads()
        .ok_or("There is no folder to download the update to.")?
        .join(latest.to_string());
    let ready = |package: PathBuf| {
        Found::Ready(Update {
            version: latest,
            page: release.page.clone(),
            notes: release.notes.clone(),
            package,
        })
    };
    // Downloaded before (by an earlier check, or another window), and complete.
    if let Some(package) = unpacked(&folder) {
        return Ok(ready(package));
    }
    if install_folder().is_none() {
        return Err(format!(
            "Version {latest} is available. This copy is not running from a release folder, so it \
             cannot update itself: get the new version from GitHub."
        ));
    }
    let asset = pick_asset(&release.assets).ok_or_else(|| {
        format!(
            "Version {latest} is available, but its release has no .zip to download. Get it \
             from GitHub instead."
        )
    })?;
    let package = download_package(asset, &folder, &mut progress)?;
    Ok(ready(package))
}

/// A release, as GitHub's API describes it.
#[derive(Debug, PartialEq)]
struct Release {
    tag: String,
    page: String,
    notes: Option<String>,
    assets: Vec<Asset>,
}

/// A file attached to a release.
#[derive(Debug, PartialEq)]
struct Asset {
    name: String,
    address: String,
    /// "sha256:…", which GitHub publishes for each asset.
    digest: Option<String>,
}

/// The latest release that is not a pre-release, or None if there is none yet.
fn latest_release() -> Result<Option<Release>, String> {
    let agent = format!("{REPO}/{}", Version::current());
    let request = Request {
        address: LATEST_RELEASE_API,
        agent: &agent,
        headers: &[
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ],
        max_bytes: 4 * 1024 * 1024,
        whole: Duration::from_secs(30),
    };
    let mut body = Vec::new();
    let fetched = download::fetch(&request, |part, _| {
        body.extend_from_slice(part);
        Ok(())
    });
    match fetched {
        Ok(()) => {}
        // No releases published yet.
        Err(Failure::Status(404)) => return Ok(None),
        Err(Failure::Status(403 | 429)) => {
            return Err("GitHub is limiting requests from this network. Try again later.".into());
        }
        Err(Failure::Status(status)) => {
            return Err(format!("Could not check for updates: GitHub answered {status}."));
        }
        Err(Failure::Other(reason)) => {
            return Err(format!("Could not check for updates: {reason}."));
        }
    }
    let json: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|_| "Could not check for updates: GitHub's answer could not be read.")?;
    Ok(Some(parse_release(&json)))
}

fn parse_release(json: &serde_json::Value) -> Release {
    let text = |value: &serde_json::Value, key: &str| {
        value[key]
            .as_str()
            .map(str::to_string)
            .filter(|text| !text.trim().is_empty())
    };
    let assets = json["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|asset| {
            Some(Asset {
                name: text(asset, "name")?,
                address: text(asset, "browser_download_url")?,
                digest: text(asset, "digest"),
            })
        })
        .collect();
    Release {
        tag: text(json, "tag_name").unwrap_or_default(),
        page: text(json, "html_url").unwrap_or_else(|| RELEASES_URL.to_string()),
        notes: text(json, "body"),
        assets,
    }
}

/// The release's .zip for this machine: the one named for its architecture
/// ("…-win-x64.zip"), or else the only .zip named for the app.
fn pick_asset(assets: &[Asset]) -> Option<&Asset> {
    let zips: Vec<&Asset> = assets
        .iter()
        .filter(|asset| {
            let name = asset.name.to_ascii_lowercase();
            name.ends_with(".zip") && name.starts_with(&REPO.to_ascii_lowercase())
        })
        .collect();
    let architecture = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "x64"
    };
    let ending = format!("-win-{architecture}.zip");
    zips.iter()
        .find(|asset| asset.name.to_ascii_lowercase().ends_with(&ending))
        .copied()
        .or_else(|| (zips.len() == 1).then(|| zips[0]))
}

/// The unpacked release in `folder` from an earlier download, if it is complete.
fn unpacked(folder: &Path) -> Option<PathBuf> {
    let package = folder.join("package");
    if !folder.join(COMPLETE).is_file() {
        return None;
    }
    release_root(&package)
}

/// Where in an unpacked .zip the release folder is: at its top, or in its only folder (as
/// releases are zipped, so that unzipping one makes a folder).
fn release_root(package: &Path) -> Option<PathBuf> {
    let is_release = |folder: &Path| {
        folder.join(EXE_NAME).is_file() && folder.join(APP_FOLDER).join(EXE_NAME).is_file()
    };
    if is_release(package) {
        return Some(package.to_path_buf());
    }
    let mut folders = std::fs::read_dir(package)
        .ok()?
        .flatten()
        .filter(|entry| entry.path().is_dir());
    let only = folders.next()?.path();
    (folders.next().is_none() && is_release(&only)).then_some(only)
}

/// Downloads `asset` into `folder`, checks it, and unpacks it. Returns the release folder.
fn download_package(
    asset: &Asset,
    folder: &Path,
    progress: &mut impl FnMut(u8),
) -> Result<PathBuf, String> {
    // Whatever an earlier, unfinished download left.
    if folder.exists() {
        std::fs::remove_dir_all(folder)
            .map_err(|error| format!("Could not clear an earlier download: {error}"))?;
    }
    std::fs::create_dir_all(folder)
        .map_err(|error| format!("Could not save the update: {error}"))?;
    let zip_path = folder.join(&asset.name);
    let result = download_and_unpack(asset, folder, &zip_path, progress);
    // The .zip is not needed once it is unpacked, nor if it was not.
    _ = std::fs::remove_file(&zip_path);
    if result.is_err() {
        _ = std::fs::remove_dir_all(folder);
    }
    result
}

fn download_and_unpack(
    asset: &Asset,
    folder: &Path,
    zip_path: &Path,
    progress: &mut impl FnMut(u8),
) -> Result<PathBuf, String> {
    use std::io::Write;
    let agent = format!("{REPO}/{}", Version::current());
    let request = Request {
        address: &asset.address,
        agent: &agent,
        headers: &[],
        max_bytes: MAX_PACKAGE_BYTES,
        whole: PACKAGE_TIME,
    };
    let mut file = std::fs::File::create(zip_path)
        .map_err(|error| format!("Could not save the update: {error}"))?;
    let mut hash = Sha256::new()?;
    let (mut received, mut percent) = (0_u64, 0_u8);
    progress(0);
    let fetched = download::fetch(&request, |part, total| {
        file.write_all(part)
            .map_err(|error| format!("it could not be saved ({error})"))?;
        hash.add(part)?;
        received += part.len() as u64;
        if let Some(total) = total.filter(|&total| total > 0) {
            let now = (received * 100 / total).min(100) as u8;
            if now != percent {
                percent = now;
                progress(now);
            }
        }
        Ok(())
    });
    match fetched {
        Ok(()) => {}
        Err(Failure::Status(status)) => {
            return Err(format!(
                "Could not download the update: GitHub answered {status}."
            ));
        }
        Err(Failure::Other(reason)) => {
            return Err(format!("Could not download the update: {reason}."));
        }
    }
    file.flush()
        .map_err(|error| format!("Could not save the update: {error}"))?;
    drop(file);

    // GitHub publishes "sha256:<hex>" for each asset: a download that does not match is not kept.
    let actual = hash.finish()?;
    if let Some(expected) = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        && !expected.eq_ignore_ascii_case(&actual)
    {
        return Err(
            "The downloaded update did not match its release's checksum, so it was not kept. \
             Try again later."
                .into(),
        );
    }

    // Unpacked now rather than when it is installed, so a broken download is found here, not
    // after the user has agreed to restart.
    let package = folder.join("package");
    let zip = std::fs::File::open(zip_path)
        .map_err(|error| format!("Could not open the update: {error}"))?;
    zip::ZipArchive::new(zip)
        .and_then(|mut archive| archive.extract(&package))
        .map_err(|_| {
            "The downloaded update is not a .zip that can be opened, so it was not kept. Try \
             again later."
                .to_string()
        })?;
    let root = release_root(&package).ok_or_else(|| {
        format!(
            "The downloaded update does not have {EXE_NAME} with {APP_FOLDER}\\{EXE_NAME} beside \
             it. Get it from GitHub instead."
        )
    })?;
    std::fs::write(folder.join(COMPLETE), "")
        .map_err(|error| format!("Could not save the update: {error}"))?;
    Ok(root)
}

/// Starts the downloaded release's launcher, to install it into this copy's release folder. The
/// app then closes at once: the launcher waits for it, replaces app\, and starts the new version.
pub fn install(update: &Update) -> Result<(), String> {
    start_launcher(&update.package, true)?;
    // Or closing would start it again.
    unschedule()
}

/// Has the update installed when the last window of the app closes.
pub fn schedule(update: &Update) -> Result<(), String> {
    if install_folder().is_none() {
        return Err(NOT_INSTALLED.into());
    }
    downloads()
        .ok_or("There is no folder to remember that in.".to_string())
        .and_then(|folder| write_scheduled(&folder, update.version))
}

fn write_scheduled(folder: &Path, version: Version) -> Result<(), String> {
    std::fs::write(folder.join(ON_CLOSE), version.to_string())
        .map_err(|error| format!("The update could not be set to install on close: {error}"))
}

/// Takes back `schedule`.
pub fn unschedule() -> Result<(), String> {
    match downloads().map(|folder| std::fs::remove_file(folder.join(ON_CLOSE))) {
        Some(Err(error)) if error.kind() != std::io::ErrorKind::NotFound => Err(format!(
            "The update is still set to install when the app closes: {error}"
        )),
        _ => Ok(()),
    }
}

/// The version to install when the app closes, if it is newer than this one.
pub fn scheduled() -> Option<Version> {
    read_scheduled(&downloads()?)
}

fn read_scheduled(folder: &Path) -> Option<Version> {
    let text = std::fs::read_to_string(folder.join(ON_CLOSE)).ok()?;
    Version::parse(&text).filter(|&version| version > Version::current())
}

pub fn is_scheduled(version: Version) -> bool {
    scheduled() == Some(version)
}

/// As a window closes for good: if it is the last one, starts installing the update that is set
/// to be, if any. The app is not started again. If that fails, the update is offered at the next
/// start, rather than tried at each close.
pub fn install_on_close() {
    let Some(version) = scheduled() else { return };
    if other_windows() > 0 {
        return;
    }
    let package = downloads().and_then(|folder| unpacked(&folder.join(version.to_string())));
    let started = unschedule().and_then(|()| {
        start_launcher(&package.ok_or("The downloaded update is missing.")?, false)
    });
    if let Err(error) = started {
        crate::log::log!("could not install {version} on close: {error}");
    }
}

const NOT_INSTALLED: &str = "This copy is not running from a release folder, so it cannot update \
     itself. Get the new version from GitHub.";

/// Starts the launcher in `package`, which waits for this process to end, and starts the app
/// again after the update if `restart`.
fn start_launcher(package: &Path, restart: bool) -> Result<(), String> {
    let target = install_folder().ok_or(NOT_INSTALLED)?;
    let launcher = package.join(EXE_NAME);
    if !launcher.is_file() || !package.join(APP_FOLDER).join(EXE_NAME).is_file() {
        return Err("The downloaded update is missing. Check for updates again.".into());
    }
    std::process::Command::new(&launcher)
        .arg("--apply-update")
        .arg("--target")
        .arg(&target)
        .arg("--wait")
        .arg(std::process::id().to_string())
        .args((!restart).then_some("--no-start"))
        .current_dir(package)
        .spawn()
        .map(drop)
        .map_err(|error| format!("The update could not be started: {error}"))
}

/// At startup, in the background: removes the version an update replaced (app.old, which the
/// launcher normally removes itself), and downloads of versions no newer than this one.
pub fn clean_up() {
    std::thread::spawn(|| {
        if let Some(folder) = install_folder() {
            let old = folder.join(format!("{APP_FOLDER}.old"));
            if old.exists()
                && let Err(error) = std::fs::remove_dir_all(&old)
            {
                crate::log::log!("could not remove the previous version: {error}");
            }
        }
        let Some(downloads) = downloads() else { return };
        let current = Version::current();
        // Right after an update, the launcher that installed it, which runs from its download,
        // may still be closing.
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(2));
            }
            let Ok(entries) = std::fs::read_dir(&downloads) else {
                return;
            };
            let mut busy = false;
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name == ON_CLOSE {
                    // Its update was installed some other way.
                    if read_scheduled(&downloads).is_none() {
                        _ = std::fs::remove_file(entry.path());
                    }
                    continue;
                }
                // A download of a newer version is kept: it is not installed yet.
                if Version::parse(&name.to_string_lossy()).is_some_and(|version| version > current)
                {
                    continue;
                }
                busy |= std::fs::remove_dir_all(entry.path()).is_err();
            }
            if !busy {
                return;
            }
        }
    });
}

/// How many other windows of this copy of the app are open: each is a process of its own, and
/// all of them must close before its files can be replaced.
pub fn other_windows() -> usize {
    let Ok(exe) = std::env::current_exe() else {
        return 0;
    };
    let own = std::process::id();
    processes_named(EXE_NAME)
        .into_iter()
        .filter(|&id| id != own)
        .filter(|&id| process_path(id).is_some_and(|path| same_file(&path, &exe)))
        .count()
}

fn same_file(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

// ---- Windows: processes and SHA-256 -------------------------------------------------------------

#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    process_id: u32,
    default_heap_id: usize,
    module_id: u32,
    threads: u32,
    parent_process_id: u32,
    base_priority: i32,
    flags: u32,
    exe_file: [u16; 260],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> isize;
    fn Process32FirstW(snapshot: isize, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: isize, entry: *mut ProcessEntry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> isize;
    fn QueryFullProcessImageNameW(process: isize, flags: u32, name: *mut u16, size: *mut u32)
    -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

// From tlhelp32.h, winnt.h and handleapi.h.
const TH32CS_SNAPPROCESS: u32 = 0x2;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const INVALID_HANDLE_VALUE: isize = -1;

/// The IDs of the running processes whose exe has this file name.
fn processes_named(name: &str) -> Vec<u32> {
    // SAFETY: a snapshot of the processes, closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut found = Vec::new();
    // SAFETY: an all-zero PROCESSENTRY32W is valid, with its size set as the calls require.
    let mut entry: ProcessEntry = unsafe { std::mem::zeroed() };
    entry.size = size_of::<ProcessEntry>() as u32;
    // SAFETY: the snapshot is open and the entry has its size set.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        let end = entry.exe_file.iter().position(|&c| c == 0).unwrap_or(260);
        if String::from_utf16_lossy(&entry.exe_file[..end]).eq_ignore_ascii_case(name) {
            found.push(entry.process_id);
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: the snapshot is closed once.
    unsafe { CloseHandle(snapshot) };
    found
}

/// The full path of a process's exe, if it can be read.
fn process_path(id: u32) -> Option<PathBuf> {
    // SAFETY: the handle is checked and closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
    if process == 0 {
        return None;
    }
    let mut buffer = vec![0_u16; 32_768];
    let mut size = buffer.len() as u32;
    // SAFETY: `size` is the buffer's length in characters.
    let ok = unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size) };
    // SAFETY: the handle is open and closed once.
    unsafe { CloseHandle(process) };
    (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..size as usize])))
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(
        algorithm: *mut isize,
        id: *const u16,
        implementation: *const u16,
        flags: u32,
    ) -> i32;
    fn BCryptCreateHash(
        algorithm: isize,
        hash: *mut isize,
        object: *mut u8,
        object_size: u32,
        secret: *const u8,
        secret_size: u32,
        flags: u32,
    ) -> i32;
    fn BCryptHashData(hash: isize, input: *const u8, size: u32, flags: u32) -> i32;
    fn BCryptFinishHash(hash: isize, output: *mut u8, size: u32, flags: u32) -> i32;
    fn BCryptDestroyHash(hash: isize) -> i32;
    fn BCryptCloseAlgorithmProvider(algorithm: isize, flags: u32) -> i32;
}

/// SHA-256, with Windows' own cryptography (CNG), added to part by part.
struct Sha256 {
    algorithm: isize,
    hash: isize,
}

impl Sha256 {
    fn new() -> Result<Self, String> {
        let failed = |status: i32| format!("the update could not be checked (error {status:#x})");
        let id: Vec<u16> = "SHA256".encode_utf16().chain([0]).collect();
        let mut algorithm = 0;
        // SAFETY: the name is null-terminated; the handle is closed in drop.
        let status =
            unsafe { BCryptOpenAlgorithmProvider(&mut algorithm, id.as_ptr(), std::ptr::null(), 0) };
        if status != 0 {
            return Err(failed(status));
        }
        let mut sha = Self { algorithm, hash: 0 };
        // SAFETY: the provider is open; CNG keeps the hash object itself when given none.
        let status = unsafe {
            BCryptCreateHash(
                algorithm,
                &mut sha.hash,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
                0,
                0,
            )
        };
        if status != 0 {
            return Err(failed(status));
        }
        Ok(sha)
    }

    fn add(&mut self, bytes: &[u8]) -> Result<(), String> {
        // SAFETY: the hash is open and the bytes are as long as the size given.
        let status = unsafe { BCryptHashData(self.hash, bytes.as_ptr(), bytes.len() as u32, 0) };
        if status == 0 {
            Ok(())
        } else {
            Err(format!("the update could not be checked (error {status:#x})"))
        }
    }

    /// The hash, in hexadecimal.
    fn finish(self) -> Result<String, String> {
        let mut output = [0_u8; 32];
        // SAFETY: SHA-256 is 32 bytes, the size given.
        let status = unsafe { BCryptFinishHash(self.hash, output.as_mut_ptr(), 32, 0) };
        if status != 0 {
            return Err(format!("the update could not be checked (error {status:#x})"));
        }
        Ok(output.iter().map(|byte| format!("{byte:02x}")).collect())
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        // SAFETY: each handle is closed once, if it was opened.
        unsafe {
            if self.hash != 0 {
                BCryptDestroyHash(self.hash);
            }
            BCryptCloseAlgorithmProvider(self.algorithm, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_versions() {
        assert_eq!(Version::parse("v1.2.3"), Some(Version(1, 2, 3)));
        assert_eq!(Version::parse("1.2"), Some(Version(1, 2, 0)));
        assert_eq!(Version::parse("V0.7.10"), Some(Version(0, 7, 10)));
        assert_eq!(Version::parse("Beta-v0.5.0"), Some(Version(0, 5, 0)));
        assert_eq!(Version::parse("v1.2.3-rc.1"), Some(Version(1, 2, 3)));
        assert_eq!(Version::parse("latest"), None);
        assert!(Version(0, 7, 10) > Version(0, 7, 9));
        assert!(Version(1, 0, 0) > Version(0, 99, 99));
    }

    #[test]
    fn the_current_version_is_cargos() {
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn releases_are_read_from_githubs_answer() {
        let json = serde_json::json!({
            "tag_name": "v0.8.0",
            "html_url": "https://github.com/o/r/releases/tag/v0.8.0",
            "body": "  ",
            "assets": [
                { "name": "MarimbaMarkdown-0.8.0-win-x64.zip",
                  "browser_download_url": "https://example.com/x.zip",
                  "digest": "sha256:ab" },
                { "name": "no address" }
            ]
        });
        let release = parse_release(&json);
        assert_eq!(release.tag, "v0.8.0");
        assert_eq!(release.notes, None);
        assert_eq!(release.assets.len(), 1);
        assert_eq!(release.assets[0].digest.as_deref(), Some("sha256:ab"));
    }

    #[test]
    fn the_zip_for_this_machine_is_picked() {
        let asset = |name: &str| Asset {
            name: name.into(),
            address: format!("https://example.com/{name}"),
            digest: None,
        };
        let assets = [
            asset("MarimbaMarkdown-0.8.0-win-arm64.zip"),
            asset("MarimbaMarkdown-0.8.0-win-x64.zip"),
            asset("Source code.zip"),
        ];
        assert_eq!(
            pick_asset(&assets).map(|a| a.name.as_str()),
            Some("MarimbaMarkdown-0.8.0-win-x64.zip")
        );
        // An older release's only .zip, named without an architecture we know, is still taken.
        let one = [asset("MarimbaMarkdown-0.8.0.zip"), asset("notes.txt")];
        assert_eq!(
            pick_asset(&one).map(|a| a.name.as_str()),
            Some("MarimbaMarkdown-0.8.0.zip")
        );
        assert_eq!(pick_asset(&[asset("Other-win-x64.zip")]), None);
    }

    #[test]
    fn a_release_is_found_at_the_top_or_in_its_only_folder() {
        let base = std::env::temp_dir().join(format!("kb-update-test-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&base);
        let make = |root: &Path| {
            std::fs::create_dir_all(root.join(APP_FOLDER)).unwrap();
            std::fs::write(root.join(EXE_NAME), "").unwrap();
            std::fs::write(root.join(APP_FOLDER).join(EXE_NAME), "").unwrap();
        };
        let top = base.join("top");
        make(&top);
        assert_eq!(release_root(&top), Some(top.clone()));
        let nested = base.join("nested");
        make(&nested.join("MarimbaMarkdown"));
        assert_eq!(
            release_root(&nested),
            Some(nested.join("MarimbaMarkdown"))
        );
        let empty = base.join("empty");
        std::fs::create_dir_all(empty.join("one")).unwrap();
        assert_eq!(release_root(&empty), None);
        _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn only_a_newer_version_is_installed_on_close() {
        let folder = std::env::temp_dir().join(format!("kb-on-close-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(read_scheduled(&folder), None);
        let newer = Version(Version::current().0 + 1, 0, 0);
        write_scheduled(&folder, newer).unwrap();
        assert_eq!(read_scheduled(&folder), Some(newer));
        write_scheduled(&folder, Version::current()).unwrap();
        assert_eq!(read_scheduled(&folder), None);
        std::fs::write(folder.join(ON_CLOSE), "").unwrap();
        assert_eq!(read_scheduled(&folder), None);
        _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn sha256_is_windows_own() {
        let mut sha = Sha256::new().unwrap();
        sha.add(b"ab").unwrap();
        sha.add(b"c").unwrap();
        assert_eq!(
            sha.finish().unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}

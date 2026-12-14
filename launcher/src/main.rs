#![windows_subsystem = "windows"]

//! Starts app\SharePointArticleManager.exe from the folder this exe is in, and installs updates
//! (see the app's `src/update.rs`). A port of SharePoint Term Store Manager's launcher.
//!
//! Normal start: passes its command line on to the app and exits.
//!
//! `--apply-update --target <install folder> [--wait <pid>] [--no-start]`: run by the app from a
//! downloaded, unpacked release (never from the install folder itself). Waits for the app to
//! close, replaces the install folder's app\ with the release's (keeping the old one as app.old
//! until the new one is in place), copies the release's top-level files (this launcher) over the
//! installed ones, and starts the app again. If the install folder needs administrator rights, it
//! runs a second, elevated copy of itself just for the file changes (with --no-start), so the app
//! is still started as the user, not as administrator.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

const APP_FOLDER: &str = "app";
const EXE_NAME: &str = "SharePointArticleManager.exe";
const TITLE: &str = "SharePoint Article Manager";
/// The user said no to Windows' administrator prompt.
const ERROR_CANCELLED: i32 = 1223;

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let code = if args.first().is_some_and(|arg| arg == "--apply-update") {
        apply_update(&args[1..])
    } else {
        match here() {
            Some(here) => launch(&here, &args),
            None => {
                message("The app's folder could not be found.", MB_ICONERROR);
                1
            }
        }
    };
    std::process::exit(code);
}

/// The folder this exe is in.
fn here() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

// ---- Starting the app --------------------------------------------------------------------------

fn launch(install: &Path, args: &[OsString]) -> i32 {
    recover_interrupted_update(install);
    let app = install.join(APP_FOLDER);
    let exe = app.join(EXE_NAME);
    if !exe.is_file() {
        message(
            &format!(
                "{APP_FOLDER}\\{EXE_NAME} was not found in {}.\n\nKeep the app folder next to this \
                 file, or download the app again from GitHub.",
                install.display()
            ),
            MB_ICONERROR,
        );
        return 2;
    }
    match std::process::Command::new(&exe)
        .args(args)
        .current_dir(&app)
        .spawn()
    {
        Ok(_) => 0,
        Err(error) => {
            message(&format!("The app could not be started: {error}"), MB_ICONERROR);
            1
        }
    }
}

/// If an update stopped between moving app\ aside and putting the new one in place, puts the old
/// one back.
fn recover_interrupted_update(install: &Path) {
    let app = install.join(APP_FOLDER);
    let old = install.join(format!("{APP_FOLDER}.old"));
    if !app.exists() && old.is_dir() {
        // If this fails, launch says the app is missing.
        _ = std::fs::rename(&old, &app);
    }
}

// ---- Installing an update ----------------------------------------------------------------------

fn apply_update(args: &[OsString]) -> i32 {
    let mut target: Option<PathBuf> = None;
    let mut wait_for = 0_u32;
    let mut start = true;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--target") => target = args.next().map(PathBuf::from),
            Some("--wait") => {
                wait_for = args
                    .next()
                    .and_then(|id| id.to_str()?.parse().ok())
                    .unwrap_or(0);
            }
            Some("--no-start") => start = false,
            _ => {}
        }
    }
    let Some(target) = target.filter(|target| target.is_dir()) else {
        message(
            "The update was not installed: the app's folder was not given, or is not there.",
            MB_ICONERROR,
        );
        return 1;
    };
    let Some(here) = here() else {
        message("The update was not installed: its folder could not be found.", MB_ICONERROR);
        return 1;
    };
    if same_folder(&target, &here) {
        message(
            "The update was not installed: it has to run from the downloaded release, not the \
             app's own folder.",
            MB_ICONERROR,
        );
        return 1;
    }

    if wait_for != 0 && !wait_for_exit(wait_for, Duration::from_secs(120)) {
        message(
            "The update was not installed because the app did not close. Close it and try again.",
            MB_ICONWARNING,
        );
        return 1;
    }

    let mut installed = false;
    let mut problem = None;
    if can_write_to(&target) {
        match install(&here, &target) {
            Ok(()) => installed = true,
            Err(error) => problem = Some(format!("The update was not installed: {error}")),
        }
    } else if is_elevated() {
        problem = Some(format!(
            "The update was not installed: {} cannot be written to, even as administrator.",
            target.display()
        ));
    } else {
        // Only the file changes run as administrator; this copy stays as the user, to start the
        // app afterwards.
        match run_elevated(&here.join(EXE_NAME), &target) {
            // If it failed, the elevated copy has already said why.
            Ok(code) => installed = code == 0,
            Err(ERROR_CANCELLED) => {
                problem = Some(
                    "The update was not installed: Windows needs administrator permission to \
                     replace the app in its folder."
                        .into(),
                );
            }
            Err(code) => {
                problem = Some(format!(
                    "The update was not installed: it could not ask for administrator \
                     permission (error {code})."
                ));
            }
        }
    }

    if let Some(problem) = problem {
        let text = if start {
            format!("{problem}\n\nThe current version will start again.")
        } else {
            problem
        };
        message(&text, MB_ICONWARNING);
    }
    if start {
        launch(&target, &[]);
    }
    if installed { 0 } else { 1 }
}

/// Replaces target\app with source\app, and copies source's top-level files (the launcher) into
/// target. If the new app\ cannot be put in place, the old one is put back.
fn install(source: &Path, target: &Path) -> Result<(), String> {
    let source_app = source.join(APP_FOLDER);
    if !source_app.join(EXE_NAME).is_file() {
        return Err("the downloaded release is incomplete. Check for updates again.".into());
    }
    let app = target.join(APP_FOLDER);
    let staged = target.join(format!("{APP_FOLDER}.new"));
    let old = target.join(format!("{APP_FOLDER}.old"));

    // Copied first, while the current version is still whole: a failure here changes nothing.
    remove_folder(&staged).map_err(|error| error.to_string())?;
    copy_folder(&source_app, &staged).map_err(|error| format!("it could not be copied ({error})"))?;

    remove_folder(&old).map_err(|error| error.to_string())?;
    // The app has just closed; Windows can take a moment to let go of its files.
    if app.exists() {
        retry(|| std::fs::rename(&app, &old)).map_err(|error| {
            format!("the app's files are still in use ({error}). Close every window of the app.")
        })?;
    }
    if let Err(error) = retry(|| std::fs::rename(&staged, &app)) {
        if !app.exists() && old.exists() {
            _ = std::fs::rename(&old, &app);
        }
        return Err(format!("the new version could not be put in place ({error})"));
    }

    // The launcher, and anything else a release puts beside app\. The app itself is already
    // updated, so a failure here (someone has the old launcher open) is left for the next update.
    if let Ok(entries) = std::fs::read_dir(source) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                _ = retry(|| std::fs::copy(&path, target.join(entry.file_name())).map(drop));
            }
        }
    }

    // As much as can be: the app also removes app.old at its next start.
    _ = remove_folder(&old);
    Ok(())
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        let destination = to.join(entry.file_name());
        if path.is_dir() {
            copy_folder(&path, &destination)?;
        } else {
            std::fs::copy(&path, &destination)?;
        }
    }
    Ok(())
}

fn remove_folder(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        retry(|| std::fs::remove_dir_all(path))
    } else {
        Ok(())
    }
}

/// Tries a file change for about ten seconds while something still has the files open.
fn retry<T>(mut action: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut attempt = 1;
    loop {
        match action() {
            Ok(value) => return Ok(value),
            Err(_) if attempt < 20 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(error) => return Err(error),
        }
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let full = |path: &Path| {
        std::fs::canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .trim_end_matches('\\')
            .to_lowercase()
    };
    full(a) == full(b)
}

/// Whether a file can be made in `folder`.
fn can_write_to(folder: &Path) -> bool {
    let probe = folder.join(format!(".write-test-{}", std::process::id()));
    let made = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok();
    if made {
        _ = std::fs::remove_file(&probe);
    }
    made
}

// ---- Windows -----------------------------------------------------------------------------------

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> isize;
    fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
    fn GetExitCodeProcess(process: isize, code: *mut u32) -> i32;
    fn GetCurrentProcess() -> isize;
    fn CloseHandle(handle: isize) -> i32;
    fn GetLastError() -> u32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: isize, access: u32, token: *mut isize) -> i32;
    fn GetTokenInformation(
        token: isize,
        class: u32,
        information: *mut core::ffi::c_void,
        length: u32,
        returned: *mut u32,
    ) -> i32;
}

#[repr(C)]
struct ShellExecuteInfo {
    size: u32,
    mask: u32,
    window: isize,
    verb: *const u16,
    file: *const u16,
    parameters: *const u16,
    directory: *const u16,
    show: i32,
    instance: isize,
    id_list: *mut core::ffi::c_void,
    class: *const u16,
    class_key: isize,
    hot_key: u32,
    icon_or_monitor: isize,
    process: isize,
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteExW(info: *mut ShellExecuteInfo) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(owner: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

// From winnt.h, synchapi.h, shellapi.h and winuser.h.
const SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_OBJECT_0: u32 = 0;
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_ELEVATION: u32 = 20;
const SEE_MASK_NOCLOSEPROCESS: u32 = 0x40;
const SW_HIDE: i32 = 0;
const INFINITE: u32 = u32::MAX;
const MB_ICONERROR: u32 = 0x10;
const MB_ICONWARNING: u32 = 0x30;
const MB_SETFOREGROUND: u32 = 0x1_0000;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Waits for a process to end; true if it did (or was gone already).
fn wait_for_exit(id: u32, timeout: Duration) -> bool {
    // SAFETY: the handle is checked and closed below.
    let process = unsafe { OpenProcess(SYNCHRONIZE, 0, id) };
    if process == 0 {
        return true;
    }
    // SAFETY: the handle is open, and closed once.
    let ended = unsafe { WaitForSingleObject(process, timeout.as_millis() as u32) } == WAIT_OBJECT_0;
    unsafe { CloseHandle(process) };
    ended
}

/// Whether this process runs as administrator.
fn is_elevated() -> bool {
    let mut token = 0;
    // SAFETY: the pseudo-handle needs no closing; the token is closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    let (mut elevated, mut length) = (0_u32, 0_u32);
    // SAFETY: TOKEN_ELEVATION is one 32-bit number, the size given.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TOKEN_ELEVATION,
            (&raw mut elevated).cast(),
            size_of::<u32>() as u32,
            &mut length,
        )
    };
    // SAFETY: the token is open, and closed once.
    unsafe { CloseHandle(token) };
    ok != 0 && elevated != 0
}

/// Runs `launcher --apply-update --target <target> --no-start` as administrator and waits for
/// it: its exit code, or the Windows error that stopped it starting.
fn run_elevated(launcher: &Path, target: &Path) -> Result<i32, i32> {
    let (verb, file) = (wide("runas"), wide(&launcher.to_string_lossy()));
    let parameters = wide(&format!(
        "--apply-update --target \"{}\" --no-start",
        target.display()
    ));
    let directory = launcher
        .parent()
        .map(|folder| wide(&folder.to_string_lossy()));
    let mut info = ShellExecuteInfo {
        size: size_of::<ShellExecuteInfo>() as u32,
        mask: SEE_MASK_NOCLOSEPROCESS,
        window: 0,
        verb: verb.as_ptr(),
        file: file.as_ptr(),
        parameters: parameters.as_ptr(),
        directory: directory.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
        show: SW_HIDE,
        instance: 0,
        id_list: std::ptr::null_mut(),
        class: std::ptr::null(),
        class_key: 0,
        hot_key: 0,
        icon_or_monitor: 0,
        process: 0,
    };
    // SAFETY: the strings are null-terminated and outlive the call; the size is set.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        // SAFETY: no other call has been made since.
        return Err(unsafe { GetLastError() } as i32);
    }
    if info.process == 0 {
        return Ok(1);
    }
    let mut code = 1_u32;
    // SAFETY: the process handle is open, and closed once.
    unsafe {
        WaitForSingleObject(info.process, INFINITE);
        GetExitCodeProcess(info.process, &mut code);
        CloseHandle(info.process);
    }
    Ok(code as i32)
}

fn message(text: &str, icon: u32) {
    let (text, title) = (wide(text), wide(TITLE));
    // SAFETY: both strings are null-terminated.
    unsafe { MessageBoxW(0, text.as_ptr(), title.as_ptr(), icon | MB_SETFOREGROUND) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A release folder in a temporary folder of its own, with a file in its app\ that says
    /// which version it is.
    fn release(base: &Path, name: &str, version: &str) -> PathBuf {
        let root = base.join(name);
        std::fs::create_dir_all(root.join(APP_FOLDER).join("en-us")).unwrap();
        std::fs::write(root.join(EXE_NAME), format!("launcher {version}")).unwrap();
        std::fs::write(root.join(APP_FOLDER).join(EXE_NAME), format!("app {version}")).unwrap();
        std::fs::write(root.join(APP_FOLDER).join("en-us").join("x.mui"), version).unwrap();
        root
    }

    #[test]
    fn an_update_replaces_app_and_the_launcher() {
        let base = std::env::temp_dir().join(format!("kb-launcher-test-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&base);
        let installed = release(&base, "installed", "1");
        // A file only the old version had goes with it.
        std::fs::write(installed.join(APP_FOLDER).join("gone.dll"), "").unwrap();
        let download = release(&base, "download", "2");

        install(&download, &installed).unwrap();

        let read = |path: PathBuf| std::fs::read_to_string(path).unwrap();
        assert_eq!(read(installed.join(EXE_NAME)), "launcher 2");
        assert_eq!(read(installed.join(APP_FOLDER).join(EXE_NAME)), "app 2");
        assert_eq!(read(installed.join(APP_FOLDER).join("en-us").join("x.mui")), "2");
        assert!(!installed.join(APP_FOLDER).join("gone.dll").exists());
        assert!(!installed.join("app.old").exists());
        assert!(!installed.join("app.new").exists());
        _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_incomplete_release_changes_nothing() {
        let base = std::env::temp_dir().join(format!("kb-launcher-bad-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&base);
        let installed = release(&base, "installed", "1");
        let download = base.join("download");
        std::fs::create_dir_all(&download).unwrap();
        assert!(install(&download, &installed).is_err());
        assert_eq!(
            std::fs::read_to_string(installed.join(APP_FOLDER).join(EXE_NAME)).unwrap(),
            "app 1"
        );
        _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_interrupted_update_is_undone() {
        let base = std::env::temp_dir().join(format!("kb-launcher-undo-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&base);
        let installed = release(&base, "installed", "1");
        std::fs::rename(installed.join(APP_FOLDER), installed.join("app.old")).unwrap();
        recover_interrupted_update(&installed);
        assert!(installed.join(APP_FOLDER).join(EXE_NAME).is_file());
        _ = std::fs::remove_dir_all(&base);
    }
}

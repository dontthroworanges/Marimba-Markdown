//! Making the app the default for Markdown files. Windows lets only the user choose a default
//! app, so the app registers itself as one that opens Markdown files (for this user, in HKCU:
//! it needs no installer or administrator) and opens the page of Windows Settings where they
//! choose it.

use super::APP_NAME;

/// What Windows calls the app's kind of file.
const PROG_ID: &str = "MarimbaMarkdown.Markdown";
/// The kind of file and the app's name it was registered with when it was called SharePoint
/// Article Manager.
const OLD_PROG_ID: &str = "SharePointArticleManager.Markdown";
const OLD_APP_NAME: &str = "SharePoint Article Manager";
const EXTENSIONS: [&str; 2] = [".md", ".markdown"];
/// The resource ID of Markdown files' icon in the exe (see build.rs): a page with the app's
/// badge, as Office's documents have. The app's own icon is ID 1.
const FILE_ICON_ID: u32 = 2;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegSetKeyValueW(
        key: isize,
        subkey: *const u16,
        name: *const u16,
        kind: u32,
        data: *const core::ffi::c_void,
        size: u32,
    ) -> u32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegDeleteTreeW(key: isize, subkey: *const u16) -> u32;
    fn RegDeleteKeyValueW(key: isize, subkey: *const u16, name: *const u16) -> u32;
    fn RegGetValueW(
        key: isize,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut core::ffi::c_void,
        size: *mut u32,
    ) -> u32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHChangeNotify(
        event: i32,
        flags: u32,
        item1: *const core::ffi::c_void,
        item2: *const core::ffi::c_void,
    );
}

#[link(name = "shlwapi")]
unsafe extern "system" {
    fn AssocQueryStringW(
        flags: u32,
        string: i32,
        association: *const u16,
        extra: *const u16,
        out: *mut u16,
        length: *mut u32,
    ) -> i32;
}

// From winreg.h, winnt.h, shlobj_core.h and shlwapi.h.
const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
const REG_SZ: u32 = 1;
const RRF_RT_REG_SZ: u32 = 0x2;
const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
const ASSOCF_NONE: u32 = 0;
const ASSOCSTR_EXECUTABLE: i32 = 2;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Whether Markdown files open in this copy of the app (all of their extensions).
pub fn is_default() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe = exe.to_string_lossy().to_lowercase();
    EXTENSIONS
        .iter()
        .all(|extension| program_for(extension).is_some_and(|path| path.to_lowercase() == exe))
}

/// The program that opens files with `extension`.
fn program_for(extension: &str) -> Option<String> {
    let extension = wide(extension);
    let mut buffer = vec![0_u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: the strings are null-terminated, and `length` is the buffer's size in characters.
    let result = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_EXECUTABLE,
            extension.as_ptr(),
            std::ptr::null(),
            buffer.as_mut_ptr(),
            &mut length,
        )
    };
    if result != 0 {
        return None;
    }
    let end = buffer.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&buffer[..end]))
}

/// Registers the app, then opens its page in Settings › Apps › Default apps.
pub fn choose() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    remove_old_registration();
    for (key, name, value) in registration(&exe.to_string_lossy()) {
        set(&key, &name, &value)
            .map_err(|code| std::io::Error::from_raw_os_error(code as i32).to_string())?;
    }
    // SAFETY: this event takes no items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, 0, std::ptr::null(), std::ptr::null()) };
    let page = format!(
        "ms-settings:defaultapps?registeredAppUser={}",
        APP_NAME.replace(' ', "%20")
    );
    if super::shell_open(&page) {
        Ok(())
    } else {
        Err("Windows Settings did not open".into())
    }
}

/// Takes away the registration the app made under its old name, so Default apps and Open with
/// do not offer it beside Marimba Markdown. What is not there is skipped.
fn remove_old_registration() {
    let delete_tree = |key: &str| {
        let key = wide(key);
        // SAFETY: the string is null-terminated.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
    };
    let delete_value = |key: &str, name: &str| {
        let (key, name) = (wide(key), wide(name));
        // SAFETY: the strings are null-terminated.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
    };
    delete_tree(&format!(r"Software\Classes\{OLD_PROG_ID}"));
    delete_tree(&format!(r"Software\{OLD_APP_NAME}"));
    delete_value(r"Software\RegisteredApplications", OLD_APP_NAME);
    for extension in EXTENSIONS {
        delete_value(
            &format!(r"Software\Classes\{extension}\OpenWithProgids"),
            OLD_PROG_ID,
        );
    }
}

/// Markdown files' icon, in the app at `exe`.
fn file_icon(exe: &str) -> String {
    format!("\"{exe}\",-{FILE_ICON_ID}")
}

/// Gives Markdown files their own icon where this copy of the app was registered before they
/// had one (with the app's icon), as `choose` registers it now. Registrations of other copies,
/// and none at all, are left as they are.
pub fn update_registration() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let exe = exe.to_string_lossy();
    let key = format!(r"Software\Classes\{PROG_ID}\DefaultIcon");
    if get(&key, "").is_none_or(|icon| !icon.eq_ignore_ascii_case(&format!("\"{exe}\",0"))) {
        return;
    }
    for (key, name, value) in registration(&exe) {
        if let Err(code) = set(&key, &name, &value) {
            crate::log::log!("could not update {key}: error {code}");
            return;
        }
    }
    crate::log::log!("Markdown files now have their own icon");
    // SAFETY: this event takes no items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, 0, std::ptr::null(), std::ptr::null()) };
}

/// A string under HKCU, if it is there.
fn get(key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut buffer = vec![0_u16; 2048];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: the strings are null-terminated, and `size` is the buffer's size in bytes.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if code != 0 {
        return None;
    }
    let end = buffer.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&buffer[..end]))
}

/// What to register for the app at `exe`: key (under HKCU), value name ("" for the key's
/// default) and value.
fn registration(exe: &str) -> Vec<(String, String, String)> {
    let entry =
        |key: &str, name: &str, value: &str| (key.to_string(), name.to_string(), value.to_string());
    let class = format!(r"Software\Classes\{PROG_ID}");
    let capabilities = format!(r"Software\{APP_NAME}\Capabilities");
    let icon = format!("\"{exe}\",0");
    let mut entries = vec![
        entry(&class, "", "Markdown File"),
        entry(&format!(r"{class}\DefaultIcon"), "", &file_icon(exe)),
        entry(
            &format!(r"{class}\Application"),
            "ApplicationName",
            APP_NAME,
        ),
        entry(
            &format!(r"{class}\shell\open\command"),
            "",
            &format!("\"{exe}\" \"%1\""),
        ),
        entry(&capabilities, "ApplicationName", APP_NAME),
        entry(
            &capabilities,
            "ApplicationDescription",
            "Create and edit Markdown files for SharePoint knowledge bases",
        ),
        entry(&capabilities, "ApplicationIcon", &icon),
        entry(r"Software\RegisteredApplications", APP_NAME, &capabilities),
    ];
    for extension in EXTENSIONS {
        entries.push(entry(
            &format!(r"{capabilities}\FileAssociations"),
            extension,
            PROG_ID,
        ));
        // Offers the app in Open with.
        entries.push(entry(
            &format!(r"Software\Classes\{extension}\OpenWithProgids"),
            PROG_ID,
            "",
        ));
    }
    entries
}

/// Sets a string under HKCU, with the keys above it.
fn set(key: &str, name: &str, value: &str) -> Result<(), u32> {
    let (key, name, value) = (wide(key), wide(name), wide(value));
    // SAFETY: the strings are null-terminated, and the size is the value's in bytes.
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    };
    if code == 0 { Ok(()) } else { Err(code) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_with_spaces_are_quoted() {
        let entries = registration(r"C:\My Apps\App.exe");
        let command = entries
            .iter()
            .find(|(key, ..)| key.ends_with(r"shell\open\command"))
            .unwrap();
        assert_eq!(command.2, r#""C:\My Apps\App.exe" "%1""#);
    }

    #[test]
    fn markdown_files_have_their_own_icon() {
        let entries = registration(r"C:\My Apps\App.exe");
        let icon = |suffix: &str| {
            entries
                .iter()
                .find(|(key, name, _)| key.ends_with(suffix) || name == suffix)
                .map(|entry| entry.2.clone())
                .unwrap()
        };
        assert_eq!(icon(r"\DefaultIcon"), r#""C:\My Apps\App.exe",-2"#);
        // The app itself keeps the app's icon.
        assert_eq!(icon("ApplicationIcon"), r#""C:\My Apps\App.exe",0"#);
    }

    #[test]
    fn every_extension_is_registered() {
        let entries = registration("app.exe");
        for extension in EXTENSIONS {
            assert!(entries.iter().any(|(key, name, value)| {
                key.ends_with("FileAssociations") && name == extension && value == PROG_ID
            }));
        }
    }
}

//! Sharing a file that OneDrive syncs, from SharePoint or OneDrive, as Word does: Share, Copy
//! Link, Manage Access, View Online and Version History.
//!
//! The app does not sign in or call Microsoft Graph. The OneDrive app adds these commands to
//! Explorer's right-click menu for the files it syncs, so the app finds them in the file's own
//! shell menu and runs them there: OneDrive shows its own dialogs, signed in as the user.
//!
//! Whether a file is synced: OneDrive lists the folders it syncs (the user's OneDrive, and each
//! SharePoint library or shortcut) under `HKCU\Software\SyncEngines\Providers\OneDrive`, each
//! with the folder on this computer as `MountPoint`.

use std::path::{Path, PathBuf};

/// OneDrive's commands, as the File tab and the Share button offer them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Share,
    CopyLink,
    ManageAccess,
    ViewOnline,
    VersionHistory,
}

impl Action {
    /// The command's verb in the file's shell menu. OneDrive names its commands by these, the
    /// same in every language. They are not documented, so a OneDrive update could change them:
    /// one that is missing is reported, never guessed at.
    fn verb(self) -> &'static str {
        match self {
            Self::Share => "{5250E46F-BB09-D602-5891-F476DC89B701}",
            Self::CopyLink => "{5250E46F-BB09-D602-5891-F476DC89B702}",
            Self::ManageAccess => "{5250E46F-BB09-D602-5891-F476DC89B703}",
            Self::ViewOnline => "{5250E46F-BB09-D602-5891-F476DC89B704}",
            Self::VersionHistory => "{5250E46F-BB09-D602-5891-F476DC89B705}",
        }
    }

    /// What the command is called in messages.
    pub fn name(self) -> &'static str {
        match self {
            Self::Share => "Share",
            Self::CopyLink => "Copy Link",
            Self::ManageAccess => "Manage Access",
            Self::ViewOnline => "View Online",
            Self::VersionHistory => "Version History",
        }
    }
}

/// The Share button's menu: key, label and command, as Word's Share menu has them.
pub const SHARE_MENU: [(&str, &str, Action); 3] = [
    ("share", "Share…", Action::Share),
    ("copy-link", "Copy Link…", Action::CopyLink),
    ("manage-access", "Manage Access…", Action::ManageAccess),
];

/// Whether OneDrive syncs `path`: it is in one of the folders OneDrive syncs.
pub fn is_synced(path: &Path) -> bool {
    synced_folder(path, &mount_points()).is_some()
}

/// The folder OneDrive syncs that holds `path`, of `folders`: the deepest, as a SharePoint
/// library added as a shortcut sits inside the user's OneDrive folder.
fn synced_folder<'a>(path: &Path, folders: &'a [PathBuf]) -> Option<&'a PathBuf> {
    let path = lower(path);
    folders
        .iter()
        .filter(|folder| {
            let folder = lower(folder);
            let folder = folder.trim_end_matches('\\');
            !folder.is_empty()
                && path
                    .strip_prefix(folder)
                    .is_some_and(|rest| rest.starts_with('\\'))
        })
        .max_by_key(|folder| folder.as_os_str().len())
}

/// A path to compare: lowercase, with backslashes, as Windows paths are case-insensitive.
fn lower(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(key: isize, subkey: *const u16, options: u32, access: u32, out: *mut isize)
    -> u32;
    fn RegEnumKeyExW(
        key: isize,
        index: u32,
        name: *mut u16,
        length: *mut u32,
        reserved: *mut u32,
        class: *mut u16,
        class_length: *mut u32,
        written: *mut u64,
    ) -> u32;
    fn RegGetValueW(
        key: isize,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut core::ffi::c_void,
        size: *mut u32,
    ) -> u32;
    fn RegCloseKey(key: isize) -> u32;
}

// From winreg.h and winnt.h.
const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
pub(super) const HKEY_LOCAL_MACHINE: isize = 0x8000_0002_u32 as i32 as isize;
const KEY_READ: u32 = 0x2_0019;
const RRF_RT_REG_SZ: u32 = 0x2;
const ERROR_SUCCESS: u32 = 0;

pub(super) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The folders on this computer that OneDrive syncs, for this user.
fn mount_points() -> Vec<PathBuf> {
    subkey_values(
        HKEY_CURRENT_USER,
        r"Software\SyncEngines\Providers\OneDrive",
        "MountPoint",
    )
    .into_iter()
    .map(|(_, folder)| PathBuf::from(folder))
    .collect()
}

/// The web address of each folder that OneDrive syncs, as it lists them (spaces and all), and the
/// folder on this computer.
pub(super) fn synced_addresses() -> Vec<(String, PathBuf)> {
    const PROVIDERS: &str = r"Software\SyncEngines\Providers\OneDrive";
    let values = |value| subkey_values(HKEY_CURRENT_USER, PROVIDERS, value);
    // FullRemotePath is the folder that is synced, where that is not the whole library, whose
    // address is UrlNamespace. OneDrive does not give it for every folder.
    let (folders, libraries) = (values("FullRemotePath"), values("UrlNamespace"));
    values("MountPoint")
        .into_iter()
        .filter_map(|(key, mount)| {
            let (_, address) = folders
                .iter()
                .chain(&libraries)
                .find(|(other, _)| *other == key)?;
            Some((address.clone(), PathBuf::from(mount)))
        })
        .collect()
}

/// The text of `value` in each of `key`'s subkeys that has it, with the subkey's name.
pub(super) fn subkey_values(root: isize, key: &str, value: &str) -> Vec<(String, String)> {
    let path = wide(key);
    let mut key = 0;
    // SAFETY: the subkey is null-terminated and `key` is a valid place to write.
    if unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &mut key) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let value = wide(value);
    let mut values = Vec::new();
    for index in 0.. {
        let mut name = [0_u16; 256];
        let mut length = name.len() as u32;
        // SAFETY: `name` holds `length` characters; the optional outputs are null.
        let result = unsafe {
            RegEnumKeyExW(
                key,
                index,
                name.as_mut_ptr(),
                &mut length,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if result != ERROR_SUCCESS {
            break;
        }
        let subkey: Vec<u16> = name[..length as usize].iter().copied().chain([0]).collect();
        let mut buffer = vec![0_u16; 1024];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: the names are null-terminated; `size` is the buffer's size in bytes.
        let read = unsafe {
            RegGetValueW(
                key,
                subkey.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if read == ERROR_SUCCESS {
            let text = String::from_utf16_lossy(&buffer[..size as usize / 2]);
            let text = text.trim_end_matches('\0');
            if !text.is_empty() {
                let name = String::from_utf16_lossy(&name[..length as usize]);
                values.push((name, text.to_string()));
            }
        }
    }
    // SAFETY: `key` was opened above.
    unsafe { RegCloseKey(key) };
    values
}

/// Runs OneDrive's `action` on the file at `path`, its dialogs owned by `window`. OneDrive's
/// shell commands want a thread of their own in a single-threaded apartment, which this makes
/// and waits for: call it off the UI thread.
pub fn run(action: Action, path: &Path, window: isize) -> Result<(), String> {
    let path = path.to_path_buf();
    in_apartment(move || invoke(action, &path, window))
}

/// Runs `work`, which uses OneDrive's COM objects, on a thread of its own in a single-threaded
/// apartment, and waits for it.
pub(super) fn in_apartment<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    std::thread::spawn(move || {
        // SAFETY: this thread was made for the work and has no apartment yet.
        let initialized =
            unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) };
        if initialized < 0 {
            return Err(format!("COM could not start (0x{initialized:08X})"));
        }
        let result = work();
        // SAFETY: matches the CoInitializeEx above, after the work has released its objects.
        unsafe { CoUninitialize() };
        result
    })
    .join()
    .unwrap_or_else(|_| Err("OneDrive's command stopped unexpectedly".into()))
}

#[repr(C)]
pub(super) struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);

const IID_ISHELLITEM: Guid = Guid(
    0x43826d1e,
    0xe718,
    0x42ee,
    [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
);
const IID_ICONTEXTMENU: Guid = Guid(
    0x000214e4,
    0,
    0,
    [0xc0, 0, 0, 0, 0, 0, 0, 0x46],
);
/// The shell's own UI objects for an item, such as its right-click menu.
const BHID_SFUIOBJECT: Guid = Guid(
    0x3981e225,
    0xf559,
    0x11d3,
    [0x8e, 0x3a, 0x00, 0xc0, 0x4f, 0x68, 0x37, 0xd5],
);

pub(super) type Unknown = *mut *const usize;

/// IShellItem's methods after IUnknown's (shobjidl_core.h).
#[repr(C)]
struct ShellItemVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(Unknown) -> u32,
    bind_to_handler: unsafe extern "system" fn(
        Unknown,
        *mut core::ffi::c_void,
        *const Guid,
        *const Guid,
        *mut Unknown,
    ) -> i32,
}

/// IContextMenu (shobjidl_core.h).
#[repr(C)]
struct ContextMenuVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(Unknown) -> u32,
    query_context_menu: unsafe extern "system" fn(Unknown, isize, u32, u32, u32, u32) -> i32,
    invoke_command: unsafe extern "system" fn(Unknown, *const InvokeInfo) -> i32,
    get_command_string: unsafe extern "system" fn(Unknown, usize, u32, *mut u32, *mut u8, u32) -> i32,
}

/// CMINVOKECOMMANDINFOEX (shobjidl_core.h).
#[repr(C)]
struct InvokeInfo {
    size: u32,
    mask: u32,
    window: isize,
    verb: *const u8,
    parameters: *const u8,
    directory: *const u8,
    show: i32,
    hot_key: u32,
    icon: isize,
    title: *const u8,
    verb_w: *const u16,
    parameters_w: *const u16,
    directory_w: *const u16,
    title_w: *const u16,
    point: [i32; 2],
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut core::ffi::c_void, flags: u32) -> i32;
    fn CoUninitialize();
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromParsingName(
        path: *const u16,
        context: *mut core::ffi::c_void,
        iid: *const Guid,
        out: *mut Unknown,
    ) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreatePopupMenu() -> isize;
    fn DestroyMenu(menu: isize) -> i32;
    fn GetMenuItemCount(menu: isize) -> i32;
    fn GetMenuItemID(menu: isize, position: i32) -> u32;
}

const COINIT_APARTMENTTHREADED: u32 = 0x2;
const CMF_NORMAL: u32 = 0;
const GCS_VERBW: u32 = 4;
const CMIC_MASK_UNICODE: u32 = 0x4000;
const CMIC_MASK_FLAG_LOG_USAGE: u32 = 0x0400_0000;
const SW_SHOWNORMAL: i32 = 1;
/// The first command id the menu is given; ids are offsets from it.
const FIRST: u32 = 1;

/// Releases a COM object when dropped.
pub(super) struct Released<V>(pub Unknown, pub std::marker::PhantomData<V>);

impl<V> Released<V> {
    /// SAFETY: `object` is a live COM object whose vtable starts as `V` does.
    pub(super) unsafe fn vtbl(&self) -> &V {
        unsafe { &*(*self.0).cast::<V>() }
    }
}

impl<V> Drop for Released<V> {
    fn drop(&mut self) {
        // SAFETY: every COM vtable starts with IUnknown's, Release third.
        unsafe {
            let release: unsafe extern "system" fn(Unknown) -> u32 = std::mem::transmute(*(*self.0).add(2));
            release(self.0);
        }
    }
}

/// Runs the command, on a thread in an apartment (see `in_apartment`).
fn invoke(action: Action, path: &Path, window: isize) -> Result<(), String> {
    let file = wide(&path.to_string_lossy());
    let mut item: Unknown = std::ptr::null_mut();
    // SAFETY: the path is null-terminated and `item` a valid place to write.
    let hr = unsafe {
        SHCreateItemFromParsingName(file.as_ptr(), std::ptr::null_mut(), &IID_ISHELLITEM, &mut item)
    };
    if hr < 0 || item.is_null() {
        return Err(format!("Windows could not find the file (0x{hr:08X})"));
    }
    let item = Released::<ShellItemVtbl>(item, std::marker::PhantomData);
    let mut menu_object: Unknown = std::ptr::null_mut();
    // SAFETY: `item` is a live IShellItem; the GUIDs outlive the call.
    let hr = unsafe {
        (item.vtbl().bind_to_handler)(
            item.0,
            std::ptr::null_mut(),
            &BHID_SFUIOBJECT,
            &IID_ICONTEXTMENU,
            &mut menu_object,
        )
    };
    if hr < 0 || menu_object.is_null() {
        return Err(format!("The file's menu could not be read (0x{hr:08X})"));
    }
    let context_menu = Released::<ContextMenuVtbl>(menu_object, std::marker::PhantomData);
    // SAFETY: CreatePopupMenu has no preconditions; the menu is destroyed below.
    let menu = unsafe { CreatePopupMenu() };
    if menu == 0 {
        return Err("A menu could not be made".into());
    }
    // SAFETY: `context_menu` is live; the menu is ours, with ids from FIRST.
    let filled = unsafe {
        let vtbl = context_menu.vtbl();
        let hr = (vtbl.query_context_menu)(context_menu.0, menu, 0, FIRST, 0x7FFF, CMF_NORMAL);
        if hr < 0 {
            Err(format!("The file's menu could not be read (0x{hr:08X})"))
        } else {
            Ok(find_verb(&context_menu, menu, action.verb()))
        }
    };
    let result = filled.and_then(|offset| {
        let offset = offset.ok_or_else(|| {
            format!(
                "OneDrive does not offer {} for this file. Check that OneDrive is running and \
                 signed in.",
                action.name()
            )
        })?;
        let info = InvokeInfo {
            size: size_of::<InvokeInfo>() as u32,
            mask: CMIC_MASK_UNICODE | CMIC_MASK_FLAG_LOG_USAGE,
            window,
            // MAKEINTRESOURCE: the command's offset, not a verb name.
            verb: offset as *const u8,
            parameters: std::ptr::null(),
            directory: std::ptr::null(),
            show: SW_SHOWNORMAL,
            hot_key: 0,
            icon: 0,
            title: std::ptr::null(),
            verb_w: offset as *const u16,
            parameters_w: std::ptr::null(),
            directory_w: std::ptr::null(),
            title_w: std::ptr::null(),
            point: [0, 0],
        };
        // SAFETY: `context_menu` is live and filled the menu; `info` outlives the call.
        let hr = unsafe { (context_menu.vtbl().invoke_command)(context_menu.0, &info) };
        if hr < 0 {
            Err(format!("OneDrive could not run {} (0x{hr:08X})", action.name()))
        } else {
            Ok(())
        }
    });
    // SAFETY: the menu was made above and is not used after this.
    unsafe { DestroyMenu(menu) };
    drop(context_menu);
    drop(item);
    result
}

/// The offset of the command with `verb` in `menu`, filled by `context_menu`.
///
/// SAFETY: `context_menu` is live and filled `menu` with ids from FIRST.
unsafe fn find_verb(
    context_menu: &Released<ContextMenuVtbl>,
    menu: isize,
    verb: &str,
) -> Option<usize> {
    // SAFETY: as the caller promises.
    let (count, vtbl) = unsafe { (GetMenuItemCount(menu), context_menu.vtbl()) };
    (0..count).find_map(|position| {
        // SAFETY: `position` is within the menu.
        let id = unsafe { GetMenuItemID(menu, position) };
        // Separators are 0, and submenus u32::MAX.
        if id < FIRST || id == u32::MAX {
            return None;
        }
        let offset = (id - FIRST) as usize;
        let mut name = [0_u16; 128];
        // SAFETY: GCS_VERBW writes at most `name.len()` characters, null-terminated.
        let hr = unsafe {
            (vtbl.get_command_string)(
                context_menu.0,
                offset,
                GCS_VERBW,
                std::ptr::null_mut(),
                name.as_mut_ptr().cast(),
                name.len() as u32,
            )
        };
        if hr < 0 {
            return None;
        }
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..end])
            .eq_ignore_ascii_case(verb)
            .then_some(offset)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opens OneDrive's Version History for a real synced file, which shares or changes nothing:
    /// `KB_CLOUD_FILE=<path> cargo test live_version_history -- --ignored`.
    #[test]
    #[ignore = "needs OneDrive and a synced file in KB_CLOUD_FILE"]
    fn live_version_history() {
        let path = PathBuf::from(std::env::var("KB_CLOUD_FILE").unwrap());
        assert!(is_synced(&path));
        assert!(!is_synced(Path::new(r"C:\Windows\win.ini")));
        let started = std::time::Instant::now();
        let result = run(Action::VersionHistory, &path, 0);
        eprintln!("result {result:?} in {:?}", started.elapsed());
        result.unwrap();
    }

    #[test]
    fn the_deepest_synced_folder_holds_the_file() {
        let folders = [
            PathBuf::from(r"C:\Users\me\OneDrive - Contoso"),
            PathBuf::from(r"C:\Users\me\OneDrive - Contoso\Shortcuts\Docs"),
            PathBuf::from(r"C:\Users\me\OneDrive - Contoso Archive"),
        ];
        let found = |path: &str| synced_folder(Path::new(path), &folders).cloned();
        assert_eq!(
            found(r"c:\users\me\onedrive - contoso\shortcuts\docs\a.md"),
            Some(folders[1].clone())
        );
        assert_eq!(found(r"C:\Users\me\OneDrive - Contoso\a.md"), Some(folders[0].clone()));
        // A folder whose name only starts the same way is another folder.
        assert_eq!(found(r"C:\Users\me\OneDrive - Contoso Archive\a.md"), Some(folders[2].clone()));
        assert_eq!(found(r"C:\Users\me\OneDrive - Contosoish\a.md"), None);
        assert_eq!(found(r"C:\Users\me\Documents\a.md"), None);
    }
}

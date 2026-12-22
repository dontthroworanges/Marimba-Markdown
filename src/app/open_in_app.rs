//! Files opened with SharePoint's Open in app.
//!
//! When the file's library is synced, OneDrive opens the file in its synced folder, as any other.
//! When it is not, OneDrive downloads the file to a hidden folder, `OneDriveCloudTemp\<random
//! name>\` in the user's profile, opens it from there, and uploads what is saved to it. It deletes
//! the copy some weeks later, so File › Open recent does not list it.
//!
//! The library may have been synced since the copy was made: then the same file is also in a
//! lasting folder, which Open recent can list. Windows has each sync app register an object that
//! gives a file's web address (`IStorageProviderUriSource`). For a temporary copy OneDrive's has
//! the random folder in it, which is taken out here; OneDrive's list of the folders it syncs then
//! says where that address is on this computer. (The object can give the path at an address too,
//! but when the library is not synced it answers with one in the temporary folder.) The file found
//! is used only if OneDrive gives it the same id as the copy.

use super::cloud::{self, Guid, Released, Unknown, wide};
use std::ffi::c_void;
use std::marker::PhantomData;
use std::path::{Component, Path, PathBuf};
use windows_core::HSTRING;

/// The folder in the user's profile that OneDrive keeps the copies in.
const FOLDER: &str = "OneDriveCloudTemp";

/// Whether `path` is a copy that OneDrive made to open a file from SharePoint.
pub fn is_temporary(path: &Path) -> bool {
    random_folder(path).is_some()
}

/// The folder with a random name that holds the temporary copy at `path`.
fn random_folder(path: &Path) -> Option<String> {
    let mut parts = path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy()),
        _ => None,
    });
    parts.find(|name| name.eq_ignore_ascii_case(FOLDER))?;
    let folder = parts.next()?;
    // The file itself comes after it.
    parts.next().map(|_| folder.into_owned())
}

/// The same file as the temporary copy at `copy`, in a folder that OneDrive syncs; None when its
/// library is not synced. Takes a moment, and waits for a thread of its own: call it off the UI
/// thread.
pub fn synced_original(copy: &Path) -> Result<Option<PathBuf>, String> {
    let Some(folder) = random_folder(copy) else {
        return Ok(None);
    };
    let copy = copy.to_path_buf();
    cloud::in_apartment(move || {
        let source = UriSource::of_onedrive()?;
        let address = source.address(&copy)?;
        let Some(id) = sync_id(&address) else {
            return Err("OneDrive gave no id for it".into());
        };
        let same_file = |path: &PathBuf| {
            path.is_file()
                && source.address(path).is_ok_and(|found| {
                    sync_id(&found).is_some_and(|found| found.eq_ignore_ascii_case(id))
                })
        };
        Ok(paths_at(&lasting_address(&address, &folder), &cloud::synced_addresses())
            .into_iter()
            .find(same_file))
    })
}

/// Where the file at web `address` would be in each of the synced `folders` (their web addresses,
/// unescaped, and their paths) that it is in.
fn paths_at(address: &str, folders: &[(String, PathBuf)]) -> Vec<PathBuf> {
    let address = unescaped(address);
    let parts: Vec<&str> = address.split('/').collect();
    folders
        .iter()
        .filter_map(|(remote, folder)| {
            let remote: Vec<&str> = remote.trim_end_matches('/').split('/').collect();
            let inside = parts.len() > remote.len()
                && remote
                    .iter()
                    .zip(&parts)
                    .all(|(a, b)| a.to_lowercase() == b.to_lowercase());
            inside.then(|| folder.join(parts[remote.len()..].join("\\")))
        })
        .collect()
}

/// `address` with its %20s and the like as the characters they stand for.
fn unescaped(address: &str) -> String {
    let bytes = address.as_bytes();
    let mut plain = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let digit = |at: usize| bytes.get(at).and_then(|&byte| (byte as char).to_digit(16));
        if bytes[index] == b'%'
            && let (Some(high), Some(low)) = (digit(index + 1), digit(index + 2))
        {
            plain.push((high * 16 + low) as u8);
            index += 3;
        } else {
            plain.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&plain).into_owned()
}

/// A file's web address without the random `folder` of its temporary copy, or the query.
fn lasting_address(address: &str, folder: &str) -> String {
    let address = address.split('?').next().unwrap_or_default();
    let mut parts: Vec<&str> = address.split('/').collect();
    // The last folder of that name: nearest the file.
    if let Some(index) = parts.iter().rposition(|part| part.eq_ignore_ascii_case(folder)) {
        parts.remove(index);
    }
    parts.join("/")
}

/// OneDrive's id for the file, in the query of the address it gives.
fn sync_id(address: &str) -> Option<&str> {
    address
        .split_once('?')?
        .1
        .split('&')
        .find_map(|part| part.strip_prefix("SyncResourceID="))
        .filter(|id| !id.is_empty())
}

/// The user's Documents folder.
pub fn documents_folder() -> Option<PathBuf> {
    /// FOLDERID_Documents (knownfolders.h).
    const DOCUMENTS: Guid = Guid(
        0xfdd39ad0,
        0x238f,
        0x46af,
        [0xad, 0xb4, 0x6c, 0x85, 0x48, 0x03, 0x69, 0xc7],
    );
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: the GUID outlives the call and `text` is a valid place to write; what it is given
    // is null-terminated, and freed once, also after a failure, as SHGetKnownFolderPath asks.
    unsafe {
        let hr = SHGetKnownFolderPath(&DOCUMENTS, 0, 0, &mut text);
        let folder = (hr >= 0 && !text.is_null()).then(|| {
            let length = (0..).take_while(|&index| *text.add(index) != 0).count();
            PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(text, length)))
        });
        CoTaskMemFree(text.cast());
        folder
    }
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CLSIDFromString(text: *const u16, id: *mut Guid) -> i32;
    fn CoCreateInstance(
        class: *const Guid,
        outer: *mut c_void,
        context: u32,
        iid: *const Guid,
        out: *mut Unknown,
    ) -> i32;
    fn CoTaskMemFree(memory: *mut c_void);
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: isize, path: *mut *mut u16) -> i32;
}

#[link(name = "runtimeobject")]
unsafe extern "system" {
    /// `class` is an HSTRING, borrowed.
    fn RoActivateInstance(class: *mut c_void, out: *mut Unknown) -> i32;
}

/// CLSCTX_INPROC_SERVER and CLSCTX_LOCAL_SERVER: OneDrive has the object in a process of its own.
const CLSCTX_SERVER: u32 = 0x1 | 0x4;

// From Windows.Storage.Provider (Windows.Storage.winmd).
const IID_URI_SOURCE: Guid = Guid(
    0xb29806d1,
    0x8be0,
    0x4962,
    [0x8b, 0xb6, 0x0d, 0x4c, 0x2e, 0x14, 0xd4, 0x7a],
);
const IID_INFO_RESULT: Guid = Guid(
    0x2564711d,
    0xaa89,
    0x4d12,
    [0x82, 0xe3, 0xf7, 0x2a, 0x92, 0xe3, 0x39, 0x66],
);
/// StorageProviderUriSourceStatus.Success; the others are NoSyncRoot and FileNotFound.
const SUCCESS: i32 = 0;

/// The methods every COM object has, and those every Windows Runtime object has after them.
#[repr(C)]
struct InspectableVtbl {
    query_interface: unsafe extern "system" fn(Unknown, *const Guid, *mut Unknown) -> i32,
    add_ref: usize,
    release: usize,
    get_iids: usize,
    get_runtime_class_name: usize,
    get_trust_level: usize,
}

/// IStorageProviderUriSource. The texts are HSTRINGs, borrowed.
#[repr(C)]
struct UriSourceVtbl {
    base: InspectableVtbl,
    get_path_for_content_uri: usize,
    get_content_info_for_path: unsafe extern "system" fn(Unknown, *mut c_void, Unknown) -> i32,
}

/// The start of IStorageProviderGetContentInfoForPathResult.
#[repr(C)]
struct ResultVtbl {
    base: InspectableVtbl,
    status: unsafe extern "system" fn(Unknown, *mut i32) -> i32,
    put_status: usize,
    content_uri: unsafe extern "system" fn(Unknown, *mut HSTRING) -> i32,
}

/// OneDrive's object for the web addresses of the files it syncs.
struct UriSource(Released<UriSourceVtbl>);

impl UriSource {
    /// It is for a thread in a COM apartment (see `cloud::in_apartment`).
    fn of_onedrive() -> Result<Self, String> {
        let class = cloud::subkey_values(
            cloud::HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager",
            "UriHandler",
        )
        .into_iter()
        .find(|(name, _)| name.starts_with("OneDrive!"))
        .map(|(_, class)| wide(&class))
        .ok_or("OneDrive does not give the addresses of its files")?;
        let mut id = Guid(0, 0, 0, [0; 8]);
        let mut source: Unknown = std::ptr::null_mut();
        // SAFETY: the text is null-terminated, and the GUIDs and `source` outlive the calls.
        let hr = unsafe {
            match CLSIDFromString(class.as_ptr(), &mut id) {
                hr if hr < 0 => hr,
                _ => CoCreateInstance(
                    &id,
                    std::ptr::null_mut(),
                    CLSCTX_SERVER,
                    &IID_URI_SOURCE,
                    &mut source,
                ),
            }
        };
        if hr < 0 || source.is_null() {
            return Err(format!("OneDrive's address source did not start (0x{hr:08X})"));
        }
        Ok(Self(Released(source, PhantomData)))
    }

    /// The web address of the file at `path`, with OneDrive's id for it in the query.
    fn address(&self, path: &Path) -> Result<String, String> {
        let failed = |hr: i32| format!("OneDrive could not look it up (0x{hr:08X})");
        let path = HSTRING::from(path.to_string_lossy().as_ref());
        let class = HSTRING::from(
            "Windows.Storage.Provider.StorageProviderGetContentInfoForPathResult",
        );
        let mut object: Unknown = std::ptr::null_mut();
        // SAFETY: an HSTRING is one pointer, which the call borrows; `object` outlives it.
        let hr = unsafe { RoActivateInstance(raw(&class), &mut object) };
        if hr < 0 || object.is_null() {
            return Err(failed(hr));
        }
        let object = Released::<InspectableVtbl>(object, PhantomData);
        let mut result: Unknown = std::ptr::null_mut();
        // SAFETY: `object` is live; the IID and `result` outlive the call.
        let hr = unsafe { (object.vtbl().query_interface)(object.0, &IID_INFO_RESULT, &mut result) };
        if hr < 0 || result.is_null() {
            return Err(failed(hr));
        }
        let result = Released::<ResultVtbl>(result, PhantomData);
        let (mut status, mut answer) = (SUCCESS, HSTRING::new());
        // SAFETY: the source and result are live and of the types the method takes; `status` and
        // `answer` are valid places to write, and `answer` is empty, so nothing is lost.
        let hr = unsafe {
            match (self.0.vtbl().get_content_info_for_path)(self.0.0, raw(&path), result.0) {
                hr if hr < 0 => hr,
                _ => match (result.vtbl().status)(result.0, &mut status) {
                    hr if hr < 0 => hr,
                    _ => (result.vtbl().content_uri)(result.0, &mut answer),
                },
            }
        };
        if hr < 0 {
            return Err(failed(hr));
        }
        if status != SUCCESS || answer.is_empty() {
            return Err("OneDrive has no address for it".into());
        }
        Ok(answer.to_string_lossy())
    }
}

/// The handle of `text`, for a call that borrows it.
fn raw(text: &HSTRING) -> *mut c_void {
    // SAFETY: HSTRING is a transparent wrapper of its handle.
    unsafe { std::mem::transmute_copy(text) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Finds the synced original of a real file opened with Open in app:
    /// `KB_TEMP_FILE=<path> cargo test live_original -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs OneDrive and a file opened with Open in app in KB_TEMP_FILE"]
    fn live_original() {
        let copy = PathBuf::from(std::env::var("KB_TEMP_FILE").unwrap());
        assert!(is_temporary(&copy));
        let shown = copy.clone();
        let address = cloud::in_apartment(move || UriSource::of_onedrive()?.address(&shown));
        eprintln!("address {address:?}");
        let started = std::time::Instant::now();
        let original = synced_original(&copy);
        eprintln!("original {original:?} in {:?}", started.elapsed());
        original.unwrap();
    }

    /// A synced file is found again from its address, by the same steps:
    /// `KB_CLOUD_FILE=<path> cargo test live_synced_file -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs OneDrive and a synced file in KB_CLOUD_FILE"]
    fn live_synced_file() {
        let path = PathBuf::from(std::env::var("KB_CLOUD_FILE").unwrap());
        let file = path.clone();
        let address = cloud::in_apartment(move || UriSource::of_onedrive()?.address(&file)).unwrap();
        assert!(sync_id(&address).is_some());
        let found = paths_at(&lasting_address(&address, "M2MGJK6N"), &cloud::synced_addresses());
        eprintln!("{address}\n{found:?}");
        assert!(found.contains(&path));
    }

    #[test]
    fn only_files_in_onedrives_temporary_folder_are_temporary() {
        let temporary = |path: &str| is_temporary(Path::new(path));
        assert!(temporary(r"C:\Users\me\OneDriveCloudTemp\M2MGJK6N\a.md"));
        assert!(temporary(r"c:\users\me\onedrivecloudtemp\M2MGJK6N\a.md"));
        assert!(!temporary(r"C:\Users\me\OneDriveCloudTemp\a.md"));
        assert!(!temporary(r"C:\Users\me\OneDrive - Contoso\Docs\a.md"));
        assert!(!temporary(r"C:\Users\me\OneDriveCloudTemp2\Docs\a.md"));
    }

    #[test]
    fn the_random_folder_is_taken_out_of_the_address() {
        let address = "https://contoso.sharepoint.com/sites/Hub/Docs/M2MGJK6N/A%20page.md\
                       ?StorageProviderId=OneDrive&SyncResourceID=f586f5b94aa9";
        assert_eq!(
            lasting_address(address, "M2MGJK6N"),
            "https://contoso.sharepoint.com/sites/Hub/Docs/A%20page.md"
        );
        assert_eq!(lasting_address("https://x/Docs/a.md", "M2MGJK6N"), "https://x/Docs/a.md");
        assert_eq!(sync_id(address), Some("f586f5b94aa9"));
        assert_eq!(sync_id("https://x/Docs/a.md"), None);
        assert_eq!(sync_id("https://x/a.md?SyncResourceID="), None);
    }

    #[test]
    fn an_address_is_found_in_the_folders_that_are_synced() {
        let site = "https://contoso.sharepoint.com/sites/Hub/Shared Documents";
        let folders = [
            (format!("{site}/"), PathBuf::from(r"C:\Me\Hub - Documents")),
            (format!("{site}/General"), PathBuf::from(r"C:\Me\Hub - General")),
            (format!("{site}/Gen"), PathBuf::from(r"C:\Me\Hub - Gen")),
        ];
        assert_eq!(
            paths_at(
                "https://contoso.sharepoint.com/sites/hub/Shared%20Documents/General/100%25%20%C3%A9.md",
                &folders
            ),
            [
                PathBuf::from("C:\\Me\\Hub - Documents\\General\\100% \u{e9}.md"),
                PathBuf::from("C:\\Me\\Hub - General\\100% \u{e9}.md"),
            ]
        );
        assert!(paths_at("https://contoso.sharepoint.com/sites/Other/a.md", &folders).is_empty());
    }

    #[test]
    fn the_documents_folder_is_found() {
        assert!(documents_folder().is_some_and(|folder| folder.is_absolute()));
    }
}

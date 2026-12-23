//! The user's language, as Windows has it: for the spelling checker, and for exported pages that
//! do not say what language they are in.

use crate::markdown::is_language_tag;
use crate::winui as native;
use windows_core::PWSTR;

/// The user's Windows locale, such as "en-GB".
pub fn user_locale() -> Option<String> {
    let mut buffer = [0u16; 85];
    let length = unsafe { native::GetUserDefaultLocaleName(PWSTR(buffer.as_mut_ptr()), 85) };
    (length > 1).then(|| String::from_utf16_lossy(&buffer[..length as usize - 1]))
}

/// The user's Windows locale as a language tag: without how it sorts ("de-DE_phoneb").
pub fn user_tag() -> Option<String> {
    let locale = user_locale()?;
    let tag = locale.split('_').next().unwrap_or_default();
    is_language_tag(tag).then(|| tag.to_string())
}

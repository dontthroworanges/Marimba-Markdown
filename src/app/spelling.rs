//! Spelling, through the Windows spell checker, for the red underlines in the page and the
//! Document Editor's Spelling pane.
//!
//! The browser's own underlines come and go as it likes and cannot be read back, so the page
//! sends its prose (or, from the Markdown view, its Markdown) as runs of text at their positions, each paragraph goes to the checker (ISpellChecker, from the Windows
//! spell checking API), and each misspelling is placed back in the page from the positions
//! its text came with.
//!
//! Finding the misspellings is quick, but the checker takes milliseconds (for a badly garbled
//! word, tens of them) to suggest corrections for each. So the page is checked on a background
//! thread, each word is looked up once, paragraphs that have not changed are not checked again,
//! and the misspellings are listed before all their suggestions are in.

use crate::markdown::prose;
use crate::winui as native;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_core::{HSTRING, Interface, PWSTR, Result};

/// From spellcheck.h: what the checker suggests doing about a word.
const GET_SUGGESTIONS: native::CORRECTIVE_ACTION = 1;
const REPLACE: native::CORRECTIVE_ACTION = 2;
/// From objbase.h: the spell checker factory runs in the app's process.
const CLSCTX_INPROC_SERVER: u32 = 1;
/// The most suggestions offered for one word, as in Word's Editor pane.
const MAX_SUGGESTIONS: usize = 3;
/// How long to look up suggestions before the results so far are shown.
pub const ROUND: Duration = Duration::from_millis(500);

struct Checker(native::ISpellChecker);

// SAFETY: the checker is made and used only in the multithreaded apartment (see `Speller`), whose
// objects can be used from any of its threads.
unsafe impl Send for Checker {}

/// The checker and what it has found so far, shared with the background thread.
#[derive(Clone, Default)]
pub struct Speller(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    checker: Option<Checker>,
    /// The suggestions for each misspelled word looked up so far.
    suggestions: HashMap<String, Vec<String>>,
    /// The misspellings in each paragraph of the page, by its text.
    paragraphs: HashMap<String, Vec<Misspelling>>,
}

impl Speller {
    /// Every misspelling in `blocks` (see `check_blocks`), with the suggestions there is time
    /// for in `round`. For a background thread; `None` if `cancelled` before it is done.
    /// `afresh`: check every paragraph again, as a word may have been added to the dictionary.
    pub fn check(
        &self,
        blocks: &serde_json::Value,
        afresh: bool,
        round: Duration,
        cancelled: impl Fn() -> bool,
    ) -> Option<Result<Found>> {
        // One check at a time: one that was cancelled stops at its next paragraph or word.
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if cancelled() {
            return None;
        }
        if afresh {
            state.paragraphs.clear();
        }
        let state = &mut *state;
        if let Err(error) = state.start() {
            return Some(Err(error));
        }
        let checker = state.checker.as_ref()?;
        let mut checked = HashMap::new();
        let mut stopped = false;
        let issues = check_blocks(blocks, |text| {
            let mut found = state.paragraphs.get(text).cloned();
            if found.is_none() {
                found = Some(checker.check(text)?);
            }
            if cancelled() {
                stopped = true;
            }
            if let Some(found) = &found {
                // Kept even if this check is cancelled, for the next one.
                state.paragraphs.insert(text.to_string(), found.clone());
                checked.insert(text.to_string(), found.clone());
            }
            Ok(found.filter(|_| !stopped))
        });
        let mut issues = match issues {
            Ok(Some(issues)) => issues,
            Ok(None) => return None,
            Err(error) => return Some(Err(error)),
        };
        // Paragraphs no longer in the page are forgotten.
        state.paragraphs = checked;
        // The list comes first: no suggestions are looked up in an opening round.
        let deadline = Instant::now() + if afresh { Duration::ZERO } else { round };
        let mut more = false;
        for issue in &mut issues {
            if cancelled() {
                return None;
            }
            // A word with Markdown inside it ("Share**Pont**") is left to the user: replacing
            // it would lose the Markdown.
            if issue.is_split() {
                issue.suggestions.clear();
                continue;
            }
            if !state.suggestions.contains_key(&issue.word) {
                if Instant::now() >= deadline {
                    more = true;
                    issue.pending = true;
                    continue;
                }
                match checker.suggest(&issue.word) {
                    Ok(suggestions) => state.suggestions.insert(issue.word.clone(), suggestions),
                    Err(error) => return Some(Err(error)),
                };
            }
            for suggestion in &state.suggestions[&issue.word] {
                if issue.suggestions.len() == MAX_SUGGESTIONS {
                    break;
                }
                if !issue.suggestions.contains(suggestion) {
                    issue.suggestions.push(suggestion.clone());
                }
            }
        }
        Some(Ok(Found { issues, more }))
    }
}

impl Speller {
    /// What could replace `word`. For a background thread.
    pub fn suggestions(&self, word: &str) -> Result<Vec<String>> {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(known) = state.suggestions.get(word) {
            return Ok(known.clone());
        }
        state.start()?;
        let checker = state.checker.as_ref().ok_or_else(windows_core::Error::empty)?;
        // The checker's own correction is not among what it suggests.
        let own = checker.check(word)?.into_iter().find(|found| found.word == word);
        let mut suggestions: Vec<String> = own.and_then(|found| found.replacement).into_iter().collect();
        for suggestion in checker.suggest(word)? {
            if suggestions.len() < MAX_SUGGESTIONS && !suggestions.contains(&suggestion) {
                suggestions.push(suggestion);
            }
        }
        state.suggestions.insert(word.to_string(), suggestions.clone());
        Ok(suggestions)
    }
}

impl State {
    /// Makes the checker, if there is none yet.
    fn start(&mut self) -> Result<()> {
        if self.checker.is_none() {
            multithreaded()?;
            self.checker = Some(Checker::new()?);
        }
        Ok(())
    }
}

/// Makes the threads without an apartment of their own, such as the thread pool's, part of the
/// multithreaded apartment, for as long as the app runs.
fn multithreaded() -> Result<()> {
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoIncrementMTAUsage(cookie: *mut *mut core::ffi::c_void) -> windows_core::HRESULT;
    }
    static DONE: OnceLock<windows_core::HRESULT> = OnceLock::new();
    DONE.get_or_init(|| {
        let mut cookie = std::ptr::null_mut();
        // SAFETY: the cookie is a valid place to write; it is never given back.
        unsafe { CoIncrementMTAUsage(&mut cookie) }
    })
    .ok()
}

/// A misspelled word in a piece of text, at UTF-16 offsets, and the checker's own correction if
/// it has one.
#[derive(Clone, Debug, PartialEq)]
struct Misspelling {
    start: usize,
    word: String,
    replacement: Option<String>,
}

/// The results of a check.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub issues: Vec<Issue>,
    /// Some issues' suggestions are still to be looked up: check again for more of them.
    pub more: bool,
}

impl Checker {
    /// A checker for the user's language, or US English if Windows has none for it.
    pub fn new() -> Result<Self> {
        let factory: native::ISpellCheckerFactory = unsafe {
            let mut object = std::ptr::null_mut();
            native::CoCreateInstance(
                &native::SpellCheckerFactory,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &native::ISpellCheckerFactory::IID,
                &mut object,
            )
            .ok()?;
            native::ISpellCheckerFactory::from_raw(object)
        };
        let language = crate::language::user_locale();
        let tag = match &language {
            Some(tag)
                if unsafe { factory.IsSupported(&HSTRING::from(tag.as_str())) }
                    .is_ok_and(|supported| supported.as_bool()) =>
            {
                tag.as_str()
            }
            _ => "en-US",
        };
        Ok(Self(unsafe {
            factory.CreateSpellChecker(&HSTRING::from(tag))?
        }))
    }

    /// The misspellings in `text`. Repeated words ("the the") and grammar are left to the
    /// editor; only words to correct are listed.
    fn check(&self, text: &str) -> Result<Vec<Misspelling>> {
        let units: Vec<u16> = text.encode_utf16().collect();
        // Not ComprehensiveCheck: it finds the same words, but works out an automatic correction
        // for each (the first of its suggestions), which takes a hundred times as long.
        let errors = unsafe { self.0.Check(&HSTRING::from(text))? };
        let mut found = Vec::new();
        // Next fails, or returns nothing, once every error has been read.
        while let Ok(error) = unsafe { errors.Next() } {
            let (start, length, action) = unsafe {
                (
                    error.StartIndex()? as usize,
                    error.Length()? as usize,
                    error.CorrectiveAction()?,
                )
            };
            if action != GET_SUGGESTIONS && action != REPLACE {
                continue;
            }
            let Some(word) = units.get(start..start + length) else {
                continue;
            };
            let word = String::from_utf16_lossy(word);
            let replacement = if action == REPLACE {
                unsafe { error.Replacement() }.ok().map(take_string)
            } else {
                None
            };
            found.push(Misspelling {
                start,
                word,
                replacement,
            });
        }
        Ok(found)
    }

    fn suggest(&self, word: &str) -> Result<Vec<String>> {
        let list = unsafe { self.0.Suggest(&HSTRING::from(word))? };
        let mut suggestions = Vec::new();
        while suggestions.len() < MAX_SUGGESTIONS {
            let mut item = PWSTR::null();
            let mut fetched = 0;
            let result = unsafe { list.Next(1, &mut item, Some(&mut fetched)) };
            if result.is_err() || fetched == 0 || item.is_null() {
                break;
            }
            suggestions.push(take_string(item));
        }
        Ok(suggestions)
    }
}

/// Reads a string the checker allocated, and frees it.
fn take_string(text: PWSTR) -> String {
    let value = unsafe { text.to_string() }.unwrap_or_default();
    unsafe { native::CoTaskMemFree(text.0.cast()) };
    value
}

/// A misspelling in the page: where it is, and what could replace it.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    /// Page positions of the word.
    pub start: i32,
    pub end: i32,
    pub word: String,
    pub suggestions: Vec<String>,
    /// Its suggestions are still to be looked up.
    pub pending: bool,
    /// The text around it, for the pane.
    pub before: String,
    pub after: String,
}

impl Issue {
    /// There is more than the word itself between its ends.
    fn is_split(&self) -> bool {
        (self.end - self.start) as usize != self.word.encode_utf16().count()
    }
}

/// The prose of the Markdown view's text, as `check_blocks` takes it.
pub fn source_blocks(markdown: &str) -> serde_json::Value {
    prose(markdown)
        .into_iter()
        .map(|runs| {
            runs.into_iter()
                .map(|run| {
                    serde_json::json!({ "pos": run.pos, "text": run.text, "joined": run.joined })
                })
                .collect::<serde_json::Value>()
        })
        .collect()
}

/// Every misspelling in the page's prose, in order. `blocks` is what the page sends: for each
/// paragraph, its runs of text as `{pos, text}` (see `textBlocks` in `web/editor.js`), and
/// `joined` if only Markdown is between a run and the one before. `check` finds the misspellings
/// in a paragraph's text, or returns `None` to stop.
fn check_blocks(
    blocks: &serde_json::Value,
    mut check: impl FnMut(&str) -> Result<Option<Vec<Misspelling>>>,
) -> Result<Option<Vec<Issue>>> {
    let mut issues = Vec::new();
    for block in blocks.as_array().into_iter().flatten() {
        let runs: Vec<(i32, Vec<u16>, bool)> = block
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|run| {
                Some((
                    run["pos"].as_i64()? as i32,
                    run["text"].as_str()?.encode_utf16().collect(),
                    run["joined"].as_bool().unwrap_or(false),
                ))
            })
            .collect();
        let paragraph = Paragraph::new(&runs);
        let text = String::from_utf16_lossy(&paragraph.units);
        // The checker rejects empty text.
        if text.trim().is_empty() {
            continue;
        }
        let Some(misspellings) = check(&text)? else {
            return Ok(None);
        };
        for misspelling in misspellings {
            let length = misspelling.word.encode_utf16().count();
            let (Some(start), Some(last)) = (
                paragraph.position(misspelling.start),
                paragraph.position(misspelling.start + length.saturating_sub(1)),
            ) else {
                continue;
            };
            let (before, after) = paragraph.around(misspelling.start, misspelling.start + length);
            issues.push(Issue {
                start,
                end: last + 1,
                word: misspelling.word,
                suggestions: misspelling.replacement.into_iter().collect(),
                pending: false,
                before,
                after,
            });
        }
    }
    Ok(Some(issues))
}

/// `issues` once `changes` (start, end, replacement) have been made in the page: what was
/// changed is gone, and what comes after has moved.
pub fn after_changes(issues: &[Issue], changes: &[(i32, i32, String)]) -> Vec<Issue> {
    issues
        .iter()
        .filter(|issue| !changes.iter().any(|(start, ..)| *start == issue.start))
        .map(|issue| {
            let moved: i32 = changes
                .iter()
                .filter(|(start, ..)| *start < issue.start)
                .map(|(start, end, text)| text.encode_utf16().count() as i32 - (end - start))
                .sum();
            Issue {
                start: issue.start + moved,
                end: issue.end + moved,
                ..issue.clone()
            }
        })
        .collect()
}

/// A paragraph's text, joined from its runs, and where each of its characters is in the page.
struct Paragraph {
    units: Vec<u16>,
    /// The page position of each unit; None for the space put between runs that are not next
    /// to each other (around a line break or an equation), so words do not run together.
    positions: Vec<Option<i32>>,
}

impl Paragraph {
    fn new(runs: &[(i32, Vec<u16>, bool)]) -> Self {
        let mut units = Vec::new();
        let mut positions = Vec::new();
        let mut next = None;
        for (pos, text, joined) in runs {
            if !joined && next.is_some_and(|next| next != *pos) {
                units.push(u16::from(b' '));
                positions.push(None);
            }
            for (index, unit) in text.iter().enumerate() {
                units.push(*unit);
                positions.push(Some(pos + index as i32));
            }
            next = Some(pos + text.len() as i32);
        }
        Self { units, positions }
    }

    fn position(&self, offset: usize) -> Option<i32> {
        self.positions.get(offset).copied().flatten()
    }

    /// Up to 30 characters before and 40 after a range, for the pane.
    fn around(&self, start: usize, end: usize) -> (String, String) {
        let before = String::from_utf16_lossy(&self.units[..start.min(self.units.len())]);
        let after = String::from_utf16_lossy(&self.units[end.min(self.units.len())..]);
        let before: String = before.chars().rev().take(30).collect::<Vec<_>>().into_iter().rev().collect();
        let after: String = after.chars().take(40).collect();
        (before.trim_start().to_string(), after.trim_end().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(start: i32, word: &str) -> Issue {
        Issue {
            start,
            end: start + word.len() as i32,
            word: word.into(),
            suggestions: Vec::new(),
            pending: false,
            before: String::new(),
            after: String::new(),
        }
    }

    #[test]
    fn corrected_words_go_and_the_rest_move() {
        let issues = [issue(5, "teh"), issue(20, "wich"), issue(30, "teh"), issue(50, "adn")];
        let changes = [(5, 8, "the".to_string()), (20, 24, "which".to_string())];
        assert_eq!(
            after_changes(&issues, &changes),
            [issue(31, "teh"), issue(51, "adn")]
        );
    }

    #[test]
    fn a_long_page_is_checked_once_per_paragraph_and_can_be_stopped() {
        let blocks = serde_json::json!([
            [{ "pos": 1, "text": "We recieve it" }],
            [{ "pos": 20, "text": "We recieve it" }],
            [{ "pos": 40, "text": "All is well" }],
        ]);
        let speller = Speller::default();
        // No spell checker on this machine: nothing to test.
        let Some(Ok(first)) = speller.check(&blocks, true, ROUND, || false) else {
            return;
        };
        let places = |found: &Found| -> Vec<_> {
            let issues = found.issues.iter();
            issues.map(|issue| (issue.start, issue.end)).collect()
        };
        // The words at once, then their suggestions.
        assert_eq!(places(&first), [(4, 11), (23, 30)]);
        assert!(first.more && first.issues.iter().all(|issue| issue.pending));
        let Some(Ok(second)) = speller.check(&blocks, false, ROUND, || false) else {
            panic!("the checker worked before");
        };
        assert_eq!(places(&second), places(&first));
        assert!(!second.more && second.issues.iter().all(|issue| !issue.pending));
        assert!(second.issues[1].suggestions.contains(&"receive".to_string()));
        assert_eq!(speller.0.lock().unwrap().paragraphs.len(), 2);
        assert!(speller.check(&blocks, true, ROUND, || true).is_none());
    }

    #[test]
    fn markdown_is_checked_where_it_is_written() {
        let blocks =
            source_blocks("---\nname: teh\n---\n\nWe **recieve** `teh` and rec**ieve**.\n");
        let speller = Speller::default();
        _ = speller.check(&blocks, true, ROUND, || false);
        // No spell checker on this machine: nothing to test.
        let Some(Ok(found)) = speller.check(&blocks, false, ROUND * 4, || false) else {
            return;
        };
        let places: Vec<_> = found.issues.iter().map(|i| (i.start, i.end)).collect();
        assert_eq!(places, [(24, 31), (44, 53)]);
        assert!(found.issues[0].suggestions.contains(&"receive".to_string()));
        // Its correction would have to go around the Markdown.
        assert!(found.issues[1].suggestions.is_empty() && !found.issues[1].pending);
    }

    #[test]
    fn runs_keep_their_positions_and_gaps_become_spaces() {
        let runs = vec![
            (1, "Hello ".encode_utf16().collect(), false),
            (7, "wor".encode_utf16().collect(), false),
            (10, "ld".encode_utf16().collect(), false),
            // After a line break (one position).
            (13, "again".encode_utf16().collect(), false),
        ];
        let paragraph = Paragraph::new(&runs);
        assert_eq!(String::from_utf16_lossy(&paragraph.units), "Hello world again");
        assert_eq!(paragraph.position(6), Some(7));
        assert_eq!(paragraph.position(10), Some(11));
        assert_eq!(paragraph.position(11), None);
        assert_eq!(paragraph.position(12), Some(13));
        assert_eq!(paragraph.around(6, 11), ("Hello ".to_string(), " again".to_string()));
    }
}

//! Moving a heading and everything under it to another place in the page.

use super::parse::headings;

/// Where the section of the heading at `index` ends: the next heading that is not under it, or
/// `None` at the end of the page. `levels` has the level of each heading on the page, `None`
/// for one in a list or a quote, which is part of the text it is in. `None` too for such a
/// heading: it has no section to move.
pub fn section_end(levels: &[Option<u8>], index: usize) -> Option<Option<usize>> {
    let own = (*levels.get(index)?)?;
    let after = levels.iter().skip(index + 1);
    Some(
        after
            .enumerate()
            .find(|(_, level)| level.is_some_and(|level| level <= own))
            .map(|(offset, _)| index + 1 + offset),
    )
}

/// Where the section of the heading at `index` can go: before these headings, or (`None`) to
/// the end of the page. Not where it is already, or into itself.
pub fn section_places(levels: &[Option<u8>], index: usize) -> Vec<Option<usize>> {
    let Some(end) = section_end(levels, index) else {
        return Vec::new();
    };
    let outside = |at: usize| at < index || end.is_some_and(|end| at > end);
    let mut places: Vec<Option<usize>> = (0..levels.len())
        .filter(|&at| levels[at].is_some() && outside(at))
        .map(Some)
        .collect();
    if end.is_some() {
        places.push(None);
    }
    places
}

/// Moves the section of the heading at `index` of Markdown `source` before another heading, or
/// to the end: the new text, and the heading's index in it. `None` if it cannot go there, or if
/// that would change anything else on the page.
pub fn move_section(source: &str, index: usize, before: Option<usize>) -> Option<(String, usize)> {
    let source = source.replace("\r\n", "\n");
    let found = headings(&source);
    let levels: Vec<Option<u8>> = found.iter().map(|h| h.top.then_some(h.level)).collect();
    if !section_places(&levels, index).contains(&before) {
        return None;
    }
    let end = section_end(&levels, index)?;
    let lines: Vec<&str> = source.split('\n').collect();
    let line_of = |at: Option<usize>| at.map_or(lines.len(), |at| found[at].line);
    let (from, to, target) = (line_of(Some(index)), line_of(end), line_of(before));
    let parts = if target < from {
        [&lines[..target], &lines[from..to], &lines[target..from], &lines[to..]]
    } else {
        [&lines[..from], &lines[to..target], &lines[from..to], &lines[target..]]
    };
    let parts: Vec<String> = parts.iter().filter_map(|part| trimmed(part)).collect();
    let text = parts.join("\n\n") + "\n";

    // The same headings, in their new order. Code that is never closed, say, would take in
    // those after it.
    let count = end.unwrap_or(found.len()) - index;
    let mut order: Vec<usize> = (0..found.len()).collect();
    let section: Vec<usize> = order.drain(index..index + count).collect();
    let at = before.map_or(order.len(), |before| {
        if before < index { before } else { before - count }
    });
    order.splice(at..at, section);
    let now = headings(&text);
    let same = now.len() == order.len()
        && now.iter().zip(&order).all(|(now, &was)| {
            let was = &found[was];
            (now.level, &now.text, now.top) == (was.level, &was.text, was.top)
        });
    same.then_some((text, at))
}

/// Lines without the blank ones around them; `None` if there are no others.
fn trimmed(lines: &[&str]) -> Option<String> {
    let has_text = |line: &&str| !line.trim().is_empty();
    let first = lines.iter().position(has_text)?;
    let last = lines.iter().rposition(has_text)?;
    Some(lines[first..=last].join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "---\ntitle: T\n---\n\nIntro\n\n# A\n\na\n\n## A1\n\na1\n\n## A2\n\na2\n\n# B\n\nb\n";

    fn moved(source: &str, index: usize, before: Option<usize>) -> String {
        move_section(source, index, before).expect("can be moved").0
    }

    #[test]
    fn a_section_goes_with_what_is_under_it() {
        let front = "---\ntitle: T\n---\n\nIntro\n\n";
        assert_eq!(
            move_section(PAGE, 0, None),
            Some((format!("{front}# B\n\nb\n\n# A\n\na\n\n## A1\n\na1\n\n## A2\n\na2\n"), 1))
        );
        assert_eq!(
            move_section(PAGE, 3, Some(0)),
            Some((format!("{front}# B\n\nb\n\n# A\n\na\n\n## A1\n\na1\n\n## A2\n\na2\n"), 0))
        );
        assert_eq!(
            moved(PAGE, 2, Some(1)),
            format!("{front}# A\n\na\n\n## A2\n\na2\n\n## A1\n\na1\n\n# B\n\nb\n")
        );
        assert_eq!(
            moved(PAGE, 1, None),
            format!("{front}# A\n\na\n\n## A2\n\na2\n\n# B\n\nb\n\n## A1\n\na1\n")
        );
    }

    #[test]
    fn places_leave_out_the_section_itself() {
        let levels = [Some(1), Some(2), None, Some(2), Some(1)];
        assert_eq!(section_places(&levels, 0), [None]);
        assert_eq!(section_places(&levels, 1), [Some(0), Some(4), None]);
        assert_eq!(section_places(&levels, 3), [Some(0), Some(1), None]);
        assert_eq!(section_places(&levels, 4), [Some(0), Some(1), Some(3)]);
        // In a list or a quote.
        assert!(section_places(&levels, 2).is_empty());
        assert!(section_places(&[Some(1)], 0).is_empty());
        assert_eq!(move_section(PAGE, 0, Some(1)), None);
    }

    #[test]
    fn code_quotes_and_underlined_headings() {
        let page = "One\n===\n```\n# code\n```\n## Two\n> # quoted\n\nThree\n=====\nend";
        assert_eq!(
            moved(page, 0, None),
            "Three\n=====\nend\n\nOne\n===\n```\n# code\n```\n## Two\n> # quoted\n"
        );
    }

    #[test]
    fn a_move_that_would_change_the_page_is_not_made() {
        // The code is never closed: before A, it would take A in.
        assert_eq!(move_section("# A\n\n# B\n\n```\ncode\n", 1, Some(0)), None);
    }
}

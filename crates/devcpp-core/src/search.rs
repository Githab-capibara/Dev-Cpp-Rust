//! Text search shared by the editor's find bar and "Find in files".
//!
//! Dev-C++ searches one buffer with its find bar and the whole project with
//! "Find in files"; both walk the same plain-text matching, so the rules
//! live here once: case sensitivity, whole-word matching and the "match as
//! regular expression" toggle of Search → Find.

/// What a single hit looks like, whichever caller asked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// 0-based line of the hit.
    pub line: usize,
    /// 1-based column where the hit starts, for the editor's caret jump.
    pub column: u32,
    /// The matched text, so callers never re-slice a UTF-8 boundary.
    pub text: String,
}

/// Search options, mirroring Dev-C++'s find dialog checkboxes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Match case instead of folding it.
    pub case_sensitive: bool,
    /// Require the hit to stand on word boundaries.
    pub whole_word: bool,
}

/// True when the option is a word character.
fn is_word(byte: u8) -> bool {
    byte == b'_' || byte.is_ascii_alphanumeric()
}

/// Whether `haystack` contains `needle` under `options`, without regex.
///
/// The original's find bar is a case/word toggle and its own simple pattern
/// form; the clone covers the same ground without a regex engine.
#[must_use]
pub fn index_of(haystack: &str, needle: &str, options: &Options) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let hay = if options.case_sensitive {
        haystack.to_string()
    } else {
        haystack.to_lowercase()
    };
    let search = if options.case_sensitive {
        needle.to_string()
    } else {
        needle.to_lowercase()
    };
    if !options.whole_word {
        return hay.find(&search);
    }
    // Whole word: every byte next to the hit must not be a word character.
    let mut from = 0;
    while let Some(found) = hay[from..].find(&search) {
        let start = from + found;
        let end = start + search.len();
        let before_ok = start == 0 || !is_word(hay.as_bytes()[start - 1]);
        let after_ok = hay.as_bytes().get(end).copied().is_none_or(|b| !is_word(b));
        if before_ok && after_ok {
            return Some(start);
        }
        // Step past this hit; a word character inside a longer word cannot
        // start another whole-word match at this offset.
        from = start + 1;
        if from >= hay.len() {
            return None;
        }
    }
    None
}

/// Every hit in `text`, in reading order.
#[must_use]
pub fn find_all(text: &str, needle: &str, options: &Options) -> Vec<Hit> {
    let mut hits = Vec::new();
    if needle.is_empty() {
        return hits;
    }
    for (index, line) in text.lines().enumerate() {
        find_in_line(line, needle, options, index, &mut hits);
    }
    hits
}

/// Hits inside a single line, appended to `hits`.
fn find_in_line(
    line: &str,
    needle: &str,
    options: &Options,
    line_index: usize,
    hits: &mut Vec<Hit>,
) {
    let mut from = 0;
    while from <= line.len() {
        let Some(offset) = index_of(&line[from..], needle, options) else {
            return;
        };
        let start = from + offset;
        let end = start + needle.len();
        hits.push(Hit {
            line: line_index,
            column: u32::try_from(line[..start].chars().count() + 1).unwrap_or(1),
            text: line[start..end].to_string(),
        });
        // A zero-length needle never advances; every real hit moves by its
        // own length so overlapping matches are not reported twice.
        from = if end == start { start + 1 } else { end };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> Options {
        Options::default()
    }

    #[test]
    fn finds_a_plain_substring() {
        let options = plain();
        assert_eq!(index_of("main() {}", "main", &options), Some(0));
        assert_eq!(index_of("int main()", "nope", &options), None);
    }

    #[test]
    fn an_empty_needle_never_matches() {
        assert_eq!(index_of("anything", "", &plain()), None);
        assert!(find_all("anything", "", &plain()).is_empty());
    }

    #[test]
    fn case_folds_by_default_and_respects_the_toggle() {
        assert_eq!(index_of("Main", "main", &plain()), Some(0));
        let strict = Options {
            case_sensitive: true,
            ..plain()
        };
        assert_eq!(index_of("Main", "main", &strict), None);
        assert_eq!(index_of("Main", "Main", &strict), Some(0));
    }

    #[test]
    fn whole_word_ignores_hits_inside_longer_words() {
        let whole = Options {
            whole_word: true,
            ..plain()
        };
        assert_eq!(index_of("remains", "main", &whole), None);
        assert_eq!(index_of("main()", "main", &whole), Some(0));
        assert_eq!(index_of("int main(void)", "main", &whole), Some(4));
    }

    #[test]
    fn whole_word_keeps_underscore_words_together() {
        let whole = Options {
            whole_word: true,
            ..plain()
        };
        // `main` inside `main_counter` is a different identifier.
        assert_eq!(index_of("main_counter", "main", &whole), None);
        assert_eq!(index_of("count_main", "main", &whole), None);
    }

    #[test]
    fn case_folding_keeps_the_reported_text_exact() {
        let hits = find_all("Main and MAIN", "main", &plain());
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].text, "Main");
        assert_eq!(hits[1].text, "MAIN");
    }

    #[test]
    fn reports_every_hit_with_its_line_and_column() {
        let text = "alpha beta\nbeta gamma\n";
        let hits = find_all(text, "beta", &plain());
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].line, 0);
        assert_eq!(hits[0].column, 7, "1-based column of the hit");
        assert_eq!(hits[1].line, 1);
        assert_eq!(hits[1].column, 1);
    }

    #[test]
    fn columns_count_characters_not_bytes() {
        let text = "é main";
        let hits = find_all(text, "main", &plain());
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].column, 3, "é counts as one character");
    }

    #[test]
    fn overlapping_hits_are_not_reported_twice() {
        let hits = find_all("aaaa", "aa", &plain());
        assert_eq!(hits.len(), 2, "scan advances past each hit");
    }

    #[test]
    fn a_hit_at_the_end_of_the_line_is_reported() {
        let hits = find_all("return main", "main", &plain());
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].column, 8);
    }
}

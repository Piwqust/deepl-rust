//! DeepL Write shows the improved text with its changes in green. This finds the changed words
//! (longest common subsequence of words) and returns their byte ranges for GPUI's `StyledText`.

/// Words and the whitespace after each, so the text can be put back together exactly.
fn tokens(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (word, after) = rest.split_at(word_end);
        let space_end = after.find(|c: char| !c.is_whitespace()).unwrap_or(after.len());
        let (space, next) = after.split_at(space_end);
        out.push((word, space));
        rest = next;
    }
    out
}

/// For each word of `after`: true if it is new or changed compared with `before`.
pub fn changed_words(before: &str, after: &str) -> Vec<bool> {
    let a: Vec<&str> = tokens(before).into_iter().map(|(w, _)| w).collect();
    let b: Vec<&str> = tokens(after).into_iter().map(|(w, _)| w).collect();
    // Texts of a few thousand words stay well within memory: the table is u16.
    if a.len() * b.len() > 25_000_000 {
        return vec![false; b.len()];
    }
    let cols = b.len() + 1;
    let mut table = vec![0u16; (a.len() + 1) * cols];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i * cols + j] = if a[i] == b[j] {
                table[(i + 1) * cols + j + 1] + 1
            } else {
                table[(i + 1) * cols + j].max(table[i * cols + j + 1])
            };
        }
    }
    let mut changed = vec![true; b.len()];
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            changed[j] = false;
            i += 1;
            j += 1;
        } else if table[(i + 1) * cols + j] >= table[i * cols + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    changed
}

pub fn count_changed(before: &str, after: &str) -> usize {
    changed_words(before, after).into_iter().filter(|c| *c).count()
}

/// The byte ranges of `after` that hold new or changed words, for frameworks that colour runs of
/// plain text instead of reading markup.
pub fn changed_ranges(before: &str, after: &str) -> Vec<std::ops::Range<usize>> {
    let changed = changed_words(before, after);
    let mut out = Vec::new();
    let mut at = 0;
    for ((word, space), is_changed) in tokens(after).into_iter().zip(changed) {
        if is_changed && !word.is_empty() {
            out.push(at..at + word.len());
        }
        at += word.len() + space.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_changed_words() {
        assert_eq!(changed_words("they has a dog", "they have a dog"), vec![false, true, false, false]);
        assert_eq!(count_changed("same text", "same text"), 0);
        assert_eq!(count_changed("", "new words"), 2);
    }

    #[test]
    fn ranges_point_at_changed_words() {
        let after = "они  пришли\nвчера";
        let ranges = changed_ranges("они ушли\nвчера", after);
        assert_eq!(ranges.len(), 1);
        assert_eq!(&after[ranges[0].clone()], "пришли");
    }
}

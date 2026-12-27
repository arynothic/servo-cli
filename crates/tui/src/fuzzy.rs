//! Subsequence matching for the pickers.

/// Higher is better; `None` if some query character is missing. Words match in any order.
pub fn score(query: &str, text: &str) -> Option<i32> {
    let text: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    query.split_whitespace().map(|word| score_word(word, &text)).sum()
}

fn score_word(word: &str, text: &[char]) -> Option<i32> {
    let word: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
    // A run of consecutive characters beats scattered ones, and word starts beat middles.
    if let Some(at) = text.windows(word.len().max(1)).position(|w| w == word) {
        let starts_word = at == 0 || !text[at - 1].is_alphanumeric();
        return Some(1000 + if starts_word { 500 } else { 0 } - at.min(200) as i32 - (text.len().min(400) / 4) as i32);
    }
    let (mut at, mut total, mut previous) = (0, 0, None);
    for c in word {
        let found = at + text[at..].iter().position(|t| *t == c)?;
        let starts_word = found == 0 || !text[found - 1].is_alphanumeric();
        total += if previous.is_some_and(|p| p + 1 == found) { 15 } else { 0 } + if starts_word { 10 } else { 0 };
        total -= (found - at).min(20) as i32;
        previous = Some(found);
        at = found + 1;
    }
    Some(total)
}

/// Indices of matching items, best first. An empty query keeps the original order.
pub fn filter<'a>(query: &str, items: impl Iterator<Item = &'a str>) -> Vec<usize> {
    let mut scored: Vec<(i32, usize)> =
        items.enumerate().filter_map(|(i, text)| Some((score(query, text)?, i))).collect();
    if !query.trim().is_empty() {
        scored.sort_by_key(|(score, i)| (-score, *i));
    }
    scored.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking() {
        let items = ["Vec::insert_mut", "Vec::push", "Pushing a string", "Installation"];
        assert_eq!(filter("push", items.into_iter())[..2], [2, 1]);
        assert_eq!(filter("vpu", items.into_iter()), [1]);
        assert_eq!(filter("string push", items.into_iter()), [2]);
        assert_eq!(filter("", items.into_iter()), [0, 1, 2, 3]);
        assert!(filter("zzz", items.into_iter()).is_empty());
    }
}

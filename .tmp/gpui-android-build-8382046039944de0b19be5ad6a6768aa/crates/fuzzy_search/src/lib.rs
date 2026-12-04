//! Small, dependency-free typo-tolerant ranking for application search.
//!
//! The matcher intentionally operates on already-normalized strings.  Callers
//! can therefore use the domain's Greek/Hebrew-aware normalization without
//! coupling this crate to a particular corpus.

use std::cmp::Ordering;

/// A candidate accepted by [`rank`].  Scores are comparable only for one
/// query and grow with match quality.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub index: usize,
    pub score: u32,
    pub distance: usize,
}

/// Return typo-tolerant matches ordered from the best to the weakest.
///
/// A query shorter than three characters is deliberately exact-only: fuzzy
/// matching short fragments produces surprising results in lists and corpus
/// search.  Longer queries accept up to one edit for 3–5 chars and two edits
/// afterwards.  Adjacent transpositions count as one edit.
pub fn rank(query: &str, candidates: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<Match> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let query_chars: Vec<char> = query.chars().collect();
    let max_distance = typo_budget(query_chars.len());
    let mut matches = candidates
        .into_iter()
        .enumerate()
        .filter_map(|(index, candidate)| {
            score_candidate(&query_chars, candidate.as_ref(), max_distance).map(
                |(score, distance)| Match {
                    index,
                    score,
                    distance,
                },
            )
        })
        .collect::<Vec<_>>();
    matches.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.distance.cmp(&right.distance))
            .then_with(|| left.index.cmp(&right.index))
    });
    matches
}

/// Whether a display string has a sufficiently good typo-tolerant match.
pub fn matches(query: &str, text: &str) -> bool {
    !rank(query, std::iter::once(text)).is_empty()
}

/// The best score for a display string, useful when the caller needs to keep
/// its own data structure and sort it afterwards.
pub fn score(query: &str, text: &str) -> Option<Match> {
    rank(query, std::iter::once(text)).pop()
}

fn typo_budget(chars: usize) -> usize {
    match chars {
        0..=2 => 0,
        3..=5 => 1,
        _ => 2,
    }
}

fn score_candidate(query: &[char], candidate: &str, max_distance: usize) -> Option<(u32, usize)> {
    let candidate = candidate.trim();
    if candidate.is_empty() {
        return None;
    }
    if candidate.contains(&query.iter().collect::<String>()) {
        let compactness = candidate.chars().count().saturating_sub(query.len()) as u32;
        return Some((10_000u32.saturating_sub(compactness), 0));
    }

    let mut best: Option<(usize, usize)> = None;
    for token in tokens(candidate) {
        let chars: Vec<char> = token.chars().collect();
        if chars.is_empty() {
            continue;
        }
        let Some(distance) = damerau_levenshtein_bounded(query, &chars, max_distance) else {
            continue;
        };
        let length_delta = query.len().abs_diff(chars.len());
        let candidate = (distance, length_delta);
        if best.is_none_or(|current| candidate.cmp(&current) == Ordering::Less) {
            best = Some(candidate);
        }
    }
    let (distance, length_delta) = best?;
    let score = 8_000u32
        .saturating_sub((distance as u32) * 2_000)
        .saturating_sub((length_delta as u32) * 100);
    Some((score, distance))
}

fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|token| !token.is_empty())
}

fn damerau_levenshtein_bounded(
    left: &[char],
    right: &[char],
    max_distance: usize,
) -> Option<usize> {
    if left.len().abs_diff(right.len()) > max_distance {
        return None;
    }
    let mut previous_previous = vec![0usize; right.len() + 1];
    let mut previous = (0..=right.len()).collect::<Vec<_>>();
    let mut current = vec![0usize; right.len() + 1];

    for (left_index, left_char) in left.iter().enumerate() {
        current[0] = left_index + 1;
        let mut row_min = current[0];
        for (right_index, right_char) in right.iter().enumerate() {
            let substitution = previous[right_index] + usize::from(left_char != right_char);
            let insertion = current[right_index] + 1;
            let deletion = previous[right_index + 1] + 1;
            let mut value = substitution.min(insertion).min(deletion);
            if left_index > 0
                && right_index > 0
                && left_char == &right[right_index - 1]
                && left[left_index - 1] == *right_char
            {
                value = value.min(previous_previous[right_index - 1] + 1);
            }
            current[right_index + 1] = value;
            row_min = row_min.min(value);
        }
        if row_min > max_distance {
            return None;
        }
        std::mem::swap(&mut previous_previous, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    (previous[right.len()] <= max_distance).then_some(previous[right.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_exact_before_a_typo() {
        let ranked = rank("благодать", ["благдоать", "благодать"]);
        assert_eq!(ranked[0].index, 1);
        assert_eq!(ranked[1].distance, 1);
    }

    #[test]
    fn accepts_a_transposition() {
        assert!(matches("схмеа", "схема"));
    }

    #[test]
    fn keeps_short_queries_exact() {
        assert!(!matches("ми", "мы"));
        assert!(matches("ми", "мир"));
    }

    #[test]
    fn ignores_scattered_noise() {
        assert!(!matches("благодать", "было много лет назад"));
    }
}

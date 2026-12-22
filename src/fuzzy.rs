//! Fuzzy matching of the search query against each host's text.
//!
//! Matching is done by the `nucleo-matcher` crate, which reads the query in fzf syntax.
//! Words separated by spaces must each match somewhere in the row.

use std::cmp::Reverse;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub row_index: usize,
    /// Character positions in the row's text that matched the query, in order.
    pub positions: Vec<u32>,
}

pub struct FuzzyFilter {
    matcher: Matcher,
    /// The row's text split into characters, reused for every row.
    text_buffer: Vec<char>,
}

impl FuzzyFilter {
    pub fn new() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            text_buffer: Vec::new(),
        }
    }

    /// Returns the rows that match `query`, best match first. Rows with equal scores keep their order.
    pub fn filter(&mut self, row_texts: &[String], query: &str) -> Vec<Match> {
        if query.trim().is_empty() {
            return (0..row_texts.len())
                .map(|row_index| Match {
                    row_index,
                    positions: Vec::new(),
                })
                .collect();
        }
        // Smart case: each word is case-sensitive only when it contains an uppercase letter.
        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
        let mut scored_matches: Vec<(u32, Match)> = row_texts
            .iter()
            .enumerate()
            .filter_map(|(row_index, text)| {
                let (score, positions) = self.score(&pattern, text)?;
                Some((
                    score,
                    Match {
                        row_index,
                        positions,
                    },
                ))
            })
            .collect();
        // `sort_by_key` is stable, which keeps pinned and recent hosts above others that score the same.
        scored_matches.sort_by_key(|(score, _)| Reverse(*score));
        scored_matches.into_iter().map(|(_, found)| found).collect()
    }

    fn score(&mut self, pattern: &Pattern, text: &str) -> Option<(u32, Vec<u32>)> {
        let mut positions = Vec::new();
        // `Utf32Str::new` reports positions in bytes or in grapheme clusters, depending on the text.
        // Passing characters makes every position a character position, which is what the picker counts.
        self.text_buffer.clear();
        self.text_buffer.extend(text.chars());
        let haystack = Utf32Str::Unicode(&self.text_buffer);
        let score = pattern.indices(haystack, &mut self.matcher, &mut positions)?;
        // Each word in the query adds its own positions, so they can overlap and be out of order.
        positions.sort_unstable();
        positions.dedup();
        Some((score, positions))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(values: &[&str]) -> Vec<String> {
        values.iter().map(ToString::to_string).collect()
    }

    fn matched_rows(row_texts: &[String], query: &str) -> Vec<usize> {
        FuzzyFilter::new()
            .filter(row_texts, query)
            .into_iter()
            .map(|found| found.row_index)
            .collect()
    }

    #[test]
    fn empty_query_matches_everything_in_order() {
        let row_texts = texts(&["a", "b", "c"]);
        assert_eq!(matched_rows(&row_texts, "  "), [0, 1, 2]);
    }

    #[test]
    fn matches_letters_in_order_with_gaps() {
        let row_texts = texts(&["prod-db", "staging-web", "dev-box"]);
        assert_eq!(matched_rows(&row_texts, "pdb"), [0]);
    }

    #[test]
    fn every_word_must_match() {
        let row_texts = texts(&["db-1 via bastion", "db-2", "web via bastion"]);
        assert_eq!(matched_rows(&row_texts, "db bastion"), [0]);
    }

    #[test]
    fn better_matches_come_first() {
        let row_texts = texts(&["d-e-v", "dev"]);
        assert_eq!(matched_rows(&row_texts, "dev"), [1, 0]);
    }

    /// Pinned and recent hosts come first in the input, so they win ties only if equal scores keep the input order.
    #[test]
    fn equal_scores_keep_their_order() {
        let row_texts = texts(&["dev-a", "dev-b"]);
        assert_eq!(matched_rows(&row_texts, "dev"), [0, 1]);
        let row_texts = texts(&["dev-b", "dev-a"]);
        assert_eq!(matched_rows(&row_texts, "dev"), [0, 1]);
    }

    #[test]
    fn reports_matched_positions() {
        let found = FuzzyFilter::new().filter(&texts(&["prod-db"]), "pdb");
        assert_eq!(found[0].positions, [0, 5, 6]);
    }
}

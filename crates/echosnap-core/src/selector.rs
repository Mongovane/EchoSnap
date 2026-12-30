use std::collections::HashMap;

use rand::seq::SliceRandom;
use rand::Rng;

use crate::models::WordCategory;

/// Shuffle-bag selector that avoids repeating the same phrase back-to-back.
///
/// Fixes the original C# bug (`new Random((int)DateTime.Now.Ticks)`) where
/// rapid hotkey presses often returned the exact same line.
#[derive(Debug, Default)]
pub struct ShuffleBag {
    bags: HashMap<String, Vec<String>>,
    last_sent: HashMap<String, String>,
}

impl ShuffleBag {
    pub fn new() -> Self {
        Self::default()
    }

    /// Invalidates cached order for a category after edits/imports/deletions.
    pub fn invalidate(&mut self, category_id: &str) {
        self.bags.remove(category_id);
    }

    pub fn invalidate_all(&mut self) {
        self.bags.clear();
    }

    /// Picks the next phrase from `category`. Returns `None` if empty instead of panicking.
    pub fn next_phrase(&mut self, category: &WordCategory, no_repeat: bool) -> Option<String> {
        if category.words.is_empty() {
            return None;
        }
        let mut rng = rand::thread_rng();

        if !no_repeat || category.words.len() == 1 {
            let idx = rng.gen_range(0..category.words.len());
            let entry = &category.words[idx];
            self.last_sent.insert(category.id.clone(), entry.id.clone());
            return Some(entry.content.clone());
        }

        // Remove any stale ids not currently in the category.
        let valid: std::collections::HashSet<&str> =
            category.words.iter().map(|w| w.id.as_str()).collect();
        let bag = self.bags.entry(category.id.clone()).or_default();
        bag.retain(|id| valid.contains(id.as_str()));

        if bag.is_empty() {
            let mut ids: Vec<String> = category.words.iter().map(|w| w.id.clone()).collect();
            ids.shuffle(&mut rng);
            // Avoid starting the new cycle with the phrase that just ended the last cycle.
            if let Some(last_id) = self.last_sent.get(&category.id) {
                if ids.len() > 1 && ids.last() == Some(last_id) {
                    ids.swap(0, ids.len() - 1);
                }
            }
            *bag = ids;
        }

        while let Some(id) = bag.pop() {
            if let Some(word) = category.words.iter().find(|w| w.id == id) {
                self.last_sent.insert(category.id.clone(), id);
                return Some(word.content.clone());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::WordEntry;

    #[test]
    fn empty_category_returns_none_without_panic() {
        let cat = WordCategory::new("空", vec![]);
        let mut bag = ShuffleBag::new();
        assert_eq!(bag.next_phrase(&cat, true), None);
    }

    #[test]
    fn shuffle_bag_visits_all_phrases_before_repeating() {
        let cat = WordCategory::new(
            "t",
            vec![
                WordEntry::new("a"),
                WordEntry::new("b"),
                WordEntry::new("c"),
            ],
        );
        let mut bag = ShuffleBag::new();
        let round: Vec<String> = (0..3).filter_map(|_| bag.next_phrase(&cat, true)).collect();
        let set: std::collections::HashSet<_> = round.iter().collect();
        assert_eq!(set.len(), 3);
        // Next round's first element must not repeat the last element of the previous round.
        let next = bag.next_phrase(&cat, true).unwrap();
        assert_ne!(next, round[2]);
    }
}

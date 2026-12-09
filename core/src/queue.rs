//! What was played, what plays, and what's up next.

use std::collections::{HashSet, VecDeque};

use crate::player::Item;

/// How far back "previous" goes.
const KEPT: usize = 200;

#[derive(Debug, Default)]
pub struct Queue {
    played: Vec<Item>,
    current: Option<Item>,
    next: VecDeque<Item>,
    /// Whether more is to be added before it runs out.
    endless: bool,
}

impl Queue {
    pub fn current(&self) -> Option<&Item> {
        self.current.as_ref()
    }

    pub fn next(&self) -> impl ExactSizeIterator<Item = &Item> {
        self.next.iter()
    }

    /// Those of all songs in here, also the ones that were played.
    pub fn tracks(&self) -> impl Iterator<Item = i64> {
        self.played.iter().chain(&self.current).chain(&self.next).map(|item| item.track)
    }

    pub fn is_endless(&self) -> bool {
        self.endless
    }

    /// Plays these and nothing else. Returns what the player has to play.
    pub fn play(&mut self, items: Vec<Item>, endless: bool) -> Vec<Item> {
        self.retire_current();
        self.next = items.into();
        self.endless = endless;
        self.start_first()
    }

    /// Goes on with one that's up next. What's before it is dropped.
    pub fn play_from(&mut self, id: u64) -> Option<Vec<Item>> {
        let at = self.next.iter().position(|item| item.id == id)?;
        self.retire_current();
        self.next.drain(..at);
        Some(self.start_first())
    }

    /// Goes back to the one before. The current one is up next then.
    pub fn back(&mut self) -> Option<Vec<Item>> {
        let previous = self.played.pop()?;
        if let Some(current) = self.current.take() {
            self.next.push_front(current);
        }
        self.next.push_front(previous);
        Some(self.start_first())
    }

    /// Right after the current one.
    pub fn insert(&mut self, items: Vec<Item>) {
        for item in items.into_iter().rev() {
            self.next.push_front(item);
        }
    }

    /// At the end.
    pub fn add(&mut self, items: Vec<Item>) {
        self.next.extend(items);
    }

    pub fn remove(&mut self, id: u64) {
        self.next.retain(|item| item.id != id);
    }

    /// Takes these tracks out of what's up next.
    pub fn leave_out(&mut self, tracks: &HashSet<i64>) {
        self.next.retain(|item| !tracks.contains(&item.track));
    }

    pub fn clear(&mut self) {
        self.next.clear();
        self.endless = false;
    }

    /// What the player really plays now, which is what counts.
    pub fn started(&mut self, item: &Item) {
        if self.current.as_ref().is_some_and(|current| current.id == item.id) {
            return;
        }
        self.retire_current();
        if let Some(at) = self.next.iter().position(|next| next.id == item.id) {
            self.next.drain(..=at);
        }
        self.current = Some(item.clone());
    }

    /// Nothing plays anymore.
    pub fn done(&mut self) {
        self.retire_current();
    }

    fn start_first(&mut self) -> Vec<Item> {
        let items = self.next.iter().cloned().collect();
        self.current = self.next.pop_front();
        items
    }

    fn retire_current(&mut self) {
        self.played.extend(self.current.take());
        let extra = self.played.len().saturating_sub(KEPT);
        self.played.drain(..extra);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::From;

    fn item(id: u64) -> Item {
        Item { id, song: 0, track: 0, from: From::Picked, path: "".into(), duration_ms: 1 }
    }

    fn items(ids: impl IntoIterator<Item = u64>) -> Vec<Item> {
        ids.into_iter().map(item).collect()
    }

    fn ids<'a>(items: impl IntoIterator<Item = &'a Item>) -> Vec<u64> {
        items.into_iter().map(|item| item.id).collect()
    }

    /// The current one, and what's up next.
    fn state(queue: &Queue) -> (Option<u64>, Vec<u64>) {
        (queue.current().map(|item| item.id), ids(queue.next()))
    }

    #[test]
    fn it_follows_the_player() {
        let mut queue = Queue::default();
        assert_eq!(ids(&queue.play(items([1, 2, 3]), false)), [1, 2, 3]);
        assert_eq!(state(&queue), (Some(1), vec![2, 3]));
        queue.started(&item(1));
        assert_eq!(state(&queue), (Some(1), vec![2, 3]));
        queue.started(&item(2));
        assert_eq!(state(&queue), (Some(2), vec![3]));
        queue.done();
        assert_eq!(state(&queue), (None, vec![3]));
    }

    #[test]
    fn up_next_can_be_changed() {
        let mut queue = Queue::default();
        queue.play(items([1, 2, 3]), true);
        queue.insert(items([4, 5]));
        queue.add(items([6]));
        assert_eq!(state(&queue), (Some(1), vec![4, 5, 2, 3, 6]));
        queue.remove(5);
        assert_eq!(ids(&queue.play_from(2).unwrap()), [2, 3, 6]);
        assert_eq!(state(&queue), (Some(2), vec![3, 6]));
        assert_eq!(queue.play_from(99), None);
        assert!(queue.is_endless());
        queue.clear();
        assert_eq!(state(&queue), (Some(2), vec![]));
        assert!(!queue.is_endless());
    }

    #[test]
    fn tracks_can_be_left_out() {
        let mut queue = Queue::default();
        let mut items = items([1, 2, 3, 4]);
        for item in &mut items {
            item.track = (item.id % 2) as i64;
        }
        queue.play(items, false);
        queue.leave_out(&HashSet::from([1]));
        // The current one is the player's to skip.
        assert_eq!(state(&queue), (Some(1), vec![2, 4]));
    }

    #[test]
    fn going_back_puts_the_current_one_up_next() {
        let mut queue = Queue::default();
        assert_eq!(queue.back(), None);
        queue.play(items([1, 2, 3]), false);
        queue.started(&item(2));
        assert_eq!(ids(&queue.back().unwrap()), [1, 2, 3]);
        queue.started(&item(1));
        assert_eq!(state(&queue), (Some(1), vec![2, 3]));
        assert_eq!(queue.back(), None);
    }

    #[test]
    fn something_removed_too_late_still_plays() {
        let mut queue = Queue::default();
        queue.play(items([1, 2, 3]), false);
        queue.remove(2);
        queue.started(&item(2));
        assert_eq!(state(&queue), (Some(2), vec![3]));
    }
}

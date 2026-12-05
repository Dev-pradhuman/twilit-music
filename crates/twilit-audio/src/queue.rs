//! Deterministic playback queue with reversible shuffle and repeat modes.

use rand::seq::SliceRandom;
use twilit_core::{QueueItem, RepeatMode, TrackId};

/// Threshold in milliseconds beyond which `Previous` restarts the current track.
pub const PREVIOUS_RESTART_THRESHOLD_MS: u64 = 3_000;

/// Outcome of requesting the previous track action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviousAction {
    /// Restart the currently playing track from `0ms`.
    RestartCurrent,
    /// Switch to the newly selected previous track index.
    SwitchedTrack,
    /// Queue is empty; nothing to play.
    Empty,
}

/// Ordered queue state machine supporting `RepeatMode` (`Off`, `All`, `One`) and reversible shuffle.
#[derive(Debug, Clone)]
pub struct PlaybackQueue {
    original_items: Vec<QueueItem>,
    play_order: Vec<usize>,
    current_pos: Option<usize>,
    repeat_mode: RepeatMode,
    shuffle: bool,
}

impl Default for PlaybackQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackQueue {
    /// Creates an empty playback queue (`RepeatMode::Off`, shuffle disabled).
    #[must_use]
    pub fn new() -> Self {
        Self {
            original_items: Vec::new(),
            play_order: Vec::new(),
            current_pos: None,
            repeat_mode: RepeatMode::Off,
            shuffle: false,
        }
    }

    /// Replaces the queue contents and selects `start_index` (clamped if out of range).
    pub fn set_items(&mut self, items: Vec<QueueItem>, start_index: usize) {
        self.original_items = items;
        if self.original_items.is_empty() {
            self.play_order.clear();
            self.current_pos = None;
            return;
        }

        let clamped_start = start_index.min(self.original_items.len().saturating_sub(1));
        self.play_order = (0..self.original_items.len()).collect();
        self.current_pos = Some(clamped_start);

        if self.shuffle {
            self.apply_shuffle_preserving_current();
        }
    }

    /// Clears all items from the queue.
    pub fn clear(&mut self) {
        self.original_items.clear();
        self.play_order.clear();
        self.current_pos = None;
    }

    /// Inserts items immediately after the current track (`play_next = true`) or appends them.
    pub fn enqueue_items(&mut self, items: Vec<QueueItem>, play_next: bool) {
        if items.is_empty() {
            return;
        }
        if self.original_items.is_empty() {
            self.set_items(items, 0);
            return;
        }

        let start_orig = self.original_items.len();
        let added_len = items.len();
        self.original_items.extend(items);
        let new_indices = start_orig..(start_orig + added_len);

        if play_next {
            let insert_at = self
                .current_pos
                .map_or(0, |pos| pos.saturating_add(1).min(self.play_order.len()));
            self.play_order.splice(insert_at..insert_at, new_indices);
        } else {
            self.play_order.extend(new_indices);
        }
    }

    /// Removes an item at active `play_order` position, returning `Some(true)` if the current track changed.
    pub fn remove_at(&mut self, active_pos: usize) -> Option<bool> {
        let orig_idx = *self.play_order.get(active_pos)?;
        self.play_order.remove(active_pos);
        self.original_items.remove(orig_idx);

        for idx in &mut self.play_order {
            if *idx > orig_idx {
                *idx -= 1;
            }
        }

        if self.play_order.is_empty() {
            self.current_pos = None;
            return Some(true);
        }

        match self.current_pos {
            Some(cur) if active_pos < cur => {
                self.current_pos = Some(cur - 1);
                Some(false)
            }
            Some(cur) if active_pos == cur => {
                self.current_pos = Some(cur.min(self.play_order.len().saturating_sub(1)));
                Some(true)
            }
            _ => Some(false),
        }
    }

    /// Reorders an item within active `play_order`, preserving which track is currently playing.
    pub fn move_item(&mut self, from_pos: usize, to_pos: usize) -> bool {
        if from_pos >= self.play_order.len()
            || to_pos >= self.play_order.len()
            || from_pos == to_pos
        {
            return false;
        }

        let moved = self.play_order.remove(from_pos);
        self.play_order.insert(to_pos, moved);

        if let Some(cur) = self.current_pos {
            if cur == from_pos {
                self.current_pos = Some(to_pos);
            } else if from_pos < cur && cur <= to_pos {
                self.current_pos = Some(cur - 1);
            } else if to_pos <= cur && cur < from_pos {
                self.current_pos = Some(cur + 1);
            }
        }

        true
    }

    /// Synchronizes liked state for matching track IDs inside the queue.
    pub fn set_track_liked(&mut self, track_id: &TrackId, liked: bool) -> bool {
        let mut changed = false;
        for item in &mut self.original_items {
            if &item.track.id == track_id && item.track.is_liked != liked {
                item.track.is_liked = liked;
                changed = true;
            }
        }
        changed
    }

    /// Number of items in the queue.
    #[must_use]
    pub fn len(&self) -> usize {
        self.play_order.len()
    }

    /// Returns `true` when the queue contains zero items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.play_order.is_empty()
    }

    /// Active playback cursor index within the current play order.
    #[must_use]
    pub fn current_index(&self) -> Option<usize> {
        self.current_pos
    }

    /// Synchronizes cursor index (e.g., when a gapless pre-buffered track starts playing).
    pub fn set_current_index(&mut self, pos: usize) -> Option<&QueueItem> {
        if pos < self.play_order.len() {
            self.current_pos = Some(pos);
            self.current()
        } else {
            None
        }
    }

    /// Returns the currently selected `QueueItem`, if any.
    #[must_use]
    pub fn current(&self) -> Option<&QueueItem> {
        let pos = self.current_pos?;
        let orig_idx = *self.play_order.get(pos)?;
        self.original_items.get(orig_idx)
    }

    /// Returns the queue items in their active play order (shuffled if shuffle is enabled).
    #[must_use]
    pub fn ordered_items(&self) -> Vec<QueueItem> {
        self.play_order
            .iter()
            .filter_map(|&idx| self.original_items.get(idx).cloned())
            .collect()
    }

    /// Returns an item at a specific active-order position.
    #[must_use]
    pub fn get_at(&self, pos: usize) -> Option<&QueueItem> {
        let orig_idx = *self.play_order.get(pos)?;
        self.original_items.get(orig_idx)
    }

    /// Active repeat mode.
    #[must_use]
    pub const fn repeat_mode(&self) -> RepeatMode {
        self.repeat_mode
    }

    /// Updates the queue repeat mode.
    pub fn set_repeat_mode(&mut self, mode: RepeatMode) {
        self.repeat_mode = mode;
    }

    /// Whether shuffle is currently enabled.
    #[must_use]
    pub const fn is_shuffle(&self) -> bool {
        self.shuffle
    }

    /// Enables or disables shuffle while preserving the currently playing track.
    pub fn set_shuffle(&mut self, enabled: bool) {
        if self.shuffle == enabled {
            return;
        }
        self.shuffle = enabled;
        if self.original_items.is_empty() {
            return;
        }

        if enabled {
            self.apply_shuffle_preserving_current();
        } else {
            let current_orig = self
                .current_pos
                .and_then(|pos| self.play_order.get(pos).copied());
            self.play_order = (0..self.original_items.len()).collect();
            self.current_pos = current_orig;
        }
    }

    /// Peeks the next track position to pre-buffer for gapless playback (`natural_eof = true`).
    #[must_use]
    pub fn peek_next_index(&self, from_pos: usize, manual_skip: bool) -> Option<usize> {
        if self.play_order.is_empty() || from_pos >= self.play_order.len() {
            return None;
        }
        if !manual_skip && self.repeat_mode == RepeatMode::One {
            return Some(from_pos);
        }
        let next = from_pos + 1;
        if next < self.play_order.len() {
            Some(next)
        } else if self.repeat_mode == RepeatMode::All {
            Some(0)
        } else {
            None
        }
    }

    /// Advances the cursor to the next track according to repeat rules.
    pub fn advance_next(&mut self, manual_skip: bool) -> Option<&QueueItem> {
        let cur = self.current_pos?;
        let next = self.peek_next_index(cur, manual_skip)?;
        self.current_pos = Some(next);
        self.current()
    }

    /// Handles `Previous`: restarts current track if `elapsed_ms > 3000`, otherwise moves back.
    pub fn go_previous(&mut self, elapsed_ms: u64) -> PreviousAction {
        let Some(cur) = self.current_pos else {
            return PreviousAction::Empty;
        };
        if self.play_order.is_empty() {
            return PreviousAction::Empty;
        }
        if elapsed_ms > PREVIOUS_RESTART_THRESHOLD_MS {
            return PreviousAction::RestartCurrent;
        }
        if cur > 0 {
            self.current_pos = Some(cur - 1);
            PreviousAction::SwitchedTrack
        } else if self.repeat_mode == RepeatMode::All && self.play_order.len() > 1 {
            self.current_pos = Some(self.play_order.len() - 1);
            PreviousAction::SwitchedTrack
        } else {
            PreviousAction::RestartCurrent
        }
    }

    fn apply_shuffle_preserving_current(&mut self) {
        let current_orig = self
            .current_pos
            .and_then(|pos| self.play_order.get(pos).copied());

        let mut rest: Vec<usize> = (0..self.original_items.len())
            .filter(|&idx| Some(idx) != current_orig)
            .collect();
        let mut rng = rand::rng();
        rest.shuffle(&mut rng);

        self.play_order.clear();
        if let Some(cur) = current_orig {
            self.play_order.push(cur);
            self.play_order.extend(rest);
            self.current_pos = Some(0);
        } else {
            self.play_order.extend(rest);
            self.current_pos = if self.play_order.is_empty() {
                None
            } else {
                Some(0)
            };
        }
    }
}

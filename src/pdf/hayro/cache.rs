//! A small size-bounded cache for per-page results (extracted text).

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

/// Keeps per-page values until their summed cost exceeds a budget, then
/// evicts the oldest pages first.
pub(super) struct BoundedCache<T> {
    budget: usize,
    used: usize,
    entries: HashMap<usize, (Rc<T>, usize)>,
    order: VecDeque<usize>,
}

impl<T> BoundedCache<T> {
    pub(super) fn new(budget: usize) -> Self {
        Self {
            budget,
            used: 0,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub(super) fn get(&self, page_index: usize) -> Option<Rc<T>> {
        self.entries
            .get(&page_index)
            .map(|(value, _)| Rc::clone(value))
    }

    /// A single value costing more than the whole budget is not kept.
    pub(super) fn insert(&mut self, page_index: usize, value: Rc<T>, cost: usize) {
        if cost > self.budget {
            return;
        }
        if let Some((_, old_cost)) = self.entries.remove(&page_index) {
            self.used -= old_cost;
            self.order.retain(|index| *index != page_index);
        }
        while self.used + cost > self.budget {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some((_, evicted_cost)) = self.entries.remove(&oldest) {
                self.used -= evicted_cost;
            }
        }
        self.used += cost;
        self.order.push_back(page_index);
        self.entries.insert(page_index, (value, cost));
    }

    #[cfg(test)]
    pub(super) fn used(&self) -> usize {
        self.used
    }
}

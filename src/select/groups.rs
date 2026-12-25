//! Groups: shapes that are selected, moved and erased as one. A shape lists the groups it is
//! in, innermost first, so that grouped shapes can be grouped again.
//! No `egui` here, so it can be tested on its own.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::Selection;
use crate::doc::{Document, Element, MOST_GROUPS};

/// The element `id` and all that share its outermost group and are not locked.
pub fn members(elements: &[Arc<Element>], id: u64) -> BTreeSet<u64> {
    mates(elements, id, false)
}

/// The element `id` and all that share its outermost group, those `locked` only if asked for.
pub(super) fn mates(elements: &[Arc<Element>], id: u64, locked: bool) -> BTreeSet<u64> {
    let group = elements.iter().find(|e| e.id == id).and_then(|e| e.groups.last());
    let shared = elements.iter().filter(|e| group.is_some() && e.groups.last() == group && (locked || !e.locked)).map(|e| e.id);
    shared.chain([id]).collect()
}

impl Selection {
    /// Take in the rest of every group that is partly selected.
    pub fn grow(&mut self, drawing: &Document) {
        let groups: BTreeSet<u64> = self.elements(drawing).filter_map(|e| e.groups.last().copied()).collect();
        let more = drawing.elements.iter().filter(|e| !e.locked && e.groups.last().is_some_and(|g| groups.contains(g)));
        self.ids.extend(more.map(|e| e.id));
    }

    /// Several shapes are selected that are not one group already.
    pub fn can_group(&self, drawing: &Document) -> bool {
        let mut chosen = self.elements(drawing);
        let Some(first) = chosen.next().map(|e| e.groups.last()) else { return false };
        self.ids.len() > 1 && chosen.any(|e| first.is_none() || e.groups.last() != first)
    }

    pub fn can_ungroup(&self, drawing: &Document) -> bool {
        self.elements(drawing).any(|e| !e.groups.is_empty())
    }

    /// Make one group of the selected shapes. They come together in the drawing order, where
    /// the topmost of them was. `next`: the first unused number.
    pub fn group(&self, drawing: &mut Document, next: &mut u64) -> bool {
        if !self.can_group(drawing) || self.elements(drawing).any(|e| e.groups.len() >= MOST_GROUPS) {
            return false;
        }
        let group = *next;
        *next += 1;
        let elements = Arc::make_mut(&mut drawing.elements);
        let Some(top) = elements.iter().rposition(|e| self.ids.contains(&e.id)) else { return false };
        let above = elements.split_off(top + 1);
        let (mine, mut rest): (Vec<_>, Vec<_>) = std::mem::take(elements).into_iter().partition(|e| self.ids.contains(&e.id));
        rest.extend(mine.into_iter().map(|mut e| {
            Arc::make_mut(&mut e).groups.push(group);
            e
        }));
        rest.extend(above);
        *elements = rest;
        true
    }

    /// Take the outermost group of each selected shape away.
    pub fn ungroup(&self, drawing: &mut Document) -> bool {
        if !self.can_ungroup(drawing) {
            return false;
        }
        for e in Arc::make_mut(&mut drawing.elements) {
            if self.ids.contains(&e.id) && !e.groups.is_empty() {
                Arc::make_mut(e).groups.pop();
            }
        }
        true
    }
}

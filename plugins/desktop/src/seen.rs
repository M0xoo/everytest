//! What a look found, and what stands for each of its elements.

use std::sync::Arc;

use everytest_app_sdk::{Area, Point, Screen};

#[derive(Clone)]
pub struct Seen<Node> {
    pub screen: Arc<Screen>,
    pub nodes: Arc<Vec<Node>>,
}

impl<Node> Default for Seen<Node> {
    fn default() -> Self {
        Self { screen: Arc::default(), nodes: Arc::default() }
    }
}

impl<Node: Clone> Seen<Node> {
    /// What is at a point, from the inside out; only what belongs to `on`, if that is given.
    pub fn at(&self, point: Point, on: Option<usize>) -> Vec<Node> {
        let Self { screen, nodes } = self;
        let is_there = |element: &usize| {
            let has_point = screen.elements[*element].is_visible && screen.elements[*element].area.has(point);
            has_point && on.is_none_or(|on| *element == on || screen.around(*element).any(|outer| outer == on))
        };
        let is_in_menu = |element: &usize| screen.around(*element).any(|outer| screen.elements[outer].role == "menu");
        // An open menu is in front of what comes after it, and so is a window.
        let front = |element: &usize| std::cmp::Reverse(screen.around(*element).last().unwrap_or(*element));
        let found = || (0..screen.elements.len()).filter(is_there);
        let inner = found().rfind(is_in_menu).or_else(|| found().max_by_key(front));
        let Some(inner) = inner.or(on) else { return Vec::new() };
        std::iter::once(inner).chain(screen.around(inner)).filter_map(|element| nodes.get(element).cloned()).collect()
    }
}

pub fn meet(one: &Area, other: &Area) -> Area {
    Area {
        left: one.left.max(other.left),
        top: one.top.max(other.top),
        right: one.right.min(other.right),
        bottom: one.bottom.min(other.bottom),
    }
}

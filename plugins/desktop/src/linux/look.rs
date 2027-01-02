//! What the elements that an app tells about look like to a test.

use std::{collections::HashSet, sync::Arc};

use everytest_app_sdk::{Area, Element, Point, Screen};

use super::{
    bus::Object,
    display::Window,
    node::{Node, Told, Toolkit, role, state},
};
use crate::seen::meet;

/// What stands for an element.
#[derive(Clone, Copy)]
pub struct Meant {
    /// Which of the nodes it is.
    pub node: usize,
    /// The window it is in, on the display.
    pub window: Option<u64>,
    /// Whether the app does not tell where it is.
    pub is_lost: bool,
}

#[derive(Default)]
pub struct Look {
    pub screen: Screen,
    pub meant: Vec<Meant>,
    pub told: Arc<Told>,
    /// The menus that GTK 3 opens for its combo boxes.
    lists: HashSet<Object>,
}

/// Where the elements around one put it.
#[derive(Clone, Copy)]
struct Place {
    parent: Option<usize>,
    /// What can be seen of whatever is around it.
    clip: Option<Area>,
    /// How far what the app says is from the screen.
    shift: Point,
    window: Option<u64>,
    is_lost: bool,
}

const CALLED_BY_CONTENT: &[&str] =
    &["button", "cell", "checkbox", "columnheader", "link", "menuitem", "option", "radio", "row", "tab", "treeitem"];

/// By the names of ARIA; empty for what only holds others.
fn role_of(node: &Node, around: &str) -> &'static str {
    match node.role {
        role::ALERT | role::DIALOG | role::FILE_CHOOSER if !node.is_web || node.role == role::DIALOG => "dialog",
        role::ALERT => "alert",
        role::BUTTON | role::BUTTON_MENU | role::TOGGLE_BUTTON => "button",
        role::CHECK_BOX => "checkbox",
        role::CHECK_MENU_ITEM | role::MENU_ITEM | role::RADIO_MENU_ITEM if around == "listbox" => "option",
        role::CHECK_MENU_ITEM | role::MENU_ITEM | role::RADIO_MENU_ITEM => "menuitem",
        // GTK 3 does not tell an entry that opens a menu from the menu.
        role::MENU if !node.name.is_empty() && matches!(around, "menubar" | "menu" | "menuitem") => "menuitem",
        role::MENU | role::POPUP_MENU => "menu",
        role::COLUMN_HEADER | role::TABLE_COLUMN_HEADER => "columnheader",
        role::ROW_HEADER | role::TABLE_ROW_HEADER => "rowheader",
        role::COMBO_BOX => "combobox",
        role::DOCUMENT_WEB => "document",
        // What web views put in front of the entries of a list.
        role::TEXT if node.is_web && !node.is(state::FOCUSABLE) => "text",
        role::ENTRY | role::PASSWORD | role::TERMINAL | role::TEXT => "textbox",
        role::FRAME | role::WINDOW => "window",
        role::HEADING => "heading",
        role::ICON | role::IMAGE => "img",
        role::LABEL | role::STATIC => "text",
        role::LINK => "link",
        role::LIST if node.is_web => "list",
        role::LIST | role::LIST_BOX => "listbox",
        role::LIST_ITEM if around == "list" => "listitem",
        role::LIST_ITEM => "option",
        role::MENU_BAR => "menubar",
        role::NOTIFICATION | role::STATUS_BAR => "status",
        role::PAGE_TAB => "tab",
        role::PAGE_TAB_LIST => "tablist",
        role::PROGRESS_BAR => "progressbar",
        role::RADIO_BUTTON => "radio",
        role::SLIDER => "slider",
        role::SPIN_BUTTON => "spinbutton",
        role::SWITCH => "switch",
        role::TABLE => "table",
        role::TABLE_CELL => "cell",
        role::TABLE_ROW => "row",
        role::TOOL_BAR => "toolbar",
        role::TOOL_TIP => "tooltip",
        role::TREE | role::TREE_TABLE => "tree",
        role::TREE_ITEM => "treeitem",
        _ => "",
    }
}

impl Look {
    /// `windows` has the frontmost first. `is_local` says that no app knows where its windows are, as on Wayland.
    pub fn new(told: Told, windows: &[Window], is_local: bool) -> Self {
        let mut look = Self { told: Arc::new(told), ..Self::default() };
        let is_list = |node: &&Node| matches!(node.role, role::MENU | role::POPUP_MENU);
        let nodes = &look.told.nodes;
        let combo_boxes = nodes.iter().filter(|node| node.role == role::COMBO_BOX);
        let inside = combo_boxes.flat_map(|combo_box| &combo_box.children).map(|child| &nodes[*child]);
        look.lists = inside.filter(is_list).map(|list| list.object.clone()).collect();
        let matched = look.match_windows(windows);
        let is_shifted = |node: &Node| is_local || node.toolkit == Toolkit::Gtk4;
        let size = |area: &Area| Point { x: area.right - area.left, y: area.bottom - area.top };
        // GTK 3 counts from the edge of the shadow that it draws around a window.
        let corners: Vec<_> = (0..windows.len())
            .map(|window| {
                let (area, root) = (&windows[window].area, matched.iter().find(|(_, other)| *other == Some(window)));
                let (shown, told) = (size(area), root.map_or(size(area), |(root, _)| size(&nodes[*root].area)));
                let shadow = |told: f64, shown: f64| if is_local { ((told - shown) / 2.0).max(0.0) } else { 0.0 };
                Point { x: area.left - shadow(told.x, shown.x), y: area.top - shadow(told.y, shown.y) }
            })
            .collect();
        let mut popups: Vec<_> = windows.iter().filter(|window| window.is_popup).collect();
        for (root, window) in matched {
            // Those that nobody lists are counted from the one in front.
            let nodes = &look.told.nodes;
            let corner = corners.get(window.unwrap_or_default()).filter(|_| is_shifted(&nodes[root]));
            let shift = corner.copied().unwrap_or(Point { x: 0.0, y: 0.0 });
            // GTK 3 forgets how far inside its window the thing is that a menu belongs to.
            let is_lost = is_local && window.is_none() && nodes[root].children.iter().any(|child| is_list(&&nodes[*child]));
            let window = window.map(|window| windows[window].id);
            let place = Place { parent: None, clip: None, shift, window, is_lost };
            look.take_in(root, place, &mut popups);
        }
        look.keep_one_focus();
        look.cover(windows);
        look.screen.title = look.screen.elements.first().map(|window| window.label.clone()).unwrap_or_default();
        look
    }

    /// Which window on the display each window of the app is, the frontmost first.
    fn match_windows(&self, windows: &[Window]) -> Vec<(usize, Option<usize>)> {
        let mut left: Vec<_> = (0..windows.len()).collect();
        let mut matched: Vec<_> = self
            .told
            .windows
            .iter()
            .map(|root| {
                let node = &self.told.nodes[*root];
                let differs = |window: &usize| {
                    let (one, other) = (&windows[*window].area, &node.area);
                    let size = (one.right - one.left - other.right + other.left).abs()
                        + (one.bottom - one.top - other.bottom + other.top).abs();
                    (windows[*window].title != node.name, size)
                };
                let is_like = |window: &usize| windows[*window].is_popup == (node.role == role::WINDOW && node.name.is_empty());
                let found = left.iter().copied().filter(is_like).min_by(|one, other| {
                    let (one, other) = (differs(one), differs(other));
                    one.0.cmp(&other.0).then(one.1.total_cmp(&other.1))
                });
                left.retain(|window| Some(*window) != found);
                (*root, found)
            })
            .collect();
        matched.sort_by_key(|(_, window)| window.unwrap_or(usize::MAX));
        matched
    }

    fn take_in(&mut self, index: usize, mut place: Place, popups: &mut Vec<&Window>) {
        let told = Arc::clone(&self.told);
        let node = &told.nodes[index];
        let around = place.parent.map(|parent| &*self.screen.elements[parent].role).unwrap_or_default();
        // GTK 4 builds its combo boxes from a button, which says the same.
        // Open or not, GTK 3 has a list in the combo box; one that is open is in a window as well, and only there in sight.
        let is_list = self.lists.contains(&node.object);
        if (is_list && around == "combobox")
            || node.role == role::SCROLL_BAR
            || (node.role == role::TOGGLE_BUTTON && around == "combobox")
        {
            return;
        }
        let is_popup = node.is_popup && node.toolkit == Toolkit::Gtk4;
        if is_popup {
            place.clip = None;
            let size = |area: &Area| (area.right - area.left, area.bottom - area.top);
            let (width, height) = size(&node.area);
            let far = |window: &&Window| (size(&window.area).0 - width).abs() + (size(&window.area).1 - height).abs();
            let found = (0..popups.len()).min_by(|one, other| far(&popups[*one]).total_cmp(&far(&popups[*other])));
            match found.map(|found| popups.remove(found)) {
                Some(window) => {
                    let (to, from) = (window.area.middle(), node.area.middle());
                    place.shift = Point { x: to.x - from.x, y: to.y - from.y };
                }
                None => place.is_lost = true,
            }
        }
        let is_said = place.parent.is_some_and(|parent| self.screen.elements[parent].label == node.name);
        let role = if is_list { "listbox" } else { role_of(node, around) };
        // What is written on something is also what it is called, and would be found twice.
        if is_said && role == "text" && CALLED_BY_CONTENT.contains(&around) {
            return;
        }
        // A list that belongs to a combo box goes beyond the window, and so does a menu.
        let is_apart = role == "menu" || (role == "listbox" && around == "combobox");
        let whole = Area {
            left: node.area.left + place.shift.x,
            top: node.area.top + place.shift.y,
            right: node.area.right + place.shift.x,
            bottom: node.area.bottom + place.shift.y,
        };
        let clip = place.clip.filter(|_| !is_apart).unwrap_or(whole);
        let area = meet(&whole, &clip);
        let is_editable = role == "textbox" && node.is(state::EDITABLE) && !node.is(state::READ_ONLY);
        let text = match (role, node.number) {
            ("slider" | "spinbutton" | "progressbar", Some(number)) => number.to_string(),
            ("text", _) if !node.name.is_empty() => node.name.clone(),
            ("combobox", _) if node.text.as_ref().is_none_or(String::is_empty) => self.chosen(index),
            _ if node.role == role::PASSWORD => String::new(),
            _ => node.text.clone().unwrap_or_default(),
        };
        let is_checkable = matches!(role, "checkbox" | "radio" | "switch")
            || matches!(node.role, role::TOGGLE_BUTTON | role::CHECK_MENU_ITEM | role::RADIO_MENU_ITEM);
        let scrolls = |child: &usize| self.told.nodes[*child].role == role::SCROLL_BAR;
        let is_scrollable = node.role == role::SCROLL_PANE || node.children.iter().any(scrolls);
        let element = Element {
            parent: place.parent,
            window: 0,
            role: role.into(),
            text,
            label: if role == "text" { String::new() } else { node.name.clone() },
            placeholder: if is_editable { node.hint.clone() } else { String::new() },
            id: node.id.clone(),
            area,
            is_visible: node.is(state::SHOWING) && !area.is_empty(),
            is_enabled: node.is(state::SENSITIVE) || node.is(state::ENABLED),
            is_checked: is_checkable.then(|| node.is(state::CHECKED) || node.is(state::PRESSED)),
            is_selected: node.is(state::SELECTED),
            is_focused: node.is(state::FOCUSED),
            is_editable,
            is_secret: node.role == role::PASSWORD,
            is_scrollable: is_scrollable || (node.toolkit == Toolkit::Qt && matches!(role, "listbox" | "table" | "tree")),
            ..Element::default()
        };
        let narrows = matches!(role, "window" | "dialog" | "menu" | "listbox" | "tree" | "table") || is_scrollable;
        place.clip = Some(if narrows && !area.is_empty() { area } else { clip });
        let inside = place.clip.unwrap_or_default();
        place.parent = Some(self.push(element, index, place));
        let children = node.children.clone();
        if matches!(role, "table" | "tree") {
            self.take_in_rows(index, &children, inside, place, popups);
        } else {
            children.into_iter().for_each(|child| self.take_in(child, place, popups));
        }
    }

    fn push(&mut self, element: Element, node: usize, place: Place) -> usize {
        self.screen.elements.push(element);
        self.meant.push(Meant { node, window: place.window, is_lost: place.is_lost });
        self.meant.len() - 1
    }

    /// What a combo box has chosen, where only its entries say so.
    fn chosen(&self, combobox: usize) -> String {
        let nodes = &self.told.nodes;
        let mut inner = nodes[combobox].children.clone();
        while let Some(index) = inner.pop() {
            if nodes[index].is(state::SELECTED) && !nodes[index].name.is_empty() {
                return nodes[index].name.clone();
            }
            inner.extend(&nodes[index].children);
        }
        nodes[combobox].name.clone()
    }

    /// Most toolkits tell the cells of a table one after the other, and nothing of its rows.
    fn take_in_rows(&mut self, table: usize, children: &[usize], inside: Area, place: Place, popups: &mut Vec<&Window>) {
        let is_cell = |node: &Node| matches!(node.role, role::TABLE_CELL | role::ROW_HEADER | role::TABLE_ROW_HEADER);
        let nodes = &self.told.nodes;
        let columns = children.iter().filter(|child| nodes[**child].role == role::TABLE_COLUMN_HEADER).count();
        let (cells, others): (Vec<usize>, Vec<usize>) = children.iter().partition(|child| is_cell(&nodes[**child]));
        others.into_iter().for_each(|child| self.take_in(child, place, popups));
        let nodes = &self.told.nodes;
        let rows: Vec<Vec<usize>> = if nodes[table].toolkit != Toolkit::Qt && columns > 0 {
            cells.chunks(columns).map(<[usize]>::to_vec).collect()
        } else {
            cells.chunk_by(|one, other| nodes[*one].area.top == nodes[*other].area.top).map(<[usize]>::to_vec).collect()
        };
        // Those out of sight may not say where they are, but the ones before and after them do.
        let told = Arc::clone(&self.told);
        let is_placed = |row: &Vec<usize>| row.iter().any(|cell| told.nodes[*cell].area.top > f64::from(i32::MIN));
        let first = rows.iter().position(is_placed).unwrap_or_default();
        let is_popup = place.parent.is_some_and(|parent| {
            let root = self.screen.around(parent).last().unwrap_or(parent);
            self.told.nodes[self.meant[root].node].role == role::WINDOW
        });
        let kind = match () {
            // Web views open the list of a combo box like this.
            () if is_popup => "option",
            () if matches!(self.told.nodes[table].role, role::TREE | role::TREE_TABLE) => "treeitem",
            () => "row",
        };
        for (at, row) in rows.iter().enumerate() {
            let start = self.screen.elements.len();
            if let [cell] = &**row {
                self.take_in(*cell, place, popups);
                if let Some(element) = self.screen.elements.get_mut(start) {
                    element.role = kind.into();
                    element.text.clear();
                }
            } else {
                let parent = self.push(Element { parent: place.parent, role: kind.into(), ..Element::default() }, row[0], place);
                row.iter().for_each(|cell| self.take_in(*cell, Place { parent: Some(parent), ..place }, popups));
                let cells: Vec<_> =
                    self.screen.elements[start + 1..].iter().filter(|cell| cell.parent == Some(parent)).cloned().collect();
                let row = &mut self.screen.elements[start];
                row.is_visible = cells.iter().any(|cell| cell.is_visible);
                row.is_enabled = cells.iter().any(|cell| cell.is_enabled);
                row.is_selected = cells.iter().any(|cell| cell.is_selected);
                let seen = cells.iter().filter(|cell| cell.is_visible).map(|cell| cell.area);
                row.area = seen.reduce(|one, other| around(&one, &other)).unwrap_or_default();
            }
            if !is_placed(row) {
                let top = if at < first { inside.top - 2.0 } else { inside.bottom + 1.0 };
                let area = Area { left: inside.left, right: inside.right, top, bottom: top + 1.0 };
                self.screen.elements[start..].iter_mut().for_each(|element| {
                    (element.area, element.is_visible) = (area, false);
                });
            }
        }
    }

    /// Whatever is around the focus may say that it has it as well.
    fn keep_one_focus(&mut self) {
        let elements = &mut self.screen.elements;
        let window = |elements: &[Element], element: usize| {
            std::iter::successors(Some(element), |element| elements[*element].parent).last().unwrap_or(element)
        };
        let has = |elements: &[Element], element: usize| elements[element].is_focused && elements[element].is_visible;
        let first = (0..elements.len()).find(|element| has(elements, *element)).map(|element| window(elements, element));
        let inner = (0..elements.len()).rfind(|element| has(elements, *element) && Some(window(elements, *element)) == first);
        elements.iter_mut().enumerate().for_each(|(element, about)| about.is_focused = Some(element) == inner);
    }

    /// Whoever uses the app cannot get at a window that waits for a dialog, and neither can tests.
    fn cover(&mut self, windows: &[Window]) {
        const EVERYWHERE: Area = Area { left: f64::MIN, top: f64::MIN, right: f64::MAX, bottom: f64::MAX };
        let is_modal = |root: usize| {
            let Meant { node, window, .. } = self.meant[root];
            let on_display = window.and_then(|id| windows.iter().find(|window| window.id == id));
            self.told.nodes[node].is(state::MODAL) || on_display.is_some_and(|window| window.is_modal)
        };
        let is_root = |element: &usize| self.screen.elements[*element].parent.is_none();
        let Some(dialog) = (0..self.meant.len()).filter(is_root).find(|root| is_modal(*root)) else { return };
        let Some(next) = (dialog + 1..self.meant.len()).find(is_root) else { return };
        self.screen.windows.push(EVERYWHERE);
        self.screen.elements[next..].iter_mut().for_each(|element| element.window = 1);
    }
}

pub fn around(one: &Area, other: &Area) -> Area {
    Area {
        left: one.left.min(other.left),
        top: one.top.min(other.top),
        right: one.right.max(other.right),
        bottom: one.bottom.max(other.bottom),
    }
}

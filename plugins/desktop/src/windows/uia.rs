//! What an app tells about its elements through UI Automation, and what those can do by themselves.

use std::{
    sync::{
        LazyLock,
        mpsc::{Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use everytest_app_sdk::Area;
use everytest_plugin_sdk::{PluginError, Result};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
            Variant::VARIANT,
        },
        UI::Accessibility::*,
    },
    core::{BSTR, Interface, Ref, implement, w},
};

use super::window::{Window, area_of};

/// More of a text than this is not read.
const LONGEST_TEXT: i32 = 100_000;
/// How long to wait for an app to begin with a click. Longer than an action takes, so that this ends without an answer.
const BEGINS_WITHIN: Duration = Duration::from_secs(3);
const GETS_FOCUS_WITHIN: Duration = Duration::from_millis(200);
/// A look that waits longer for its turn goes beside the others.
const TURN_WITHIN_MS: u32 = 2_000;

/// All calls of this only read what came with the look, or ask one element to do something.
macro_rules! element {
    ($call:expr) => {
        // SAFETY: calls an object that lives as long as `self`, with values that it copies.
        unsafe { $call }
    };
}

const PROPERTIES: &[UIA_PROPERTY_ID] = &[
    UIA_AriaRolePropertyId,
    UIA_AutomationIdPropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_ClassNamePropertyId,
    UIA_ControlTypePropertyId,
    UIA_HelpTextPropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_NamePropertyId,
    UIA_NativeWindowHandlePropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_ScrollHorizontallyScrollablePropertyId,
    UIA_ScrollVerticallyScrollablePropertyId,
    UIA_WindowIsModalPropertyId,
    UIA_IsTextPatternAvailablePropertyId,
];

static BEFORE: LazyLock<Before> = LazyLock::new(|| {
    let all = automation().unwrap();
    let request = element!(all.all_but_focus.Clone()).unwrap();
    for property in PROPERTIES_BEFORE { element!(request.AddProperty(*property)).unwrap() }
    Before(request)
});
struct Before(IUIAutomationCacheRequest);
unsafe impl Send for Before {}
unsafe impl Sync for Before {}
const PROPERTIES_BEFORE: &[UIA_PROPERTY_ID] = &[
    UIA_AriaRolePropertyId,
    UIA_AutomationIdPropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_ClassNamePropertyId,
    UIA_ControlTypePropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_HelpTextPropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_NamePropertyId,
    UIA_NativeWindowHandlePropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_ScrollHorizontallyScrollablePropertyId,
    UIA_ScrollVerticallyScrollablePropertyId,
    UIA_WindowIsModalPropertyId,
    UIA_IsRangeValuePatternAvailablePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsTextPatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsValuePatternAvailablePropertyId,
];

/// An element as it was when its window was looked at.
#[derive(Clone)]
pub struct Node(IUIAutomationElement);

// SAFETY: all threads of this process share one apartment, in which every thread may use what another one got.
unsafe impl Send for Node {}
// SAFETY: as above.
unsafe impl Sync for Node {}

struct Automation {
    client: IUIAutomation,
    /// Asks for all there is to know of a window at once.
    everything: IUIAutomationCacheRequest,
    /// The same without what has the focus: Windows Forms takes long to say that of each row of a list.
    all_but_focus: IUIAutomationCacheRequest,
    has_focus: IUIAutomationCondition,
}

// SAFETY: as above.
unsafe impl Send for Automation {}
// SAFETY: as above.
unsafe impl Sync for Automation {}

static AUTOMATION: LazyLock<windows::core::Result<Automation>> = LazyLock::new(|| {
    // SAFETY: the apartment is there since the start, and these calls only make and fill objects of our own.
    unsafe {
        let client: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        // Whatever an element does would bring its window to the front first.
        client.cast::<IUIAutomation2>()?.SetAutoSetFocus(false)?;
        let is_told = client.ControlViewCondition()?;
        let all_but_focus = client.CreateCacheRequest()?;
        all_but_focus.SetTreeScope(TreeScope_Subtree)?;
        all_but_focus.SetTreeFilter(&is_told)?;
        for property in PROPERTIES {
            all_but_focus.AddProperty(*property)?;
        }
        let everything = all_but_focus.Clone()?;
        everything.AddProperty(UIA_HasKeyboardFocusPropertyId)?;
        let has_focus = client.CreatePropertyCondition(UIA_HasKeyboardFocusPropertyId, &true.into())?;
        let has_focus = client.CreateAndCondition(&is_told, &has_focus)?;
        Ok(Automation { client, everything, all_but_focus, has_focus })
    }
});

fn automation() -> Result<&'static Automation> {
    AUTOMATION.as_ref().map_err(|error| PluginError::internal(format!("UI Automation does not start: {error}")))
}

/// What an element says about itself.
#[derive(Default)]
pub struct Known {
    pub kind: i32,
    pub name: String,
    pub value: String,
    pub id: String,
    pub class: String,
    /// Web pages say this.
    pub aria: String,
    pub hint: String,
    pub area: Area,
    /// The window that is this element, if one is.
    pub window: Window,
    pub number: Option<f64>,
    pub is_on: Option<bool>,
    pub is_enabled: bool,
    pub is_offscreen: bool,
    pub is_focused: bool,
    pub is_modal: bool,
    pub is_password: bool,
    pub is_read_only: bool,
    pub is_scrollable: bool,
    pub is_selectable: bool,
    pub is_selected: bool,
    pub has_text: bool,
    pub has_value: bool,
}

/// Tells when an app begins with what a click does.
#[implement(IUIAutomationEventHandler)]
struct Begins(Sender<()>);

impl IUIAutomationEventHandler_Impl for Begins_Impl {
    fn HandleAutomationEvent(&self, _: Ref<IUIAutomationElement>, _: UIA_EVENT_ID) -> windows::core::Result<()> {
        // It may come after nobody waits any more.
        let _ = self.0.send(());
        Ok(())
    }
}

/// The turn of one look among those of all tests on this desktop.
///
/// Windows answers them one at a time in any case, and looks that go on at once hold each other up at every question:
/// each takes several times as long as alone.
struct Turn(HANDLE);

impl Turn {
    fn wait() -> Option<Self> {
        // The number of a handle that stays open.
        static LOOKS: LazyLock<Option<usize>> = LazyLock::new(|| {
            // SAFETY: makes or opens an object by its name.
            let mutex = unsafe { CreateMutexW(None, false, w!("Local\\everytest-desktop-look")) };
            mutex.ok().map(|mutex| mutex.0 as usize)
        });
        let mutex = HANDLE((*LOOKS)? as _);
        // SAFETY: the handle stays open.
        let answer = unsafe { WaitForSingleObject(mutex, TURN_WITHIN_MS) };
        // A test that ended during its look left the turn to the next.
        matches!(answer, WAIT_OBJECT_0 | WAIT_ABANDONED).then(|| Self(mutex))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // SAFETY: it stays with the thread that waited for it.
        let _ = unsafe { ReleaseMutex(self.0) };
    }
}

fn listed(elements: IUIAutomationElementArray) -> Vec<Node> {
    let count = element!(elements.Length()).unwrap_or_default();
    (0..count).filter_map(|at| element!(elements.GetElement(at)).ok().map(Node)).collect()
}

impl Node {
    /// A window with all that is in it. One from Windows Forms does not say what has the focus.
    pub fn of(window: Window) -> Result<Option<Self>> {
        let Automation { client, everything, all_but_focus, .. } = automation()?;
        let asked = if window.is_from_forms() { all_but_focus } else { everything };
        // A busy app would keep the others waiting.
        let _turn = window.answers().then(Turn::wait).flatten();
        // A window can go away at any time.
        Ok(element!(client.ElementFromHandleBuildCache(window.handle(), asked)).ok().map(Self))
    }

    pub fn of_before(window: Window) -> Result<Option<Self>> {
        let _turn = window.answers().then(Turn::wait).flatten();
        Ok(element!(automation()?.client.ElementFromHandleBuildCache(window.handle(), &BEFORE.0)).ok().map(Self))
    }

    pub fn know_before(&self) -> Known {
        let is = |property| self.property::<bool>(property).unwrap_or_default();
        let text = |property| self.property::<BSTR>(property).map(|text| text.to_string()).unwrap_or_default();
        let has_value = is(UIA_IsValuePatternAvailablePropertyId);
        let is_ranged = is(UIA_IsRangeValuePatternAvailablePropertyId);
        let is_toggled = is(UIA_IsTogglePatternAvailablePropertyId);
        Known {
            kind: self.property::<i32>(UIA_ControlTypePropertyId).unwrap_or_default(),
            name: text(UIA_NamePropertyId),
            value: if has_value { text(UIA_ValueValuePropertyId) } else { String::new() },
            id: text(UIA_AutomationIdPropertyId),
            class: text(UIA_ClassNamePropertyId),
            aria: text(UIA_AriaRolePropertyId),
            hint: text(UIA_HelpTextPropertyId),
            area: element!(self.0.CachedBoundingRectangle()).map(|area| area_of(&area)).unwrap_or_default(),
            window: element!(self.0.CachedNativeWindowHandle()).map(Window::from).unwrap_or_default(),
            number: is_ranged.then(|| self.property(UIA_RangeValueValuePropertyId)).flatten(),
            is_on: is_toggled
                .then(|| self.property::<i32>(UIA_ToggleToggleStatePropertyId))
                .flatten()
                .map(|state| state == ToggleState_On.0),
            is_enabled: is(UIA_IsEnabledPropertyId),
            is_offscreen: is(UIA_IsOffscreenPropertyId),
            is_focused: is(UIA_HasKeyboardFocusPropertyId),
            is_modal: is(UIA_WindowIsModalPropertyId),
            is_password: is(UIA_IsPasswordPropertyId),
            is_read_only: has_value && is(UIA_ValueIsReadOnlyPropertyId),
            is_scrollable: is(UIA_ScrollHorizontallyScrollablePropertyId) || is(UIA_ScrollVerticallyScrollablePropertyId),
            is_selectable: is(UIA_IsSelectionItemPatternAvailablePropertyId),
            is_selected: is(UIA_SelectionItemIsSelectedPropertyId),
            has_text: is(UIA_IsTextPatternAvailablePropertyId),
            has_value,
        }
    }

    pub fn is(&self, other: &Self) -> bool {
        automation().is_ok_and(|all| element!(all.client.CompareElements(&self.0, &other.0)).is_ok_and(|is| is.as_bool()))
    }

    pub fn children(&self) -> Vec<Self> {
        element!(self.0.GetCachedChildren()).map(listed).unwrap_or_default()
    }

    /// Itself with all that is in it by now.
    pub fn again(&self) -> Option<Self> {
        let everything = &automation().ok()?.everything;
        element!(self.0.BuildUpdatedCache(everything)).ok().map(Self)
    }

    fn property<T>(&self, property: UIA_PROPERTY_ID) -> Option<T>
    where
        T: for<'a> TryFrom<&'a VARIANT>,
    {
        T::try_from(&element!(self.0.GetCachedPropertyValue(property)).ok()?).ok()
    }

    /// What one of its patterns says, if it has that.
    fn of_pattern<T>(&self, property: UIA_PROPERTY_ID) -> Option<T>
    where
        T: for<'a> TryFrom<&'a VARIANT>,
    {
        T::try_from(&element!(self.0.GetCachedPropertyValueEx(property, true)).ok()?).ok()
    }

    /// All in it, and itself, that say by now that they have the focus.
    pub fn with_focus(&self) -> Vec<Self> {
        let Ok(Automation { has_focus, .. }) = automation() else { return Vec::new() };
        element!(self.0.FindAll(TreeScope_Subtree, has_focus)).map(listed).unwrap_or_default()
    }

    pub fn know(&self) -> Known {
        let is = |property| self.property::<bool>(property).unwrap_or_default();
        let text = |property| self.property::<BSTR>(property).map(|text| text.to_string()).unwrap_or_default();
        let is_read_only = self.of_pattern::<bool>(UIA_ValueIsReadOnlyPropertyId);
        let is_selected = self.of_pattern::<bool>(UIA_SelectionItemIsSelectedPropertyId);
        Known {
            kind: self.property::<i32>(UIA_ControlTypePropertyId).unwrap_or_default(),
            name: text(UIA_NamePropertyId),
            value: if is_read_only.is_some() { text(UIA_ValueValuePropertyId) } else { String::new() },
            id: text(UIA_AutomationIdPropertyId),
            class: text(UIA_ClassNamePropertyId),
            aria: text(UIA_AriaRolePropertyId),
            hint: text(UIA_HelpTextPropertyId),
            area: element!(self.0.CachedBoundingRectangle()).map(|area| area_of(&area)).unwrap_or_default(),
            window: element!(self.0.CachedNativeWindowHandle()).map(Window::from).unwrap_or_default(),
            number: self.of_pattern(UIA_RangeValueValuePropertyId),
            is_on: self.of_pattern::<i32>(UIA_ToggleToggleStatePropertyId).map(|state| state == ToggleState_On.0),
            is_enabled: is(UIA_IsEnabledPropertyId),
            is_offscreen: is(UIA_IsOffscreenPropertyId),
            is_focused: is(UIA_HasKeyboardFocusPropertyId),
            is_modal: is(UIA_WindowIsModalPropertyId),
            is_password: is(UIA_IsPasswordPropertyId),
            is_read_only: is_read_only.unwrap_or_default(),
            is_scrollable: is(UIA_ScrollHorizontallyScrollablePropertyId) || is(UIA_ScrollVerticallyScrollablePropertyId),
            is_selectable: is_selected.is_some(),
            is_selected: is_selected.unwrap_or_default(),
            has_text: is(UIA_IsTextPatternAvailablePropertyId),
            has_value: is_read_only.is_some(),
        }
    }

    // --- what it can do ---

    fn pattern<T: Interface>(&self, pattern: UIA_PATTERN_ID) -> Option<T> {
        element!(self.0.GetCurrentPatternAs(pattern)).ok()
    }

    pub fn invoke(&self) -> bool {
        self.pattern(UIA_InvokePatternId).is_some_and(|this: IUIAutomationInvokePattern| {
            // WPF only puts the click in a queue, where all messages to its windows overtake it.
            let is_queued = element!(self.0.CurrentFrameworkId()).is_ok_and(|framework| framework == "WPF");
            if is_queued { self.begins(|| element!(this.Invoke()).is_ok()) } else { element!(this.Invoke()).is_ok() }
        })
    }

    /// Clicks, and waits until the app says that it begins with it.
    fn begins(&self, click: impl FnOnce() -> bool) -> bool {
        let Ok(Automation { client, .. }) = automation() else { return false };
        let (begins, has_begun) = channel();
        let begins: IUIAutomationEventHandler = Begins(begins).into();
        let (event, nothing) = (UIA_Invoke_InvokedEventId, None::<&IUIAutomationCacheRequest>);
        let is_heard = element!(client.AddAutomationEventHandler(event, &self.0, TreeScope_Element, nothing, &begins)).is_ok();
        let is_done = click();
        if is_heard {
            if is_done {
                let _ = has_begun.recv_timeout(BEGINS_WITHIN);
            }
            // The element may be gone by now.
            let _ = element!(client.RemoveAutomationEventHandler(event, &self.0, &begins));
        }
        is_done
    }

    pub fn toggle(&self) -> bool {
        self.pattern(UIA_TogglePatternId).is_some_and(|this: IUIAutomationTogglePattern| element!(this.Toggle()).is_ok())
    }

    pub fn select(&self) -> bool {
        let pattern = self.pattern(UIA_SelectionItemPatternId);
        pattern.is_some_and(|this: IUIAutomationSelectionItemPattern| element!(this.Select()).is_ok())
    }

    /// Chooses it alone, and keys then go on from it.
    pub fn select_with_focus(&self) -> bool {
        const TAKES_FOCUS_AND_SELECTION: i32 = 3;
        let pattern = self.pattern(UIA_LegacyIAccessiblePatternId);
        pattern
            .is_some_and(|this: IUIAutomationLegacyIAccessiblePattern| element!(this.Select(TAKES_FOCUS_AND_SELECTION)).is_ok())
    }

    pub fn is_selected(&self) -> bool {
        let pattern = self.pattern(UIA_SelectionItemPatternId);
        pattern.is_some_and(|this: IUIAutomationSelectionItemPattern| {
            element!(this.CurrentIsSelected()).is_ok_and(|is_selected| is_selected.as_bool())
        })
    }

    /// Opens or closes it. Answers false for what does not open, such as the last item of a menu.
    pub fn open(&self, is_open: bool) -> bool {
        let Some(this) = self.pattern::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) else { return false };
        match element!(this.CurrentExpandCollapseState()) {
            Ok(state) if state == ExpandCollapseState_LeafNode => false,
            _ if is_open => element!(this.Expand()).is_ok(),
            _ => element!(this.Collapse()).is_ok(),
        }
    }

    pub fn is_open(&self) -> bool {
        let pattern = self.pattern(UIA_ExpandCollapsePatternId);
        let state = |this: IUIAutomationExpandCollapsePattern| element!(this.CurrentExpandCollapseState());
        pattern.is_some_and(|this| state(this).is_ok_and(|state| state == ExpandCollapseState_Expanded))
    }

    pub fn set_text(&self, text: &str) -> bool {
        let pattern = self.pattern(UIA_ValuePatternId);
        pattern.is_some_and(|this: IUIAutomationValuePattern| element!(this.SetValue(&BSTR::from(text))).is_ok())
    }

    /// Its value by now.
    pub fn current_value(&self) -> Option<String> {
        let this: IUIAutomationValuePattern = self.pattern(UIA_ValuePatternId)?;
        element!(this.CurrentValue()).ok().map(|value| value.to_string())
    }

    pub fn set_number(&self, number: f64) -> bool {
        let pattern = self.pattern(UIA_RangeValuePatternId);
        pattern.is_some_and(|this: IUIAutomationRangeValuePattern| element!(this.SetValue(number)).is_ok())
    }

    pub fn show(&self) -> bool {
        let pattern = self.pattern(UIA_ScrollItemPatternId);
        pattern.is_some_and(|this: IUIAutomationScrollItemPattern| element!(this.ScrollIntoView()).is_ok())
    }

    /// Moves what is in it by so many pixels, as far as it goes. Answers false where it does not move.
    pub fn scroll(&self, across: f64, down: f64) -> bool {
        const STAYS: f64 = UIA_ScrollPatternNoScroll;
        let Some(this) = self.pattern::<IUIAutomationScrollPattern>(UIA_ScrollPatternId) else { return false };
        let area = element!(self.0.CurrentBoundingRectangle()).map(|area| area_of(&area)).unwrap_or_default();
        // A view that shows a quarter of it all is a quarter as high.
        let goal = |distance: f64, size: f64, place: f64, view: f64| {
            let hidden = size * (100.0 / view - 1.0);
            let goal = (place + distance / hidden * 100.0).clamp(0.0, 100.0);
            if distance == 0.0 || place < 0.0 || hidden <= 0.0 || goal.is_nan() || goal == place { STAYS } else { goal }
        };
        let (Ok(from_left), Ok(from_top), Ok(width), Ok(height)) = (
            element!(this.CurrentHorizontalScrollPercent()),
            element!(this.CurrentVerticalScrollPercent()),
            element!(this.CurrentHorizontalViewSize()),
            element!(this.CurrentVerticalViewSize()),
        ) else {
            return false;
        };
        let across = goal(across, area.right - area.left, from_left, width);
        let down = goal(down, area.bottom - area.top, from_top, height);
        (across != STAYS || down != STAYS) && element!(this.SetScrollPercent(across, down)).is_ok()
    }

    pub fn take_focus(&self) -> bool {
        const TAKES_FOCUS: i32 = 1;
        // The common way first waits for the window to be in front, which it never is.
        let pattern = self.pattern(UIA_LegacyIAccessiblePatternId);
        let asked = pattern.is_some_and(|this: IUIAutomationLegacyIAccessiblePattern| element!(this.Select(TAKES_FOCUS)).is_ok());
        (asked && self.gets_focus()) || (element!(self.0.SetFocus()).is_ok() && self.has_focus())
    }

    /// A page gives the focus in a process of its own, a moment later.
    pub fn gets_focus(&self) -> bool {
        let end = Instant::now() + GETS_FOCUS_WITHIN;
        while !self.has_focus() {
            if Instant::now() >= end {
                return false;
            }
            thread::sleep(Duration::from_millis(1));
        }
        true
    }

    pub fn can_take_focus(&self) -> bool {
        element!(self.0.CurrentIsKeyboardFocusable()).is_ok_and(|can| can.as_bool())
    }

    pub fn has_focus(&self) -> bool {
        element!(self.0.CurrentHasKeyboardFocus()).is_ok_and(|has| has.as_bool())
    }

    pub fn show_menu(&self) -> bool {
        let this = self.0.cast::<IUIAutomationElement3>();
        this.is_ok_and(|this| element!(this.ShowContextMenu()).is_ok())
    }

    // --- text ---

    fn whole_text(&self) -> Option<IUIAutomationTextRange> {
        let this: IUIAutomationTextPattern = self.pattern(UIA_TextPatternId)?;
        element!(this.DocumentRange()).ok()
    }

    /// All that is written in it.
    pub fn text(&self) -> Option<String> {
        element!(self.whole_text()?.GetText(LONGEST_TEXT)).ok().map(|text| text.to_string())
    }

    pub fn select_all(&self) -> bool {
        self.whole_text().is_some_and(|text| element!(text.Select()).is_ok())
    }

    pub fn selected_text(&self) -> Option<String> {
        let this: IUIAutomationTextPattern = self.pattern(UIA_TextPatternId)?;
        let ranges = element!(this.GetSelection()).ok()?;
        let count = element!(ranges.Length()).ok()?;
        let texts =
            (0..count).filter_map(|at| element!(ranges.GetElement(at).and_then(|range| range.GetText(LONGEST_TEXT))).ok());
        Some(texts.map(|text| text.to_string()).collect())
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    #[test]
    fn looks_take_turns() {
        let first = Turn::wait().unwrap();
        let (sender, second) = channel();
        thread::spawn(move || sender.send(Turn::wait().is_some()));
        assert!(second.recv_timeout(Duration::from_millis(200)).is_err());
        drop(first);
        assert_eq!(second.recv_timeout(Duration::from_secs(1)), Ok(true));
    }
}

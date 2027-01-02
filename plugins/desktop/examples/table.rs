//! Trial: where the time of one look at a table goes. table.exe ROUNDS PROGRAM TAB [ROW]

use std::{env, mem::size_of, process::Command, thread, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::{CloseHandle, FILETIME, HWND, LPARAM, POINT, WPARAM},
        Graphics::Gdi::ScreenToClient,
        System::{Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage}, Threading::{GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION}},
        UI::{Accessibility::*, WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SendMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP}},
    },
    core::{BOOL, BSTR, Interface},
};

const ALL: &[(&str, UIA_PROPERTY_ID)] = &[
    ("AriaRole", UIA_AriaRolePropertyId), ("AutomationId", UIA_AutomationIdPropertyId), ("Rectangle", UIA_BoundingRectanglePropertyId),
    ("ClassName", UIA_ClassNamePropertyId), ("ControlType", UIA_ControlTypePropertyId), ("HasFocus", UIA_HasKeyboardFocusPropertyId),
    ("HelpText", UIA_HelpTextPropertyId), ("IsEnabled", UIA_IsEnabledPropertyId), ("IsOffscreen", UIA_IsOffscreenPropertyId),
    ("IsPassword", UIA_IsPasswordPropertyId), ("Name", UIA_NamePropertyId), ("Handle", UIA_NativeWindowHandlePropertyId),
    ("Value", UIA_ValueValuePropertyId), ("ValueReadOnly", UIA_ValueIsReadOnlyPropertyId), ("RangeValue", UIA_RangeValueValuePropertyId),
    ("ToggleState", UIA_ToggleToggleStatePropertyId), ("IsSelected", UIA_SelectionItemIsSelectedPropertyId),
    ("ScrollH", UIA_ScrollHorizontallyScrollablePropertyId), ("ScrollV", UIA_ScrollVerticallyScrollablePropertyId),
    ("IsModal", UIA_WindowIsModalPropertyId), ("HasRange", UIA_IsRangeValuePatternAvailablePropertyId),
    ("HasSelectionItem", UIA_IsSelectionItemPatternAvailablePropertyId), ("HasText", UIA_IsTextPatternAvailablePropertyId),
    ("HasToggle", UIA_IsTogglePatternAvailablePropertyId), ("HasValue", UIA_IsValuePatternAvailablePropertyId),
];

unsafe extern "system" fn find(window: HWND, found: LPARAM) -> BOOL {
    let found = unsafe { &mut *(found.0 as *mut (u32, Vec<HWND>)) };
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    if process == found.0 && unsafe { IsWindowVisible(window) }.as_bool() { found.1.push(window) }
    true.into()
}

fn count(element: &IUIAutomationElement) -> usize {
    let Ok(children) = (unsafe { element.GetCachedChildren() }) else { return 1 };
    let length = unsafe { children.Length() }.unwrap_or_default();
    1 + (0..length).filter_map(|at| unsafe { children.GetElement(at) }.ok()).map(|child| count(&child)).sum::<usize>()
}

fn processor(process: windows::Win32::Foundation::HANDLE) -> f64 {
    let mut times = [FILETIME::default(); 4];
    let [a, b, kernel, user] = &mut times;
    let _ = unsafe { GetProcessTimes(process, a, b, kernel, user) };
    [kernel, user].map(|time| f64::from(time.dwHighDateTime) * 4_294_967_296.0 + f64::from(time.dwLowDateTime)).iter().sum::<f64>() / 10_000.0
}

fn main() {
    let _ = size_of::<HWND>();
    let given: Vec<String> = env::args().collect();
    let rounds: usize = given[1].parse().unwrap();
    let mut app = Command::new(&given[2]).spawn().unwrap();
    let mut found = (app.id(), Vec::<HWND>::new());
    let began = Instant::now();
    while found.1.is_empty() && began.elapsed() < Duration::from_secs(30) {
        thread::sleep(Duration::from_millis(100));
        let _ = unsafe { EnumWindows(Some(find), LPARAM(&raw mut found as isize)) };
    }
    thread::sleep(Duration::from_secs(3));
    let window = found.1[0];
    unsafe { CoIncrementMTAUsage() }.unwrap();
    let client: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.unwrap();
    unsafe { client.cast::<IUIAutomation2>().unwrap().SetAutoSetFocus(false) }.unwrap();
    let root = unsafe { client.ElementFromHandle(window) }.unwrap();
    let named = |name: &str| unsafe { root.FindFirst(TreeScope_Descendants, &client.CreatePropertyCondition(UIA_NamePropertyId, &BSTR::from(name).into()).unwrap()) }.unwrap();
    let select = |element: &IUIAutomationElement, how: i32| unsafe { element.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId).unwrap().Select(how) };
    let area = unsafe { named(&given[3]).CurrentBoundingRectangle() }.unwrap();
    let tabs = unsafe { root.FindFirst(TreeScope_Descendants, &client.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_TabControlTypeId.0.into()).unwrap()).unwrap().CurrentNativeWindowHandle() }.unwrap();
    let mut point = POINT { x: (area.left + area.right) / 2, y: (area.top + area.bottom) / 2 };
    assert!(unsafe { ScreenToClient(tabs, &raw mut point) }.as_bool());
    let place = LPARAM(((point.y << 16) | point.x) as isize);
    for message in [WM_LBUTTONDOWN, WM_LBUTTONUP] { unsafe { PostMessageW(Some(tabs), message, WPARAM(0), place) }.unwrap() }
    thread::sleep(Duration::from_secs(1));
    let rows = unsafe { root.FindAll(TreeScope_Descendants, &client.CreateTrueCondition().unwrap()).unwrap().Length() }.unwrap();
    assert!(rows > 300, "the table is not open: {rows} elements");
    if let Some(row) = given.get(4) { println!("row: {:?}", select(&named(row), 3)); thread::sleep(Duration::from_secs(1)) }
    let request = |properties: &[UIA_PROPERTY_ID], scope: TreeScope, control: bool, bare: bool| unsafe {
        let request = client.CreateCacheRequest().unwrap();
        request.SetTreeScope(scope).unwrap();
        let filter = if control { client.ControlViewCondition() } else { client.RawViewCondition() };
        request.SetTreeFilter(&filter.unwrap()).unwrap();
        for property in properties { request.AddProperty(*property).unwrap() }
        if bare { request.SetAutomationElementMode(AutomationElementMode_None).unwrap() }
        request
    };
    let every: Vec<_> = ALL.iter().map(|(_, property)| *property).collect();
    let without = |names: &[&str]| -> Vec<_> { ALL.iter().filter(|(name, _)| !names.contains(name)).map(|(_, property)| *property).collect() };
    let mut asked = vec![
        ("FULL".to_owned(), request(&every, TreeScope_Subtree, true, false)),
        ("full, once more".to_owned(), request(&every, TreeScope_Subtree, true, false)),
        ("nothing".to_owned(), request(&[], TreeScope_Subtree, true, false)),
        ("nothing, raw view".to_owned(), request(&[], TreeScope_Subtree, false, false)),
        ("full, raw view".to_owned(), request(&every, TreeScope_Subtree, false, false)),
        ("full, no references".to_owned(), request(&every, TreeScope_Subtree, true, true)),
        ("full, window alone".to_owned(), request(&every, TreeScope_Element, true, false)),
        ("without what patterns say".to_owned(), request(&without(&["Value", "ValueReadOnly", "RangeValue", "ToggleState", "IsSelected", "ScrollH", "ScrollV", "IsModal"]), TreeScope_Subtree, true, false)),
        ("without which patterns there are".to_owned(), request(&without(&["HasRange", "HasSelectionItem", "HasText", "HasToggle", "HasValue"]), TreeScope_Subtree, true, false)),
        ("without both".to_owned(), request(&every[..12], TreeScope_Subtree, true, false)),
    ];
    for (name, property) in ALL { asked.push((format!("without {name}"), request(&every.iter().copied().filter(|one| one != property).collect::<Vec<_>>(), TreeScope_Subtree, true, false))) }
    for (name, property) in ALL { asked.push((format!("only {name}"), request(&[*property], TreeScope_Subtree, true, false))) }
    let theirs = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, app.id()) }.unwrap();
    let ours = unsafe { GetCurrentProcess() };
    let mut took = vec![Vec::new(); asked.len()];
    let mut nodes = vec![0; asked.len()];
    let first = Instant::now();
    let _ = unsafe { client.ElementFromHandleBuildCache(window, &asked[0].1) };
    println!("== {} : first look {:.1} ms", given[2..].join(" "), first.elapsed().as_secs_f64() * 1e3);
    for round in 0..rounds {
        for step in 0..asked.len() {
            let at = (step + round * 7) % asked.len();
            let (app_before, our_before, began) = (processor(theirs), processor(ours), Instant::now());
            let answer = unsafe { client.ElementFromHandleBuildCache(window, &asked[at].1) };
            let whole = began.elapsed().as_secs_f64() * 1e3;
            took[at].push((whole, processor(theirs) - app_before, processor(ours) - our_before));
            nodes[at] = answer.map(|root| count(&root)).unwrap_or_default();
        }
    }
    for (at, (name, _)) in asked.iter().enumerate() {
        let part = |which: fn(&(f64, f64, f64)) -> f64| { let mut all: Vec<f64> = took[at].iter().map(which).collect(); all.sort_by(f64::total_cmp); all };
        let whole = part(|one| one.0);
        let mean = |all: Vec<f64>| all.iter().sum::<f64>() / all.len() as f64;
        println!("{name:34} {:3} nodes  median {:7.1}  least {:7.1}  most {:7.1} ms | processor app {:6.1}  ours {:5.1}", nodes[at], whole[whole.len() / 2], whole[0], whole[whole.len() - 1], mean(part(|one| one.1)), mean(part(|one| one.2)));
    }
    let list = unsafe { root.FindFirst(TreeScope_Descendants, &client.CreatePropertyCondition(UIA_ClassNamePropertyId, &BSTR::from("WindowsForms10.SysListView32.app.0.141b42a_r6_ad1").into()).unwrap()) };
    let list = list.or_else(|_| unsafe { root.FindFirst(TreeScope_Descendants, &client.CreatePropertyCondition(UIA_AutomationIdPropertyId, &BSTR::from("tools").into()).unwrap()) });
    if let Ok(list) = list {
        let has_focus = unsafe { client.CreatePropertyCondition(UIA_HasKeyboardFocusPropertyId, &true.into()) }.unwrap();
        let handle = unsafe { list.CurrentNativeWindowHandle() }.unwrap();
        let only_focus = request(&[UIA_HasKeyboardFocusPropertyId, UIA_NamePropertyId], TreeScope_Subtree, true, false);
        for _ in 0..5 {
            let began = Instant::now();
            let found = unsafe { list.FindAll(TreeScope_Subtree, &has_focus) }.unwrap();
            let all: Vec<_> = (0..unsafe { found.Length() }.unwrap()).map(|at| unsafe { let one = found.GetElement(at).unwrap(); (one.CurrentName().unwrap().to_string(), one.CurrentControlType().unwrap().0) }).collect();
            let found_in = began.elapsed().as_secs_f64() * 1e3;
            let began = Instant::now();
            let _ = unsafe { list.BuildUpdatedCache(&only_focus) };
            let list_alone = began.elapsed().as_secs_f64() * 1e3;
            let began = Instant::now();
            const LVM_GETNEXTITEM: u32 = 0x100C;
            let row = unsafe { SendMessageW(handle, LVM_GETNEXTITEM, Some(WPARAM(usize::MAX)), Some(LPARAM(1))) }.0;
            println!("focus: all with it {found_in:.1} ms {all:?} | focus of the list alone {list_alone:.1} ms | asked the list {:.2} ms: row {row}", began.elapsed().as_secs_f64() * 1e3);
        }
    }
    let _ = unsafe { CloseHandle(theirs) };
    let _ = app.kill();
    std::process::exit(0);
}

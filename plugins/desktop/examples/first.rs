//! Trial: what the first look at an app that just started costs. first.exe ROUNDS PROGRAM [ARGUMENTS...]

use std::{env, mem::size_of, process::Command, thread, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::{CloseHandle, FILETIME, HWND, LPARAM},
        System::{Diagnostics::ToolHelp::*, Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage}, Threading::{GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION}},
        UI::{Accessibility::*, WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible}},
    },
    core::BOOL,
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


fn modules(process: u32) -> Vec<String> {
    let mut found = Vec::new();
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, process) else { return found };
        let mut one = MODULEENTRY32W { dwSize: size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
        let mut is_there = Module32FirstW(all, &mut one).is_ok();
        while is_there {
            found.push(String::from_utf16_lossy(&one.szModule).trim_end_matches('\0').to_owned());
            is_there = Module32NextW(all, &mut one).is_ok();
        }
        let _ = CloseHandle(all);
    }
    found
}

fn main() {
    let given: Vec<String> = env::args().collect();
    let rounds: usize = given[1].parse().unwrap();
    unsafe { CoIncrementMTAUsage() }.unwrap();
    let began = Instant::now();
    let client: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let root = unsafe { client.GetRootElement() }.unwrap();
    let _ = unsafe { root.CurrentName() };
    println!("== {} : our own start {:.1} ms", given[2..].join(" "), began.elapsed().as_secs_f64() * 1e3);
    let request = |properties: &[UIA_PROPERTY_ID], scope: TreeScope| unsafe {
        let request = client.CreateCacheRequest().unwrap();
        request.SetTreeScope(scope).unwrap();
        request.SetTreeFilter(&client.ControlViewCondition().unwrap()).unwrap();
        for property in properties { request.AddProperty(*property).unwrap() }
        request
    };
    let every: Vec<_> = ALL.iter().map(|(_, property)| *property).collect();
    let full = request(&every, TreeScope_Subtree);
    let ways = [
        ("full, at once", 0, vec![&full, &full, &full, &full]),
        ("full, after 2 s", 2000, vec![&full, &full, &full, &full]),
        ("window without properties, nothing, full", 0, vec![&request(&[], TreeScope_Element), &request(&[], TreeScope_Subtree), &full, &full]),
        ("window full, all basic, full", 0, vec![&request(&every, TreeScope_Element), &request(&every[..12], TreeScope_Subtree), &full, &full]),
    ].map(|(name, wait, steps)| (name, wait, steps.into_iter().cloned().collect::<Vec<_>>()));
    let ours = unsafe { GetCurrentProcess() };
    let mut took = vec![vec![Vec::new(); 4]; ways.len()];
    for round in 0..rounds {
        for step in 0..ways.len() {
            let at = (step + round) % ways.len();
            let (_, wait, steps) = &ways[at];
            let mut app = Command::new(&given[2]).args(&given[3..]).spawn().unwrap();
            let mut found = (app.id(), Vec::<HWND>::new());
            while found.1.is_empty() {
                thread::sleep(Duration::from_millis(5));
                let _ = unsafe { EnumWindows(Some(find), LPARAM(&raw mut found as isize)) };
            }
            thread::sleep(Duration::from_millis(*wait));
            let theirs = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, app.id()) }.unwrap();
            let before = if round == 0 { modules(app.id()) } else { Vec::new() };
            for (which, request) in steps.iter().enumerate() {
                let (app_before, our_before, began) = (processor(theirs), processor(ours), Instant::now());
                let answer = unsafe { client.ElementFromHandleBuildCache(found.1[0], request) };
                let whole = began.elapsed().as_secs_f64() * 1e3;
                took[at][which].push((whole, processor(theirs) - app_before, processor(ours) - our_before, answer.map(|root| count(&root)).unwrap_or_default()));
                if round == 0 && which == 0 {
                    let new: Vec<_> = modules(app.id()).into_iter().filter(|name| !before.contains(name)).collect();
                    println!("{}: loaded by the first look: {}", ways[at].0, new.join(" "));
                }
            }
            let _ = unsafe { CloseHandle(theirs) };
            let _ = app.kill();
            let _ = app.wait();
        }
    }
    for (at, (name, ..)) in ways.iter().enumerate() {
        for (which, all) in took[at].iter().enumerate() {
            let mut whole: Vec<f64> = all.iter().map(|one| one.0).collect();
            whole.sort_by(f64::total_cmp);
            let mean = |part: fn(&(f64, f64, f64, usize)) -> f64| all.iter().map(part).sum::<f64>() / all.len() as f64;
            println!("{name:42} look {} {:4} nodes  median {:7.1}  least {:7.1}  most {:7.1} ms | processor app {:6.1}  ours {:5.1}", which + 1, all[0].3, whole[whole.len() / 2], whole[0], whole[whole.len() - 1], mean(|one| one.1), mean(|one| one.2));
        }
    }
    std::process::exit(0);
}

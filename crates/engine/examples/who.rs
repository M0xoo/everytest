//! Trial only: names the processes that have a folder open, also as the one they are in.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::{ffi::c_void, fs::OpenOptions, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}};
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            System::{
                Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
                Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
            },
        },
    };
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationFile(file: *mut c_void, status: *mut [usize; 2], out: *mut c_void, size: u32, class: i32) -> i32;
    }
    let path = std::env::args().nth(1).unwrap();
    let folder = match OpenOptions::new().access_mode(0x80).share_mode(7).custom_flags(0x0200_0000).open(&path) {
        Ok(folder) => folder,
        Err(error) => return println!("cannot open it: {error}"),
    };
    let mut list = vec![0usize; 1024];
    let status = unsafe {
        NtQueryInformationFile(folder.as_raw_handle(), &mut [0; 2], list.as_mut_ptr().cast(), 8192, 47)
    };
    let count = list[0] as u32 as usize;
    println!("asked: {status:#x}, {count} processes, we are {}", std::process::id());
    let mut all = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap();
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &raw mut entry);
        while more.is_ok() {
            let name = String::from_utf16_lossy(&entry.szExeFile);
            all.push((entry.th32ProcessID, entry.th32ParentProcessID, name.trim_end_matches('\0').to_owned()));
            more = Process32NextW(snapshot, &raw mut entry);
        }
        let _ = CloseHandle(snapshot);
    }
    let name = |id: u32| all.iter().find(|one| one.0 == id).map_or("no longer listed".to_owned(), |one| one.2.clone());
    for id in &list[1..=count.min(1000)] {
        let id = *id as u32;
        let parent = all.iter().find(|one| one.0 == id).map_or(0, |one| one.1);
        let mut code = 0;
        let ended = unsafe {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id)
                .and_then(|process| GetExitCodeProcess(process, &raw mut code))
                .map_or_else(|error| error.to_string(), |()| if code == 259 { "runs".to_owned() } else { format!("ended with {code}") })
        };
        println!("{id} {}, {ended}, started by {parent} {}", name(id), name(parent));
    }
}

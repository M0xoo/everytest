//! Stands in for the browser's program on Windows, and passes on what the tool and `relay.mjs serve` say to each other.
//! A tool may end its browser and all that this started at once, so what is still to be written down is not started here.
use std::env;
use std::fs::File;
use std::io::{self, Write};
use std::net::{Shutdown, TcpStream};
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::process::{Command, exit};
use std::ptr;
use std::thread;

#[repr(C)]
struct StartupInfo {
    size: u32,
    texts: [*mut u16; 3],
    numbers: [u32; 8],
    show: u16,
    length: u16,
    files: *const u8,
    standard: [RawHandle; 3],
}

unsafe extern "system" {
    fn GetStartupInfoW(info: *mut StartupInfo);
}

/// The files 3 and 4, as the C runtime hands them on: how many there are, a byte about each, then their handles.
fn inherited() -> [usize; 2] {
    // SAFETY: zeros are valid for every field, and Windows fills all of them.
    let info = unsafe {
        let mut info: StartupInfo = std::mem::zeroed();
        GetStartupInfoW(&raw mut info);
        info
    };
    assert!(!info.files.is_null(), "no files were handed on");
    // SAFETY: the runtime of the program that started us laid this out, in the length it says.
    unsafe {
        let count = ptr::read_unaligned(info.files.cast::<u32>()) as usize;
        assert!(count > 4, "files 3 and 4 were not handed on");
        let handles = info.files.add(4 + count).cast::<usize>();
        [3, 4].map(|file| ptr::read_unaligned(handles.add(file)))
    }
}

fn main() -> io::Result<()> {
    let real = env::current_exe()?.with_extension("real.exe");
    let mut args: Vec<_> = env::args().skip(1).collect();
    if !args.iter().any(|arg| arg.starts_with("--remote-debugging-")) {
        exit(Command::new(real).args(args).status()?.code().unwrap_or(1));
    }
    const PIPES: &str = "--remote-debugging-io-pipes=";
    let pipes = args.iter().position(|arg| arg.starts_with(PIPES)).map(|at| args.remove(at));
    let ends = match pipes {
        Some(pipes) => {
            args.insert(0, "--remote-debugging-pipe".into());
            let (reads, writes) = pipes[PIPES.len()..].split_once(',').expect("two handles");
            [reads, writes].map(|end| end.parse().expect("a handle"))
        }
        None => inherited(),
    };
    // SAFETY: these are ours alone, open, and used nowhere else.
    let [mut from_tool, mut to_tool] = ends.map(|end: usize| unsafe { File::from_raw_handle(end as RawHandle) });

    let mut recorder = TcpStream::connect(("127.0.0.1", 4412))?;
    recorder.set_nodelay(true)?;
    let folder = env::var("TIME_FOLDER").expect("TIME_FOLDER");
    let first = [folder, real.to_string_lossy().into_owned()].into_iter().chain(args);
    recorder.write_all((first.collect::<Vec<_>>().join("\n") + "\0").as_bytes())?;

    let mut to_recorder = recorder.try_clone()?;
    thread::spawn(move || {
        let _ = io::copy(&mut from_tool, &mut to_recorder);
        let _ = to_recorder.shutdown(Shutdown::Write);
    });
    let _ = io::copy(&mut recorder, &mut to_tool);
    Ok(())
}

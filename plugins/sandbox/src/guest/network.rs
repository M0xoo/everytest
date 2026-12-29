//! The machine has no network card. All addresses are its own, a small program in the kernel hands us the connections that
//! nobody here listens for, and each is passed on to the computer the machine runs on, which may refuse it.

use std::{
    io::{self, Read, Write},
    mem::{offset_of, size_of},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
    sync::Arc,
    thread,
};

use super::{Host, check};

/// Where the computer listens for what the machine wants to reach.
const OUTSIDE: u32 = 6000;
/// The most a piece has, see `network.rs` of the plugin.
const MOST: usize = u16::MAX as usize;

pub fn start() -> io::Result<()> {
    own_all_addresses()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    take_all(&listener)?;
    let names = Arc::new(UdpSocket::bind((Ipv4Addr::LOCALHOST, 53))?);
    thread::spawn(move || {
        let mut question = [0; 4096];
        while let Ok((count, from)) = names.recv_from(&mut question) {
            let (names, question) = (names.clone(), question[..count].to_vec());
            thread::spawn(move || {
                if let Ok(answer) = look_up(&question) {
                    let _ = names.send_to(&answer, from);
                }
            });
        }
    });
    thread::spawn(move || {
        loop {
            // Out of files, for example: whoever connects next may have more luck.
            let Ok((visitor, _)) = listener.accept() else { continue };
            thread::spawn(move || pass_on(visitor));
        }
    });
    Ok(())
}

fn look_up(question: &[u8]) -> io::Result<Vec<u8>> {
    let mut host = Host::connect(OUTSIDE)?;
    host.write_all(b"names\n")?;
    send_piece(&mut host, question)?;
    next_piece(&mut host)
}

fn pass_on(mut visitor: TcpStream) -> io::Result<()> {
    let SocketAddr::V4(wanted) = visitor.local_addr()? else { return Ok(()) };
    let mut answer = [0];
    let host = Host::connect(OUTSIDE).and_then(|mut host| {
        host.write_all(format!("{} {}\n", wanted.ip(), wanted.port()).as_bytes())?;
        host.read_exact(&mut answer)?;
        Ok(host)
    });
    let Some(mut host) = host.ok().filter(|_| answer == *b"y") else {
        return reset(&visitor);
    };
    let (mut from_visitor, mut to_host) = (visitor.try_clone()?, host.try_clone()?);
    thread::spawn(move || {
        let mut buffer = vec![0; MOST];
        loop {
            let count = from_visitor.read(&mut buffer).unwrap_or_default();
            if send_piece(&mut to_host, &buffer[..count]).is_err() || count == 0 {
                break;
            }
        }
    });
    loop {
        match next_piece(&mut host) {
            Ok(piece) if piece.is_empty() => return visitor.shutdown(Shutdown::Write),
            Ok(piece) => {
                if visitor.write_all(&piece).is_err() {
                    return host.close();
                }
            }
            Err(_) => return reset(&visitor),
        }
    }
}

/// Ends a connection as a computer does on which nobody listens.
fn reset(visitor: &TcpStream) -> io::Result<()> {
    let at_once = libc::linger { l_onoff: 1, l_linger: 0 };
    let size = size_of::<libc::linger>() as libc::socklen_t;
    // SAFETY: the option takes a `linger`, which lives until the call returns.
    let set =
        unsafe { libc::setsockopt(visitor.as_raw_fd(), libc::SOL_SOCKET, libc::SO_LINGER, (&raw const at_once).cast(), size) };
    check(set).map(drop)
}

fn next_piece(host: &mut Host) -> io::Result<Vec<u8>> {
    let mut size = [0; 2];
    host.read_exact(&mut size)?;
    let mut piece = vec![0; u16::from_be_bytes(size) as usize];
    host.read_exact(&mut piece)?;
    Ok(piece)
}

fn send_piece(host: &mut Host, piece: &[u8]) -> io::Result<()> {
    host.write_all(&[&(piece.len() as u16).to_be_bytes(), piece].concat())
}

/// `ip link set lo up; ip route add local default dev lo`, which not every system has.
fn own_all_addresses() -> io::Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // SAFETY: all zeros are a valid `ifreq`.
    let mut card: libc::ifreq = unsafe { std::mem::zeroed() };
    card.ifr_name[..2].copy_from_slice(&[b'l' as libc::c_char, b'o' as libc::c_char]);
    card.ifr_ifru.ifru_flags = libc::IFF_UP as libc::c_short;
    // SAFETY: the request takes an `ifreq`, which lives until the call returns.
    check(unsafe { libc::ioctl(socket.as_raw_fd(), libc::SIOCSIFFLAGS as _, &raw const card) })?;

    let mut request = Vec::new();
    let flags = libc::NLM_F_REQUEST | libc::NLM_F_CREATE | libc::NLM_F_ACK;
    request.extend(36u32.to_ne_bytes());
    request.extend(libc::RTM_NEWROUTE.to_ne_bytes());
    request.extend((flags as u16).to_ne_bytes());
    request.extend([0; 8]);
    let (family, table) = (libc::AF_INET as u8, libc::RT_TABLE_LOCAL);
    request.extend([family, 0, 0, 0, table, libc::RTPROT_BOOT, libc::RT_SCOPE_HOST, libc::RTN_LOCAL, 0, 0, 0, 0]);
    request.extend(8u16.to_ne_bytes());
    request.extend(libc::RTA_OIF.to_ne_bytes());
    // `lo` is always the first.
    request.extend(1u32.to_ne_bytes());
    // SAFETY: opens a socket; what it answers is checked before it is owned.
    let route = unsafe { OwnedFd::from_raw_fd(check(libc::socket(libc::AF_NETLINK, libc::SOCK_RAW, libc::NETLINK_ROUTE))?) };
    // SAFETY: the kernel reads as many bytes as the request has.
    check(unsafe { libc::send(route.as_raw_fd(), request.as_ptr().cast(), request.len(), 0) } as libc::c_int)?;
    let mut answer = [0; 512];
    // SAFETY: the kernel writes no more than there is room for.
    check(unsafe { libc::recv(route.as_raw_fd(), answer.as_mut_ptr().cast(), answer.len(), 0) } as libc::c_int)?;
    match i32::from_ne_bytes(answer[16..20].try_into().unwrap()) {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(-code)),
    }
}

#[repr(C)]
struct Instruction {
    code: u8,
    registers: u8,
    offset: i16,
    value: i32,
}

/// What the kernel tells about a connection it looks a listener for, up to what we read.
#[repr(C)]
struct Lookup {
    socket: u64,
    family: u32,
    protocol: u32,
    remote_address: u32,
    remote_address_6: [u32; 4],
    remote_port: u32,
    local_address: u32,
}

fn instruction(code: u32, to: u8, from: u8, offset: usize, value: i32) -> Instruction {
    Instruction { code: code as u8, registers: to | from << 4, offset: offset as i16, value }
}

/// Makes the kernel give `listener` every connection to an address that is not 127.x.x.x.
fn take_all(listener: &TcpListener) -> io::Result<()> {
    // From linux/bpf.h, which `libc` does not have.
    const MAP_CREATE: u32 = 0;
    const MAP_UPDATE: u32 = 2;
    const PROGRAM_LOAD: u32 = 5;
    const LINK_CREATE: u32 = 28;
    const SOCKET_MAP: u32 = 15;
    const SOCKET_LOOKUP: u32 = 30;
    const ATTACH_LOOKUP: u32 = 36;
    const MAP_LOOKUP: i32 = 1;
    const RELEASE: i32 = 86;
    const ASSIGN: i32 = 124;
    const LOAD: u32 = 0x61;
    const STORE: u32 = 0x62;
    const LOAD_MAP: u32 = 0x18;
    const COPY: u32 = 0xBF;
    const SET: u32 = 0xB7;
    const ADD: u32 = 0x07;
    const AND: u32 = 0x57;
    const IF_NOT: u32 = 0x55;
    const IF: u32 = 0x15;
    const CALL: u32 = 0x85;
    const EXIT: u32 = 0x95;

    let map = bpf(MAP_CREATE, &[SOCKET_MAP, 4, 8, 1])?;
    let (key, value) = (0u32, listener.as_raw_fd() as u64);
    let put = [map.as_raw_fd() as u64, &raw const key as u64, &raw const value as u64, 0];
    bpf_call(MAP_UPDATE, &put)?;

    let protocol = offset_of!(Lookup, protocol);
    let address = offset_of!(Lookup, local_address);
    let program = [
        instruction(COPY, 6, 1, 0, 0),
        // Only TCP, and not what is meant for this machine.
        instruction(LOAD, 2, 6, protocol, 0),
        instruction(IF_NOT, 2, 0, 17, libc::IPPROTO_TCP),
        instruction(LOAD, 2, 6, address, 0),
        instruction(AND, 2, 0, 0, 0xFF),
        instruction(IF, 2, 0, 14, 127),
        // The only socket of the map.
        Instruction { offset: -4, ..instruction(STORE, 10, 0, 0, 0) },
        instruction(LOAD_MAP, 1, 1, 0, map.as_raw_fd()),
        instruction(0, 0, 0, 0, 0),
        instruction(COPY, 2, 10, 0, 0),
        instruction(ADD, 2, 0, 0, -4),
        instruction(CALL, 0, 0, 0, MAP_LOOKUP),
        instruction(IF, 0, 0, 7, 0),
        instruction(COPY, 7, 0, 0, 0),
        instruction(COPY, 1, 6, 0, 0),
        instruction(COPY, 2, 7, 0, 0),
        instruction(SET, 3, 0, 0, 0),
        instruction(CALL, 0, 0, 0, ASSIGN),
        instruction(COPY, 1, 7, 0, 0),
        instruction(CALL, 0, 0, 0, RELEASE),
        instruction(SET, 0, 0, 0, 1),
        instruction(EXIT, 0, 0, 0, 0),
    ];
    // SAFETY: opens a file of the kernel for reading.
    let place = unsafe { OwnedFd::from_raw_fd(check(libc::open(c"/proc/self/ns/net".as_ptr(), libc::O_RDONLY))?) };
    let mut load = [0u32; 32];
    load[..2].copy_from_slice(&[SOCKET_LOOKUP, program.len() as u32]);
    let halves = |pointer: u64| [pointer as u32, (pointer >> 32) as u32];
    load[2..4].copy_from_slice(&halves(program.as_ptr() as u64));
    load[4..6].copy_from_slice(&halves(c"Dual BSD/GPL".as_ptr() as u64));
    // `expected_attach_type` is at byte 68.
    load[17] = ATTACH_LOOKUP;
    let program = bpf(PROGRAM_LOAD, &load)?;
    let link = bpf(LINK_CREATE, &[program.as_raw_fd() as u32, place.as_raw_fd() as u32, ATTACH_LOOKUP, 0])?;
    // For as long as the machine runs.
    std::mem::forget(link);
    Ok(())
}

fn bpf<T>(what: u32, how: &[T]) -> io::Result<OwnedFd> {
    // SAFETY: these calls answer a new file, which nobody else owns.
    bpf_call(what, how).map(|file| unsafe { OwnedFd::from_raw_fd(file) })
}

fn bpf_call<T>(what: u32, how: &[T]) -> io::Result<RawFd> {
    // The kernel wants the pointers in it to be aligned, and all it does not know to be zero.
    let mut request = [0u64; 18];
    let size = size_of_val(how);
    assert!(size <= size_of_val(&request));
    // SAFETY: both are plain numbers, and there is room for all.
    unsafe { std::ptr::copy_nonoverlapping(how.as_ptr().cast::<u8>(), request.as_mut_ptr().cast(), size) };
    // SAFETY: the kernel reads as many bytes as it is told, and what the pointers in it point to lives until the call returns.
    check(unsafe { libc::syscall(libc::SYS_bpf, what, request.as_ptr(), size_of_val(&request)) } as libc::c_int)
}

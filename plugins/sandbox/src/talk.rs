//! What the computer and the machine say to each other. A connection cannot be closed in one direction only, so data goes in
//! pieces, each after its length in two bytes.

use std::io;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Where the machine listens for what to do.
pub const DOOR: u32 = 5000;
/// Where the computer listens for what the machine wants to reach.
pub const OUTSIDE: u32 = 6000;
/// The most a piece has.
pub const MOST: usize = u16::MAX as usize;

// How the first piece to the machine begins. The time follows, in nanoseconds and 8 bytes. For `RUN` it ends with a line for
// the shell, and further pieces are its input, of which an empty one is the end.
pub const RUN: u8 = b'r';
pub const FREEZE: u8 = b'f';
/// Reads its files, so that they are in its memory.
pub const READ_ALL: u8 = b'a';

// How each piece from the machine begins.
pub const OUTPUT: u8 = b'o';
pub const SAID: u8 = b's';
/// Followed by what it ended with, in 4 bytes.
pub const ENDED: u8 = b'e';

// What the kernel is told for the first process.
pub const MAKE_DISK: &str = "everytest.make-disk";
/// What the first process prints once the disk is made.
pub const DISK_MADE: &str = "the disk is made";
pub const PROCESSES: &str = "everytest.processes=";
pub const LAYERS: &str = "everytest.layers=";

/// What a program ended with, if this piece says so.
pub fn ended(piece: &[u8]) -> Option<i32> {
    let code = piece.strip_prefix(&[ENDED])?;
    Some(code.try_into().map_or(1, i32::from_le_bytes))
}

pub async fn next_piece(from: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    let mut piece = vec![0; from.read_u16().await? as usize];
    from.read_exact(&mut piece).await?;
    Ok(piece)
}

pub async fn send_piece(to: &mut (impl AsyncWrite + Unpin), piece: &[u8]) -> io::Result<()> {
    to.write_u16(piece.len() as u16).await?;
    to.write_all(piece).await?;
    to.flush().await
}

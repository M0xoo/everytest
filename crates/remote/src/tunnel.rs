//! Connections to ports of one computer that go through the connection to another.

use std::{
    collections::HashMap,
    fs,
    future::ready,
    io::{self, ErrorKind},
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::Path,
    process,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};

use everytest_engine::{Error, Result, connect};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional_with_sizes},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, mpsc},
    task::{AbortHandle, JoinSet},
    time::{Instant, sleep, timeout},
};

/// How much of a connection may be on its way, so that one that nobody reads does not hold up the others.
const WINDOW: usize = 1 << 20;
const PIECE: usize = 64 * 1024;
/// How many connections there may be at once.
const MOST: usize = 1000;
/// How long it may take to find out whether both sides have the same ports.
const SOON: Duration = Duration::from_secs(1);
/// How long an agent whose connection was lost may take to let go of the ports.
const LETTING_GO: Duration = Duration::from_secs(5);
/// How often an agent looks whether another one took over.
const LOOK: Duration = Duration::from_millis(200);

/// What both sides say about one connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Piece {
    Began {
        stream: u64,
        port: u16,
    },
    /// So many bytes follow. None at all is the end of what this side says.
    Said {
        stream: u64,
        bytes: usize,
    },
    /// So many bytes arrived where they belong.
    Heard {
        stream: u64,
        bytes: usize,
    },
    Broke {
        stream: u64,
    },
}

pub type Pieces = mpsc::Sender<(Piece, Vec<u8>)>;

struct Way {
    say: mpsc::UnboundedSender<Vec<u8>>,
    /// How many bytes have come that are not where they belong yet.
    waiting: Arc<AtomicUsize>,
    room: Arc<Semaphore>,
    task: AbortHandle,
}

pub struct Tunnel {
    ways: Arc<Mutex<HashMap<u64, Way>>>,
    /// Where the other side may connect to, by the port it says.
    places: HashMap<u16, String>,
    pieces: Pieces,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.ways.lock().unwrap().values().for_each(|way| way.task.abort());
    }
}

impl Tunnel {
    pub fn new(places: HashMap<u16, String>, pieces: Pieces) -> Self {
        Self { ways: Arc::default(), places, pieces }
    }

    /// Does what the other side says. It never waits, as whatever else arrives would wait too.
    pub fn take(&self, piece: Piece, bytes: Vec<u8>) {
        match piece {
            Piece::Began { stream, port } => {
                let has_room = self.ways.lock().unwrap().len() < MOST;
                let place = self.places.get(&port).filter(|_| has_room).cloned();
                self.begin(stream, None, async move { connect(&place?).await });
            }
            Piece::Said { stream, .. } => {
                let mut ways = self.ways.lock().unwrap();
                let Some(way) = ways.get(&stream) else { return };
                // Nobody knows who the other side is, and it could fill the memory.
                if way.waiting.fetch_add(bytes.len(), Ordering::Relaxed) + bytes.len() > WINDOW {
                    way.task.abort();
                    ways.remove(&stream);
                } else {
                    let _ = way.say.send(bytes);
                }
            }
            Piece::Heard { stream, bytes } => {
                if let Some(way) = self.ways.lock().unwrap().get(&stream) {
                    way.room.add_permits(bytes.min(WINDOW.saturating_sub(way.room.available_permits())));
                }
            }
            Piece::Broke { stream } => {
                if let Some(way) = self.ways.lock().unwrap().remove(&stream) {
                    way.task.abort();
                }
            }
        }
    }

    fn begin(&self, stream: u64, first: Option<Piece>, socket: impl Future<Output = Option<TcpStream>> + Send + 'static) {
        let (say, said) = mpsc::unbounded_channel();
        let room = Arc::new(Semaphore::new(WINDOW));
        let waiting = Arc::new(AtomicUsize::new(0));
        let its_waiting = Arc::clone(&waiting);
        let (ways, pieces, its_room) = (Arc::clone(&self.ways), self.pieces.clone(), Arc::clone(&room));
        // The task ends with the same lock, so it is not gone before it is known.
        let mut all = self.ways.lock().unwrap();
        let task = tokio::spawn(async move {
            if let Some(first) = first {
                let _ = pieces.send((first, Vec::new())).await;
            }
            let passed = match socket.await {
                Some(socket) => pass(stream, socket, said, &its_waiting, &its_room, &pieces).await,
                None => Err(ErrorKind::ConnectionRefused.into()),
            };
            ways.lock().unwrap().remove(&stream);
            if passed.is_err() {
                let _ = pieces.send((Piece::Broke { stream }, Vec::new())).await;
            }
        });
        all.insert(stream, Way { say, waiting, room, task: task.abort_handle() });
    }
}

/// Passes on what both ends say until both have said all.
async fn pass(
    stream: u64,
    socket: TcpStream,
    mut said: mpsc::UnboundedReceiver<Vec<u8>>,
    waiting: &AtomicUsize,
    room: &Semaphore,
    pieces: &Pieces,
) -> io::Result<()> {
    socket.set_nodelay(true)?;
    let (mut reader, mut writer) = socket.into_split();
    let gone = |_| io::Error::from(ErrorKind::BrokenPipe);
    let away = async {
        loop {
            let most = room.available_permits().clamp(1, PIECE);
            let mut permit = room.acquire_many(most as u32).await.map_err(io::Error::other)?;
            let mut bytes = vec![0; most];
            let count = reader.read(&mut bytes).await?;
            bytes.truncate(count);
            permit.split(count).into_iter().for_each(|used| used.forget());
            drop(permit);
            pieces.send((Piece::Said { stream, bytes: count }, bytes)).await.map_err(gone)?;
            if count == 0 {
                return Ok::<_, io::Error>(());
            }
        }
    };
    let home = async {
        while let Some(bytes) = said.recv().await.filter(|bytes| !bytes.is_empty()) {
            writer.write_all(&bytes).await?;
            waiting.fetch_sub(bytes.len(), Ordering::Relaxed);
            pieces.send((Piece::Heard { stream, bytes: bytes.len() }, Vec::new())).await.map_err(gone)?;
        }
        writer.shutdown().await
    };
    tokio::try_join!(away, home).map(|_| ())
}

/// Says `word` to whoever connects to the port that it answers.
pub async fn sign(word: String) -> io::Result<(u16, AbortHandle)> {
    let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = door.local_addr()?.port();
    let saying = tokio::spawn(async move {
        while let Ok((mut socket, _)) = door.accept().await {
            let _ = timeout(SOON, socket.write_all(word.as_bytes())).await;
        }
    });
    Ok((port, saying.abort_handle()))
}

/// Whether that port says `word`, so that this computer has the ports of whoever asked for it.
pub async fn is_signed(port: u16, word: &str) -> bool {
    let reading = async {
        let mut said = Vec::new();
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?.take(word.len() as u64).read_to_end(&mut said).await?;
        Ok::<_, io::Error>(said == word.as_bytes())
    };
    matches!(timeout(SOON, reading).await, Ok(Ok(true)))
}

/// Open ports that lead to another computer.
pub struct Doors {
    pub tunnel: Arc<Tunnel>,
    task: AbortHandle,
}

impl Drop for Doors {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Doors {
    /// Opens `ports` for programs of this computer. The agent of a connection that was lost may still have them: `mark` says to it
    /// that this one is next. Those in `near` lead to their place there, if it answers. Answers also which of them `localhost` may
    /// not lead to.
    pub async fn open(ports: &[u16], mut near: HashMap<u16, String>, mark: &Path, pieces: Pieces) -> Result<(Self, Vec<u16>)> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let name = format!("{} {now:?}", process::id());
        fs::write(mark, &name).map_err(|source| Error::Io { context: format!("cannot write {}", mark.display()), source })?;
        let mut doors = Vec::new();
        let mut unsure = Vec::new();
        for &port in ports {
            let door = listen(Ipv4Addr::LOCALHOST.into(), port, LETTING_GO).await.map_err(|error| {
                Error::Setup(format!(
                    "port {port} cannot be opened there for the app or service on your computer: {error}. Stop what uses it there, or give \
                     it another port"
                ))
            })?;
            doors.push((port, door));
            // An agent lets go of both at once.
            match listen(Ipv6Addr::LOCALHOST.into(), port, LETTING_GO / 5).await {
                Ok(door) => doors.push((port, door)),
                Err(error) if error.kind() == ErrorKind::AddrInUse => unsure.push(port),
                // Not every machine has such addresses.
                Err(_) => {}
            }
        }
        for port in ports {
            if let Some(place) = near.get(port)
                && connect(place).await.is_none()
            {
                near.remove(port);
            }
        }
        let tunnel = Arc::new(Tunnel::new(HashMap::new(), pieces));
        let next = Arc::new(AtomicU64::new(0));
        let mut open = JoinSet::new();
        for (port, door) in doors {
            let (tunnel, next, near) = (Arc::clone(&tunnel), Arc::clone(&next), near.get(&port).cloned());
            open.spawn(async move {
                let mut straight = JoinSet::new();
                loop {
                    while straight.try_join_next().is_some() {}
                    match door.accept().await {
                        Ok((socket, _)) if near.is_some() && straight.len() < MOST => {
                            straight.spawn(lead(socket, near.clone()));
                        }
                        Ok((socket, _)) => {
                            let stream = next.fetch_add(1, Ordering::Relaxed);
                            tunnel.begin(stream, Some(Piece::Began { stream, port }), ready(Some(socket)));
                        }
                        // As when too many files are open.
                        Err(_) => sleep(Duration::from_millis(50)).await,
                    }
                }
            });
        }
        let mark = mark.to_owned();
        let task = tokio::spawn(async move {
            let _open = open;
            while fs::read_to_string(&mark).is_ok_and(|now| now == name) {
                sleep(LOOK).await;
            }
        });
        Ok((Self { tunnel, task: task.abort_handle() }, unsure))
    }
}

/// Leads a connection to another place that this computer reaches.
async fn lead(mut socket: TcpStream, place: Option<String>) -> io::Result<()> {
    let mut there = connect(&place.unwrap_or_default()).await.ok_or(ErrorKind::ConnectionRefused)?;
    socket.set_nodelay(true)?;
    there.set_nodelay(true)?;
    copy_bidirectional_with_sizes(&mut socket, &mut there, PIECE, PIECE).await.map(|_| ())
}

async fn listen(ip: IpAddr, port: u16, patience: Duration) -> io::Result<TcpListener> {
    let deadline = Instant::now() + patience;
    loop {
        match TcpListener::bind((ip, port)).await {
            Err(error) if error.kind() == ErrorKind::AddrInUse && Instant::now() < deadline => sleep(LOOK / 4).await,
            outcome => return outcome,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::env;

    use tokio::time::timeout;

    use super::*;

    /// A tunnel from a free port to what listens at `place`.
    async fn tunnel(place: String, mark: &Path) -> (Doors, u16) {
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let (away, mut leaves) = mpsc::channel(16);
        let (back, mut arrives) = mpsc::channel(16);
        let (doors, _) = Doors::open(&[free], HashMap::new(), mark, away).await.unwrap();
        let here = Tunnel::new(HashMap::from([(free, place)]), back);
        let there = Arc::clone(&doors.tunnel);
        tokio::spawn(async move {
            while let Some((piece, bytes)) = leaves.recv().await {
                here.take(piece, bytes);
            }
        });
        tokio::spawn(async move {
            while let Some((piece, bytes)) = arrives.recv().await {
                there.take(piece, bytes);
            }
        });
        (doors, free)
    }

    fn mark(name: &str) -> std::path::PathBuf {
        env::temp_dir().join(format!("everytest-doors-{name}-{}", process::id()))
    }

    #[tokio::test]
    async fn one_that_nobody_reads_does_not_hold_up_the_others() {
        let app = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let place = app.local_addr().unwrap().to_string();
        // It sends back all it gets, and ends when the other side has said all.
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = app.accept().await {
                tokio::spawn(async move {
                    let (mut reader, mut writer) = socket.split();
                    let _ = tokio::io::copy(&mut reader, &mut writer).await;
                });
            }
        });
        let mark = mark("busy");
        let (_doors, port) = tunnel(place, &mark).await;
        let all: Vec<u8> = (0..20_000_000_u32).map(|at| (at % 251) as u8).collect();
        let (mut slow, mut slow_writer) = TcpStream::connect(("127.0.0.1", port)).await.unwrap().into_split();
        let sent = all.clone();
        tokio::spawn(async move {
            slow_writer.write_all(&sent).await.unwrap();
            slow_writer.shutdown().await.unwrap();
        });
        sleep(Duration::from_millis(200)).await;
        let mut quick = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        quick.write_all(b"hello").await.unwrap();
        quick.shutdown().await.unwrap();
        let mut answer = String::new();
        timeout(Duration::from_secs(5), quick.read_to_string(&mut answer)).await.expect("it waits for the other").unwrap();
        assert_eq!(answer, "hello");
        let mut back = Vec::new();
        timeout(Duration::from_secs(20), slow.read_to_end(&mut back)).await.unwrap().unwrap();
        assert!(back == all, "{} bytes came back", back.len());
        fs::remove_file(mark).unwrap();
    }

    #[tokio::test]
    async fn has_only_so_much_on_its_way() {
        let app = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (back, mut arrives) = mpsc::channel(16);
        let here = Tunnel::new(HashMap::from([(1, app.local_addr().unwrap().to_string())]), back);
        here.take(Piece::Began { stream: 7, port: 1 }, Vec::new());
        let (mut socket, _) = app.accept().await.unwrap();
        tokio::spawn(async move { socket.write_all(&vec![0; 3 * WINDOW]).await });
        for room in [WINDOW, 1000] {
            let mut said = 0;
            while let Ok(Some((_, bytes))) = timeout(Duration::from_millis(500), arrives.recv()).await {
                said += bytes.len();
            }
            assert_eq!(said, room);
            here.take(Piece::Heard { stream: 7, bytes: 1000 }, Vec::new());
        }
    }

    #[tokio::test]
    async fn who_sends_more_than_there_is_room_for_is_cut_off() {
        let (back, _arrives) = mpsc::channel(16);
        let here = Tunnel::new(HashMap::new(), back);
        // It never connects, so nothing arrives where it belongs.
        here.begin(7, None, std::future::pending());
        here.take(Piece::Said { stream: 7, bytes: WINDOW }, vec![0; WINDOW]);
        assert!(here.ways.lock().unwrap().contains_key(&7));
        here.take(Piece::Said { stream: 7, bytes: 1 }, vec![0]);
        assert!(here.ways.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn knows_its_own_ports() {
        let (port, saying) = sign("word".to_owned()).await.unwrap();
        assert!(is_signed(port, "word").await && !is_signed(port, "work").await);
        saying.abort();
    }

    #[tokio::test]
    async fn leads_only_where_it_should() {
        let app = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (back, mut arrives) = mpsc::channel(16);
        let here = Tunnel::new(HashMap::from([(1, app.local_addr().unwrap().to_string())]), back);
        here.take(Piece::Began { stream: 7, port: app.local_addr().unwrap().port() }, Vec::new());
        assert_eq!(arrives.recv().await.unwrap().0, Piece::Broke { stream: 7 });
    }

    #[tokio::test]
    async fn leads_to_a_near_place_itself_if_it_answers() {
        let app = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let place = app.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = app.accept().await {
                let _ = socket.write_all(b"near").await;
            }
        });
        let gone = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().to_string();
        let mark = mark("near");
        for (place, is_near) in [(place, true), (gone, false)] {
            let free = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
            let (pieces, mut leaves) = mpsc::channel(16);
            let (_doors, _) = Doors::open(&[free], HashMap::from([(free, place)]), &mark, pieces).await.unwrap();
            let mut socket = TcpStream::connect(("127.0.0.1", free)).await.unwrap();
            if is_near {
                let mut said = String::new();
                socket.read_to_string(&mut said).await.unwrap();
                assert_eq!(said, "near");
                assert!(leaves.try_recv().is_err());
            } else {
                assert_eq!(leaves.recv().await.unwrap().0, Piece::Began { stream: 0, port: free });
            }
        }
        fs::remove_file(mark).unwrap();
    }

    #[tokio::test]
    async fn the_next_agent_gets_the_ports() {
        let mark = mark("next");
        let (_lost, port) = tunnel("127.0.0.1:1".to_owned(), &mark).await;
        let (pieces, _) = mpsc::channel(1);
        assert!(Doors::open(&[port], HashMap::new(), &mark, pieces).await.is_ok());
        fs::remove_file(mark).unwrap();
    }
}

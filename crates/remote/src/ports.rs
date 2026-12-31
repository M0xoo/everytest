//! Lets what runs in a sandbox reach the services beside it, and nothing else of the computer: it finds their ports on its own
//! loopback, and each connection goes through the one to the sandbox.

use std::{
    collections::HashMap,
    io,
    net::Ipv4Addr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, AtomicUsize, Ordering},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, mpsc},
    time::timeout,
};

/// How many bytes of a connection may be on their way in one direction.
const ROOM: usize = 1 << 20;
const PIECE: usize = 64 * 1024;
/// How many connections there may be at once: nobody knows what runs in a sandbox.
const MOST: usize = 1000;
/// How long the other side may take to say whether it has the same loopback.
const SOON: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Passage {
    /// Somebody connected to this port in the sandbox.
    Open { id: u32, port: u16 },
    /// So many bytes follow.
    Data { id: u32, bytes: usize },
    /// So many bytes have arrived where they belong.
    Took { id: u32, bytes: usize },
    /// Nothing more comes from this side.
    End { id: u32 },
}

impl Passage {
    pub fn bytes(&self) -> usize {
        if let Self::Data { bytes, .. } = self { *bytes } else { 0 }
    }
}

/// One side of all connections. `T` is what it says to the other one.
pub struct Passages<T> {
    say: mpsc::Sender<(T, Vec<u8>)>,
    /// The addresses here that the other side may reach, by the ports that it has for them.
    places: Arc<Mutex<HashMap<u16, String>>>,
    open: Arc<Mutex<HashMap<u32, Side>>>,
}

impl<T> Clone for Passages<T> {
    fn clone(&self) -> Self {
        Self { say: self.say.clone(), places: Arc::clone(&self.places), open: Arc::clone(&self.open) }
    }
}

struct Side {
    /// None once the other side has said all.
    arrives: Option<mpsc::UnboundedSender<Vec<u8>>>,
    /// How many bytes have come that are not where they belong yet.
    waiting: Arc<AtomicUsize>,
    room: Arc<Semaphore>,
}

impl<T: From<Passage> + Send + 'static> Passages<T> {
    pub fn new(say: mpsc::Sender<(T, Vec<u8>)>) -> Self {
        Self { say, places: Arc::default(), open: Arc::default() }
    }

    /// Lets the other side reach these ports.
    pub fn allow(&self, places: HashMap<u16, String>) {
        *self.places.lock().unwrap() = places;
    }

    /// Takes connections on these ports, which the other side makes there.
    pub async fn listen(&self, ports: &[u16]) -> io::Result<()> {
        let next = Arc::new(AtomicU32::new(0));
        for &port in ports {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await.map_err(|error| {
                io::Error::new(error.kind(), format!("port {port}, which a service has, is not free in the sandbox: {error}"))
            })?;
            let (all, next) = (self.clone(), Arc::clone(&next));
            tokio::spawn(async move {
                while let Ok((socket, _)) = listener.accept().await {
                    let id = next.fetch_add(1, Ordering::Relaxed);
                    if !all.tell(Passage::Open { id, port }, Vec::new()).await {
                        break;
                    }
                    all.begin(id, async { Ok(socket) });
                }
            });
        }
        Ok(())
    }

    /// Takes what the other side says. It never waits.
    pub fn hear(&self, passage: Passage, bytes: Vec<u8>) {
        match passage {
            Passage::Open { id, port } => {
                let place = self.places.lock().unwrap().get(&port).cloned();
                let has_room = self.open.lock().unwrap().len() < MOST;
                self.begin(id, async move {
                    let place = place.filter(|_| has_room).ok_or(io::ErrorKind::ConnectionRefused)?;
                    TcpStream::connect(place).await
                });
            }
            Passage::Data { id, .. } => {
                let mut open = self.open.lock().unwrap();
                let Some(side) = open.get(&id) else { return };
                let is_too_much = side.waiting.fetch_add(bytes.len(), Ordering::Relaxed) + bytes.len() > ROOM;
                if is_too_much || side.arrives.as_ref().is_none_or(|arrives| arrives.send(bytes).is_err()) {
                    open.remove(&id);
                }
            }
            Passage::Took { id, bytes } => {
                if let Some(side) = self.open.lock().unwrap().get(&id) {
                    side.room.add_permits(bytes.min(ROOM.saturating_sub(side.room.available_permits())));
                }
            }
            Passage::End { id } => {
                if let Some(side) = self.open.lock().unwrap().get_mut(&id) {
                    side.arrives = None;
                }
            }
        }
    }

    async fn tell(&self, passage: Passage, bytes: Vec<u8>) -> bool {
        self.say.send((passage.into(), bytes)).await.is_ok()
    }

    /// Passes on what comes and goes on this socket until both sides have said all.
    fn begin(&self, id: u32, socket: impl Future<Output = io::Result<TcpStream>> + Send + 'static) {
        let (sender, mut arrives) = mpsc::unbounded_channel::<Vec<u8>>();
        let (waiting, room) = (Arc::new(AtomicUsize::new(0)), Arc::new(Semaphore::new(ROOM)));
        let side = Side { arrives: Some(sender), waiting: Arc::clone(&waiting), room: Arc::clone(&room) };
        self.open.lock().unwrap().insert(id, side);
        let all = self.clone();
        tokio::spawn(async move {
            if let Ok(socket) = socket.await {
                let _ = socket.set_nodelay(true);
                let (mut input, mut output) = socket.into_split();
                let leave = async {
                    let mut piece = vec![0; PIECE];
                    while let Ok(count @ 1..) = input.read(&mut piece).await {
                        let Ok(taken) = room.acquire_many(count as u32).await else { break };
                        taken.forget();
                        if !all.tell(Passage::Data { id, bytes: count }, piece[..count].to_vec()).await {
                            break;
                        }
                    }
                    all.tell(Passage::End { id }, Vec::new()).await;
                };
                let arrive = async {
                    let mut is_heard = true;
                    while let Some(bytes) = arrives.recv().await {
                        // The other side goes on, also when nobody listens here any more.
                        is_heard = is_heard && output.write_all(&bytes).await.is_ok();
                        waiting.fetch_sub(bytes.len(), Ordering::Relaxed);
                        all.tell(Passage::Took { id, bytes: bytes.len() }, Vec::new()).await;
                    }
                    let _ = output.shutdown().await;
                };
                tokio::join!(leave, arrive);
            } else {
                all.tell(Passage::End { id }, Vec::new()).await;
            }
            all.open.lock().unwrap().remove(&id);
        });
    }
}

/// Answers whoever connects with `word`, and returns the port.
pub async fn sign(word: String) -> io::Result<(u16, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    let answering = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let _ = timeout(SOON, socket.write_all(word.as_bytes())).await;
        }
    });
    Ok((port, answering))
}

/// Whether `word` is found on that port, so that this is the loopback of whoever put it there.
pub async fn is_signed(port: u16, word: &str) -> bool {
    let reading = async {
        let mut found = Vec::new();
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?.take(word.len() as u64).read_to_end(&mut found).await?;
        Ok::<_, io::Error>(found == word.as_bytes())
    };
    matches!(timeout(SOON, reading).await, Ok(Ok(true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: (Ipv4Addr, u16) = (Ipv4Addr::LOCALHOST, 0);

    fn heard_by(side: Passages<Passage>, mut from: mpsc::Receiver<(Passage, Vec<u8>)>) {
        tokio::spawn(async move {
            while let Some((passage, bytes)) = from.recv().await {
                side.hear(passage, bytes);
            }
        });
    }

    /// Sends this to a service that answers with what it gets, and reads all that comes. Both sides are on one loopback here,
    /// so the sandbox has another port for it.
    async fn answer(sent: &[u8], is_allowed: bool) -> Vec<u8> {
        let service = TcpListener::bind(HERE).await.unwrap();
        let place = service.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = service.accept().await {
                let (mut input, mut output) = socket.split();
                let _ = tokio::io::copy(&mut input, &mut output).await;
            }
        });
        let ((to_computer, from_sandbox), (to_sandbox, from_computer)) = (mpsc::channel(16), mpsc::channel(16));
        let (sandbox, computer) = (Passages::<Passage>::new(to_computer), Passages::<Passage>::new(to_sandbox));
        heard_by(computer.clone(), from_sandbox);
        heard_by(sandbox.clone(), from_computer);
        let port = TcpListener::bind(HERE).await.unwrap().local_addr().unwrap().port();
        sandbox.listen(&[port]).await.unwrap();
        computer.allow(if is_allowed { HashMap::from([(port, place)]) } else { HashMap::new() });

        let (mut input, mut output) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap().into_split();
        let mut came = Vec::new();
        let sending = async {
            let _ = output.write_all(sent).await;
            let _ = output.shutdown().await;
        };
        let (_, read) =
            timeout(Duration::from_secs(20), async { tokio::join!(sending, input.read_to_end(&mut came)) }).await.unwrap();
        assert!(read.is_ok() || !is_allowed);
        came
    }

    #[tokio::test]
    async fn passes_on_more_than_there_is_room_for() {
        let sent: Vec<u8> = (0..5 * ROOM).map(|at| (at % 251) as u8).collect();
        let came = answer(&sent, true).await;
        assert!(came == sent, "{} of {} bytes", came.len(), sent.len());
    }

    #[tokio::test]
    async fn reaches_no_port_that_is_not_allowed() {
        assert_eq!(answer(b"anyone there?", false).await, b"");
    }

    #[tokio::test]
    async fn who_sends_more_than_there_is_room_for_is_cut_off() {
        let (say, _heard) = mpsc::channel(16);
        let computer = Passages::<Passage>::new(say);
        // It never connects, so nothing is taken.
        computer.begin(1, std::future::pending());
        for _ in 0..ROOM / PIECE {
            computer.hear(Passage::Data { id: 1, bytes: PIECE }, vec![0; PIECE]);
        }
        assert!(computer.open.lock().unwrap().contains_key(&1));
        computer.hear(Passage::Data { id: 1, bytes: 1 }, vec![0]);
        assert!(computer.open.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn knows_its_own_loopback() {
        let (port, _signing) = sign("word".to_owned()).await.unwrap();
        assert!(is_signed(port, "word").await && !is_signed(port, "work").await);
    }
}

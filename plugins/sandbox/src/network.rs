//! What a machine may reach. It has no network card: each connection it makes comes here first, with the address it wants,
//! and is made from here or refused.

use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpStream, lookup_host},
    time::timeout,
};

/// How long another computer may take to answer.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long the machine may keep an address that a name had.
const LIFE: u32 = 60;
/// The most a piece has.
const MOST: usize = u16::MAX as usize;
/// The first line of a question for the address of a name.
const NAMES: &str = "names";

#[derive(Debug, PartialEq)]
pub enum Reach {
    /// All of the internet, but no private network.
    Internet,
    /// Only these hosts. `*.example.com` means all below it.
    Hosts(Vec<String>),
}

pub struct Network {
    reach: Reach,
    /// The addresses that were given out, for the hosts that are allowed.
    known: Mutex<HashMap<Ipv4Addr, String>>,
    /// How many bytes may still leave, if there is a limit.
    left: Option<AtomicU64>,
}

impl Reach {
    /// Reads the option `network`: `internet`, `off`, or a list of hosts.
    pub fn read(value: Option<&Value>) -> Result<Self, String> {
        let wrong = || "`network` has to be `internet`, `off`, or a list of hosts such as [registry.npmjs.org]".to_owned();
        match value {
            None => Ok(Self::Internet),
            Some(Value::String(text)) if text == "internet" => Ok(Self::Internet),
            Some(Value::String(text)) if text == "off" => Ok(Self::Hosts(Vec::new())),
            Some(Value::Array(hosts)) => {
                let hosts = hosts.iter().map(|host| host.as_str().filter(|host| is_host(host)).map(str::to_lowercase));
                hosts.collect::<Option<_>>().map(Self::Hosts).ok_or_else(wrong)
            }
            Some(_) => Err(wrong()),
        }
    }

    fn allows(&self, name: &str) -> bool {
        let Self::Hosts(hosts) = self else { return true };
        let name = name.to_lowercase();
        hosts.iter().any(|host| match host.strip_prefix("*.") {
            Some(parent) => name.strip_suffix(parent).is_some_and(|rest| rest.ends_with('.')),
            None => *host == name,
        })
    }
}

fn is_host(text: &str) -> bool {
    let name = text.strip_prefix("*.").unwrap_or(text);
    !name.is_empty() && name.chars().all(|letter| letter.is_ascii_alphanumeric() || "-._".contains(letter))
}

/// Whether an address is one of the internet, and not of this computer, its networks, or a cloud's own services.
fn is_public(address: Ipv4Addr) -> bool {
    let [first, second, third, _] = address.octets();
    let is_special = address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_multicast()
        || address.is_documentation()
        // This network, the network of a provider, IETF, tests of speed, and what is reserved.
        || first == 0
        || (first == 100 && (64..128).contains(&second))
        || (first == 192 && second == 0 && third == 0)
        || (first == 198 && (second == 18 || second == 19))
        || first >= 240
        // Azure's own services, on an address that looks like any other.
        || address == Ipv4Addr::new(168, 63, 129, 16);
    !is_special
}

impl Network {
    pub fn new(reach: Reach, most: Option<u64>) -> Self {
        Self { reach, known: Mutex::default(), left: most.map(AtomicU64::new) }
    }

    /// Serves one connection of the machine: a line with the address and the port it wants, answered with `y` or `n`.
    pub async fn serve(&self, machine: impl AsyncRead + AsyncWrite + Unpin) -> io::Result<()> {
        let mut machine = BufReader::new(machine);
        let mut line = String::new();
        (&mut machine).take(64).read_line(&mut line).await?;
        if line.trim_end() == NAMES {
            let question = next_piece(&mut machine).await?;
            return match self.answer(&question).await {
                Some(answer) => send_piece(&mut machine, &answer).await,
                None => Ok(()),
            };
        }
        let wanted =
            line.trim_end().split_once(' ').and_then(|(address, port)| Some((address.parse().ok()?, port.parse().ok()?)));
        let Some(there) = self.connect(wanted).await else { return machine.write_all(b"n").await };
        machine.write_all(b"y").await?;
        let (mut from_there, mut to_there) = there.into_split();
        let (mut from_machine, mut to_machine) = tokio::io::split(machine);
        let leaves = async {
            loop {
                let piece = next_piece(&mut from_machine).await?;
                if piece.is_empty() {
                    return to_there.shutdown().await;
                }
                self.spend(piece.len() as u64)?;
                to_there.write_all(&piece).await?;
            }
        };
        let arrives = async {
            let mut buffer = vec![0; MOST];
            loop {
                let count = from_there.read(&mut buffer).await?;
                send_piece(&mut to_machine, &buffer[..count]).await?;
                if count == 0 {
                    return Ok(());
                }
            }
        };
        tokio::try_join!(leaves, arrives).map(drop)
    }

    async fn connect(&self, wanted: Option<(Ipv4Addr, u16)>) -> Option<TcpStream> {
        let (address, port) = wanted.filter(|(address, _)| self.is_open(*address))?;
        timeout(PATIENCE, TcpStream::connect(SocketAddr::from((address, port)))).await.ok()?.ok()
    }

    fn is_open(&self, address: Ipv4Addr) -> bool {
        is_public(address) && (self.reach == Reach::Internet || self.known.lock().unwrap().contains_key(&address))
    }

    fn spend(&self, count: u64) -> io::Result<()> {
        let Some(left) = &self.left else { return Ok(()) };
        let spent = left.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(count));
        spent.map(drop).map_err(|_| io::Error::other("no more bytes may leave"))
    }

    /// Answers a question for the address of a name. Names are looked up here, so what this computer knows counts, but an
    /// address that is closed is not given out.
    async fn answer(&self, question: &[u8]) -> Option<Vec<u8>> {
        const ADDRESS: u16 = 1;
        const REFUSED: u8 = 5;
        const UNKNOWN: u8 = 3;
        let (name, kind, end) = asked(question)?;
        if !self.reach.allows(&name) {
            return Some(reply(question, end, REFUSED, &[]));
        }
        if kind != ADDRESS {
            return Some(reply(question, end, 0, &[]));
        }
        let Ok(Ok(found)) = timeout(PATIENCE, lookup_host((name.as_str(), 0))).await else {
            return Some(reply(question, end, UNKNOWN, &[]));
        };
        let mut addresses: Vec<_> = found
            .filter_map(|found| match found.ip() {
                IpAddr::V4(address) if is_public(address) => Some(address),
                _ => None,
            })
            .collect();
        addresses.truncate(16);
        self.known.lock().unwrap().extend(addresses.iter().map(|address| (*address, name.clone())));
        Some(reply(question, end, 0, &addresses))
    }
}

// A connection of the machine cannot be closed in one direction only. So data goes in pieces, each after its length in two
// bytes, and a piece of nothing is the end of that direction.

async fn next_piece(from: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    let mut piece = vec![0; from.read_u16().await? as usize];
    from.read_exact(&mut piece).await?;
    Ok(piece)
}

async fn send_piece(to: &mut (impl AsyncWrite + Unpin), piece: &[u8]) -> io::Result<()> {
    to.write_u16(piece.len() as u16).await?;
    to.write_all(piece).await?;
    to.flush().await
}

/// The name and kind a question of DNS asks for, and where the question ends.
fn asked(question: &[u8]) -> Option<(String, u16, usize)> {
    let mut at = 12;
    let mut labels = Vec::new();
    loop {
        let length = *question.get(at)? as usize;
        at += 1;
        if length == 0 {
            break;
        }
        let label = question.get(at..at + length).filter(|_| length < 64)?;
        labels.push(std::str::from_utf8(label).ok()?);
        at += length;
    }
    let kind = u16::from_be_bytes(question.get(at..at + 2)?.try_into().ok()?);
    let name = labels.join(".");
    (question.len() >= at + 4 && is_host(&name)).then_some((name, kind, at + 4))
}

fn reply(question: &[u8], end: usize, code: u8, addresses: &[Ipv4Addr]) -> Vec<u8> {
    let mut reply = question[..2].to_vec();
    // An answer, as was asked for, from one that looks names up.
    reply.extend([0x80 | (question[2] & 1), 0x80 | code, 0, 1, 0, addresses.len() as u8, 0, 0, 0, 0]);
    reply.extend(&question[12..end]);
    for address in addresses {
        // The name of the question, an address, of the internet.
        reply.extend([0xC0, 12, 0, 1, 0, 1]);
        reply.extend(LIFE.to_be_bytes());
        reply.extend([0, 4]);
        reply.extend(address.octets());
    }
    reply
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;

    fn question(name: &str, kind: u8) -> Vec<u8> {
        let mut question = vec![7, 9, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        for label in name.split('.') {
            question.push(label.len() as u8);
            question.extend(label.bytes());
        }
        question.extend([0, 0, kind, 0, 1]);
        question
    }

    fn names(question: &[u8]) -> Vec<u8> {
        [b"names\n".as_slice(), &(question.len() as u16).to_be_bytes(), question].concat()
    }

    async fn ask(network: &Network, sent: &[u8]) -> Vec<u8> {
        let (mut machine, here) = tokio::io::duplex(4096);
        let talk = async {
            machine.write_all(sent).await.unwrap();
            machine.shutdown().await.unwrap();
            let mut answer = Vec::new();
            machine.read_to_end(&mut answer).await.unwrap();
            answer
        };
        tokio::join!(network.serve(here), talk).1
    }

    #[test]
    fn knows_what_is_public() {
        for closed in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "169.254.170.2",
            "100.100.100.200",
            "168.63.129.16",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.0.192",
        ] {
            assert!(!is_public(closed.parse().unwrap()), "{closed}");
        }
        for open in ["1.1.1.1", "140.82.121.4", "172.32.0.1", "100.128.0.1", "192.0.1.1"] {
            assert!(is_public(open.parse().unwrap()), "{open}");
        }
    }

    #[test]
    fn reads_what_may_be_reached() {
        assert_eq!(Reach::read(None), Ok(Reach::Internet));
        assert_eq!(Reach::read(Some(&json!("off"))), Ok(Reach::Hosts(Vec::new())));
        for wrong in [json!("on"), json!(true), json!(["https://example.com"]), json!([7]), json!([""])] {
            assert!(Reach::read(Some(&wrong)).unwrap_err().contains("registry.npmjs.org"), "{wrong}");
        }
        let some = Reach::read(Some(&json!(["Example.com", "*.example.org"]))).unwrap();
        assert!(some.allows("example.COM") && some.allows("a.b.example.org"));
        assert!(!some.allows("www.example.com") && !some.allows("example.org") && !some.allows("badexample.org"));
    }

    #[tokio::test]
    async fn refuses_this_computer() {
        let decoy = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = decoy.local_addr().unwrap().port();
        let network = Network::new(Reach::Internet, None);
        assert_eq!(ask(&network, format!("127.0.0.1 {port}\n").as_bytes()).await, b"n");
        assert_eq!(ask(&network, b"nonsense\n").await, b"n");
        assert!(timeout(Duration::from_millis(50), decoy.accept()).await.is_err());
    }

    #[tokio::test]
    async fn names_of_this_computer_have_no_address() {
        let network = Network::new(Reach::Internet, None);
        let answer = ask(&network, &names(&question("localhost", 1))).await;
        assert_eq!((&answer[2..4], answer[5] & 15, answer[9]), ([7, 9].as_slice(), 0, 0));
    }

    #[tokio::test]
    async fn a_host_that_is_not_named_is_refused() {
        let network = Network::new(Reach::Hosts(vec!["example.com".into()]), None);
        let answer = ask(&network, &names(&question("example.org", 1))).await;
        assert_eq!(answer[5] & 15, 5);
        assert!(!network.is_open(Ipv4Addr::new(1, 1, 1, 1)));
        network.known.lock().unwrap().insert(Ipv4Addr::new(1, 1, 1, 1), "example.com".into());
        assert!(network.is_open(Ipv4Addr::new(1, 1, 1, 1)));
    }

    #[test]
    fn a_reply_has_the_addresses() {
        let asked_for = question("example.com", 1);
        let (name, kind, end) = asked(&asked_for).unwrap();
        assert_eq!((name.as_str(), kind, end), ("example.com", 1, asked_for.len()));
        let reply = reply(&asked_for, end, 0, &[Ipv4Addr::new(1, 2, 3, 4)]);
        assert_eq!((reply[7], &reply[reply.len() - 4..]), (1, [1, 2, 3, 4].as_slice()));
        assert!(asked(&asked_for[..20]).is_none() && asked(&[]).is_none());
    }

    #[test]
    fn stops_at_the_limit() {
        let network = Network::new(Reach::Internet, Some(10));
        assert!(network.spend(8).is_ok() && network.spend(3).is_err() && network.spend(2).is_ok());
        assert!(network.spend(1).is_err());
    }
}

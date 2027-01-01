//! Which addresses anybody can reach. A server in a cloud stands in a network of its own, and whoever names an address for it to
//! call must not get in there.
//!
//! A name is looked up at each connection, and the connection goes to what was looked at here. So it does not help to let a name
//! lead somewhere else later.

use std::{
    io,
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::{Host, Url};

pub const NOT_PUBLIC: &str = "this address is in a private network, which this server calls nobody in";

pub fn is_public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            let is_special = matches!(
                (a, b, c),
                (0 | 10 | 127 | 224.., ..)
                    | (100, 64..=127, _)
                    | (169, 254, _)
                    | (172, 16..=31, _)
                    | (192, 168, _)
                    | (192, 0, 0 | 2)
                    | (192, 88, 99)
                    | (198, 18 | 19, _)
                    | (198, 51, 100)
                    | (203, 0, 113)
            );
            !is_special
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            // What is handed out, without what is for examples and what leads on to an IPv4 address inside of it.
            (0x2000..0x4000).contains(&a) && !(a == 0x2001 && (b < 0x200 || b == 0xdb8)) && a != 0x2002 && a != 0x3fff
        }
    }
}

/// Whether the address itself says that it is not public. What a name leads to only [`Public`] knows.
pub fn is_inside(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => !is_public(ip.into()),
        Some(Host::Ipv6(ip)) => !is_public(ip.into()),
        Some(Host::Domain(_)) => false,
        None => true,
    }
}

/// Looks up names, and refuses those that lead into a private network.
pub struct Public<L>(pub Arc<L>);

pub async fn look_up(name: String) -> io::Result<Vec<IpAddr>> {
    Ok(tokio::net::lookup_host((name, 0)).await?.map(|found| found.ip()).collect())
}

impl<L, F> Resolve for Public<L>
where
    L: Fn(String) -> F + Send + Sync + 'static,
    F: Future<Output = io::Result<Vec<IpAddr>>> + Send,
{
    fn resolve(&self, name: Name) -> Resolving {
        let look_up = Arc::clone(&self.0);
        Box::pin(async move {
            let found = look_up(name.as_str().to_owned()).await?;
            if !found.iter().all(|ip| is_public(*ip)) {
                return Err(NOT_PUBLIC.into());
            }
            Ok(Box::new(found.into_iter().map(|ip| SocketAddr::new(ip, 0))) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn only_what_anybody_reaches_is_public() {
        for ip in ["1.1.1.1", "100.63.0.1", "172.32.0.1", "192.167.1.1", "223.255.255.1", "2606:4700::1111", "2a00:1450::1"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        let inside = [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "127.9.9.9",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "192.0.0.1",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::7f00:1",
            "64:ff9b::a00:1",
            "fc00::1",
            "fd00:ec2::254",
            "fe80::1",
            "ff02::1",
            "2002:7f00:1::",
            "2001::1",
            "2001:db8::1",
        ];
        for ip in inside {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn an_address_that_is_written_in_another_way_is_the_same() {
        let written =
            ["https://127.1/", "https://2130706433/", "https://0x7f.0.0.1/", "https://[::1]/", "https://[::ffff:10.0.0.1]/"];
        for url in written {
            assert!(is_inside(&url.parse().unwrap()), "{url}");
        }
        assert!(!is_inside(&"https://acme.com/".parse().unwrap()));
    }

    #[tokio::test]
    async fn a_name_that_changes_is_looked_at_each_time() {
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&asked);
        let changing = move |_| {
            let ip = if counted.fetch_add(1, Ordering::Relaxed) == 0 { [1, 1, 1, 1] } else { [10, 0, 0, 1] };
            async move { Ok(vec![ip.into()]) }
        };
        let public = Public(Arc::new(changing));
        let mut found = public.resolve("acme.com".parse().unwrap()).await.ok().unwrap();
        assert_eq!(found.next().unwrap().ip().to_string(), "1.1.1.1");
        assert_eq!(public.resolve("acme.com".parse().unwrap()).await.err().unwrap().to_string(), NOT_PUBLIC);
        assert_eq!(asked.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn one_private_address_among_others_is_enough() {
        let both = |_| async { Ok(vec![[1, 1, 1, 1].into(), [127, 0, 0, 1].into()]) };
        assert!(Public(Arc::new(both)).resolve("acme.com".parse().unwrap()).await.is_err());
    }
}

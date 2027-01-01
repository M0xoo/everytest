//! What a computer says that cannot run machines yet.

use crate::options::Options;

pub type Pipe = tokio::io::DuplexStream;
pub struct Running(pub Pipe);
pub enum Machine {}

pub fn check() -> Result<(), String> {
    Err(format!("there are no machines on {} yet, only on Linux", std::env::consts::OS))
}

pub fn find_kept(_: &str) -> Result<(), String> {
    check()
}

impl Machine {
    pub async fn open(_: Options, _: crate::network::OnLimit, _: &(dyn Fn(String) + Sync)) -> Result<Self, String> {
        check().map(|()| unreachable!())
    }

    pub async fn run(&self, _: &str) -> Result<Running, String> {
        match *self {}
    }

    pub async fn keep(self, _: &str) -> Result<(), String> {
        match self {}
    }
}

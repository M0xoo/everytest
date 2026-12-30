//! `everytest appium`: the server for tests that were written for Appium.

use std::{
    io,
    net::{IpAddr, Ipv4Addr},
};

use clap::Args;
use everytest_engine::{Error, Result};
use everytest_webdriver::{Options, Server};
use tokio::{process, signal};

#[derive(Args)]
pub struct AppiumArgs {
    /// Where to listen; only this computer can reach it by default
    #[arg(long, default_value_t = IpAddr::V4(Ipv4Addr::LOCALHOST))]
    address: IpAddr,
    #[arg(short, long, default_value_t = 4723)]
    port: u16,
    /// How many emulators may run, for as many sessions at once
    #[arg(long, default_value_t = 1)]
    devices: usize,
    /// Taken so that Appium's command can stay as it is: there is no log to choose
    #[arg(long, hide = true)]
    log_level: Option<String>,
    /// Run this once the server is there, and stop with it: `everytest appium -- npm run e2e`
    #[arg(last = true)]
    command: Vec<String>,
}

pub async fn serve(args: AppiumArgs) -> Result<bool> {
    let context = format!("cannot answer on port {}", args.port);
    run(args).await.map_err(|source| Error::Io { context, source })
}

async fn run(args: AppiumArgs) -> io::Result<bool> {
    let AppiumArgs { address, port, devices, command, .. } = args;
    let server = Server::bind(Options { address, port, devices }).await?;
    println!("  Appium's clients are answered on http://{}", server.address()?);
    let work = async {
        let Some((program, arguments)) = command.split_first() else {
            return signal::ctrl_c().await.map(|()| true);
        };
        let mut running = process::Command::new(program).args(arguments).kill_on_drop(true).spawn()?;
        tokio::select! {
            status = running.wait() => status.map(|status| status.success()),
            _ = signal::ctrl_c() => Ok(false),
        }
    };
    let outcome = tokio::select! {
        served = server.serve() => served.map(|()| true),
        outcome = work => outcome,
    };
    server.stop().await;
    outcome
}

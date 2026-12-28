use std::{collections::HashMap, env, io::IsTerminal, path::PathBuf, process::ExitCode};

use clap::{Args, Parser, Subcommand};
use everytest_engine::{Engine, Filter, Options, Output, Result, Snapshots, for_node, session};
use tokio::sync::mpsc;

/// Tests anything, fast. Runs Playwright suites as they are.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run tests; takes the options of `playwright test`
    #[command(visible_alias = "test")]
    Check(Box<CheckArgs>),
    /// Stop the background sessions that make the next run start faster
    Stop,
    #[command(hide = true)]
    Session,
    /// For the JavaScript runtime: writes a file and what it imports so that Node can read them
    #[command(hide = true)]
    ForNode { file: PathBuf, output: PathBuf },
}

#[derive(Args)]
struct CheckArgs {
    /// Parts of test file paths, optionally with a line: `login.spec.ts:12`
    filters: Vec<String>,
    /// Config file; `playwright.config.*` by default
    #[arg(short, long)]
    config: Option<PathBuf>,
    /// Only run tests whose title matches this regular expression
    #[arg(short, long)]
    grep: Option<String>,
    /// Leave out tests whose title matches this regular expression
    #[arg(long)]
    grep_invert: Option<String>,
    /// Only run these projects and what they depend on
    #[arg(long, num_args = 1..)]
    project: Vec<String>,
    /// How many workers to run at once, or a share of the processors such as `50%`
    #[arg(short = 'j', long)]
    workers: Option<String>,
    /// How often to retry a failed test
    #[arg(long)]
    retries: Option<u32>,
    /// Stop after this many failures
    #[arg(long)]
    max_failures: Option<usize>,
    /// Stop after the first failure
    #[arg(short = 'x', conflicts_with = "max_failures")]
    fail_fast: bool,
    /// Whether every test gets a new browser context. `false` resets one and shares it, which is faster
    #[arg(long, value_name = "true|false", action = clap::ArgAction::Set)]
    isolate: Option<bool>,
    /// Whether a single test that fails waits where it stopped, for the next run to carry on from there.
    /// `auto` does so when it took a second or more to get there
    #[arg(long = "continue", value_name = "WHEN", default_value = "auto")]
    carry_on: CarryOn,
    /// Which snapshots to write; `changed` if nothing is said. Without the flag, missing ones are written and the test fails
    #[arg(short, long, value_name = "WHICH", num_args = 0..=1, default_missing_value = "changed", value_parser = ["all", "changed", "missing", "none"])]
    update_snapshots: Option<String>,
    /// Print the tests without running them
    #[arg(long)]
    list: bool,
    /// Start everything from scratch and leave nothing running; the default when `CI` is set
    #[arg(long)]
    no_session: bool,
    /// Accepted so existing commands keep working; the list reporter is always used
    #[arg(long, hide = true)]
    reporter: Option<String>,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum CarryOn {
    Auto,
    Always,
    Never,
}

impl CarryOn {
    fn keep_after(self) -> Option<u32> {
        match self {
            Self::Auto => Some(1000),
            Self::Always => Some(0),
            Self::Never => None,
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let passed = match Cli::parse().command {
        Command::Check(args) => check(*args).await,
        Command::Stop => {
            println!("  stopped {} sessions", session::stop_all().await);
            Ok(true)
        }
        Command::Session => session::serve(env::current_dir().unwrap_or_default()).await.map(|()| true),
        Command::ForNode { file, output } => for_node::write(&file, &output).map(|()| true),
    };
    match passed {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("  Error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn check(args: CheckArgs) -> Result<bool> {
    if let Some(reporter) = args.reporter.as_ref().filter(|reporter| *reporter != "list") {
        eprintln!("  ! the \"{reporter}\" reporter is not supported yet; using \"list\"");
    }
    let directory = env::current_dir().unwrap_or_default();
    let use_session = !args.no_session && env::var_os("CI").is_none();
    let mut options = options(args);
    if use_session && !options.list {
        // A run that starts there can also leave a failed test there to carry on with.
        session::ensure(&directory).await;
    }
    if use_session && let Some(outcome) = session::run(&directory, &options).await {
        return outcome;
    }
    options.keep_after = None;
    run_here(directory, options).await
}

async fn run_here(directory: PathBuf, options: Options) -> Result<bool> {
    let mut engine = Engine::new(directory)?;
    if !options.list {
        engine.prepare(1)?;
    }
    let (sender, mut output) = mpsc::unbounded_channel::<Output>();
    let printer = tokio::spawn(async move {
        while let Some(output) = output.recv().await {
            output.print();
        }
    });
    let outcome = engine.run(options, sender).await;
    let _ = printer.await;
    outcome
}

fn options(args: CheckArgs) -> Options {
    Options {
        config: args.config,
        filters: args.filters.iter().map(|filter| Filter::from(filter.as_str())).collect(),
        grep: args.grep,
        grep_invert: args.grep_invert,
        projects: args.project,
        workers: args.workers,
        retries: args.retries,
        max_failures: if args.fail_fast { Some(1) } else { args.max_failures },
        list: args.list,
        isolate: args.isolate,
        snapshots: args.update_snapshots.as_deref().and_then(Snapshots::read),
        keep_after: args.carry_on.keep_after(),
        env: text_environment(),
        color: std::io::stdout().is_terminal() && env::var_os("NO_COLOR").is_none(),
    }
}

/// Variables that are not valid text cannot be sent to a worker, and Node could not show them either.
fn text_environment() -> HashMap<String, String> {
    env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?))).collect()
}

mod appium;
mod cypress;
mod flows;
mod mcp;
mod progress;
mod recorder;

use std::{
    collections::{HashMap, HashSet},
    env,
    ffi::OsString,
    fs,
    future::pending,
    hash::{BuildHasher, Hasher, RandomState},
    io::IsTerminal,
    net::SocketAddr,
    path::{Path, PathBuf},
    pin::pin,
    process::ExitCode,
    time::Duration,
};

use clap::{Arg, ArgMatches, Args, CommandFactory, FromArgMatches, Parser, Subcommand, parser::ValueSource};
use everytest_engine::{
    Again, Engine, Error, Filter, KEEP_AFTER, Listed, Options, Output, Result, Shard, for_node,
    plugin::{self, farewell},
    profile::{Profile, Run, compare, trace},
    services, session, show,
};
use everytest_proof::{
    fix::Repairer,
    propose::Publisher,
    prove::{Answer, Asked, TIMES, Wait},
};
use everytest_remote as remote;
use everytest_sandbox as sandbox;
use everytest_server as server;
use flows::FlowArgs;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;

/// Tests web pages, programs, phone and desktop apps, APIs and databases. Runs Playwright test files too.
#[derive(Parser)]
#[command(version = everytest_engine::VERSION)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct ServerArgs {
    /// Its address; can be left out if you use only one
    #[arg(long, value_name = "URL", env = "EVERYTEST_SERVER")]
    server: Option<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Run tests; has 34 of the 40 options of `playwright test` 1.66.1
    #[command(visible_alias = "test")]
    Check(Box<CheckArgs>),
    /// Open the HTML report of the last run, or the one in a folder
    ShowReport {
        report: Option<PathBuf>,
        #[arg(long, hide = true)]
        host: Option<String>,
        #[arg(long, hide = true)]
        port: Option<String>,
    },
    /// Answer tests that were written for Appium, in any language, in its place
    Appium(appium::AppiumArgs),
    /// Let coding agents run tests and try steps, over the Model Context Protocol on stdin and stdout
    Mcp,
    /// Stop the background session that is kept ready for the next run in this folder
    Stop {
        /// Stop those of every folder
        #[arg(long)]
        all: bool,
    },
    /// Show the last run on another machine, and go on with it if it is not over
    Attach {
        /// Where a run is that another computer began, as `check --on` takes it
        #[arg(long, value_name = "NAME", requires = "run")]
        on: Option<String>,
        /// The address of that run, which `everytest machine NAME` shows
        #[arg(value_name = "RUN", requires = "on")]
        run: Option<String>,
    },
    /// See whether tests can run on another machine: how fast it answers, its versions, free disk and who uses it now
    Machine {
        /// What `--on` takes: a name in `machines.yml`, or an address such as `ssh://build-box`
        #[arg(value_name = "NAME")]
        on: String,
    },
    /// Print what became of a run on the server that your team shares, and why, by the address of its page
    Show { address: String },
    /// Check everytest.yml and show what a run would do, without starting anything
    Sandbox,
    /// Sign in to the server that your team shares, in the browser
    Login {
        #[command(flatten)]
        server: ServerArgs,
        /// How to sign in, if the server has several ways, such as `github`
        #[arg(long, value_name = "WAY")]
        with: Option<String>,
        /// The link that `everytest server link` made, for whoever runs the server
        #[arg(long, value_name = "LINK", conflicts_with = "with")]
        link: Option<String>,
    },
    /// Sign out of a server
    Logout {
        #[command(flatten)]
        server: ServerArgs,
    },
    /// Change what the server that your team shares allows
    #[command(subcommand)]
    Cloud(CloudCommand),
    /// Run a server for a team
    #[command(args_conflicts_with_subcommands = true)]
    Server {
        #[command(subcommand)]
        act: Option<ServerCommand>,
        /// What it uses and where it listens
        #[arg(default_value = "server.yml")]
        config: PathBuf,
    },
    /// Write plugins, and see whether they do what they have to
    #[command(subcommand)]
    Plugin(PluginCommand),
    /// Say what the time of the last run went on, without running anything again
    Profile(ProfileArgs),
    /// Say all that is known about a failed test, for whoever repairs it
    Case(CaseArgs),
    /// Say whether repaired tests still prove what they did before; exits with 1 if not, and with 3 if a person has to decide
    Prove(ProveArgs),
    /// Holds the plugins that Studio shows pages of, over stdin and stdout
    #[command(hide = true)]
    Pages,
    /// Does the steps of a test that somebody records in Studio, over stdin and stdout
    #[command(hide = true)]
    Recorder,
    /// Have an agent repair a failed test in a copy of the project, and prove the repair; exits as `prove` does
    Fix(FixArgs),
    #[command(hide = true)]
    Session {
        /// It runs tests for another computer
        #[arg(long)]
        afar: bool,
    },
    /// Runs tests for another computer, over stdin and stdout
    #[command(hide = true)]
    Agent {
        #[arg(default_value = "serve")]
        act: String,
    },
    /// Tells a server about a run for another computer; what it needs comes over stdin
    #[command(hide = true)]
    Tell,
    /// Carries the files of a project between its server and this machine; what it needs comes over stdin
    #[command(hide = true)]
    Pack,
    /// For the JavaScript runtime: writes a file and what it imports so that Node can read them
    #[command(hide = true)]
    ForNode { file: PathBuf, output: PathBuf },
    /// For the JavaScript runtime: TypeScript from stdin as JavaScript
    #[command(hide = true)]
    Untyped { file: PathBuf },
    /// For the JavaScript runtime: writes Cypress's test files as scripts for the browser
    #[command(hide = true)]
    ForCypress { output: PathBuf, files: Vec<PathBuf> },
}

#[derive(Subcommand)]
enum CloudCommand {
    /// Let the CI jobs of a repository send runs, without a key
    Allow {
        /// Such as `acme/shop`
        repository: String,
        /// The account that gets the runs; can be left out if you have only one
        #[arg(long, value_name = "ACCOUNT")]
        to: Option<String>,
        /// Where the repository is, if the server knows several services
        #[arg(long, value_name = "SERVICE")]
        at: Option<String>,
        #[command(flatten)]
        server: ServerArgs,
    },
    /// Take that back: its jobs stop sending at once
    Disallow {
        /// Such as `acme/shop`
        repository: String,
        /// The account that got the runs; can be left out if you have only one
        #[arg(long, value_name = "ACCOUNT")]
        to: Option<String>,
        #[command(flatten)]
        server: ServerArgs,
    },
    /// Show the repositories whose CI jobs can send runs
    Allowed {
        /// The account that gets the runs; can be left out if you have only one
        #[arg(long, value_name = "ACCOUNT")]
        to: Option<String>,
        #[command(flatten)]
        server: ServerArgs,
    },
    /// List the last runs, newest first
    Runs {
        /// An account or one of its projects, such as `acme/shop`; can be left out with a key, or with one account
        of: Option<String>,
        /// How many
        #[arg(long, value_name = "NUMBER", default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: u32,
        #[command(flatten)]
        look: LookArgs,
    },
    /// Show what became of a run, and why its tests failed
    Run {
        /// Its id or the address of its page
        run: String,
        #[command(flatten)]
        look: LookArgs,
    },
    /// Wait until a run is over. Ends with 0 if it passed, 1 if it failed, 3 if it was stopped or did not begin, and 4 if
    /// nobody can tell
    Wait {
        /// Its id or the address of its page
        run: String,
        #[command(flatten)]
        look: LookArgs,
    },
    /// Run the tests of a run again, as they are in this project now
    Again {
        /// Its id or the address of its page
        run: String,
        /// Only those that failed, or did not get their turn
        #[arg(long)]
        failed: bool,
        /// Where to run them, as with `check`
        #[arg(long, value_name = "WHERE")]
        on: Option<String>,
        #[command(flatten)]
        server: ServerArgs,
        /// The same as `check` with that.
        #[arg(skip)]
        check: Option<Box<Command>>,
    },
    /// Stop a run
    Stop {
        /// Its id or the address of its page
        run: String,
        #[command(flatten)]
        look: LookArgs,
    },
}

#[derive(Args)]
struct LookArgs {
    /// Print JSON, as the server has it
    #[arg(long)]
    json: bool,
    #[command(flatten)]
    server: ServerArgs,
}

#[derive(Subcommand)]
enum ServerCommand {
    /// Write server.yml, see whether this computer is ready for a server, and get a link to sign in with
    Setup {
        /// The file to write
        #[arg(default_value = "server.yml")]
        config: PathBuf,
        /// Have it start with this computer, on Linux with systemd; its file is then in `/var/lib/everytest`
        #[arg(long, conflicts_with = "config")]
        service: bool,
        /// How others reach the server, such as `https://tests.acme.com`; asked for if it is missing
        #[arg(long, value_name = "URL")]
        address: Option<String>,
        /// The address and port on this computer; `127.0.0.1:4300` behind a proxy if nothing is said
        #[arg(long, value_name = "IP:PORT")]
        listen: Option<SocketAddr>,
        /// Your name, as others will read it
        #[arg(long)]
        name: Option<String>,
    },
    /// See whether everything a server needs works: its address, certificate, storage, sign-in and machines
    Check {
        /// The file of the server
        #[arg(default_value = "server.yml")]
        config: PathBuf,
    },
    /// Copy everything that the server keeps to a new folder; the server can go on meanwhile
    Backup {
        /// The file of the server
        #[arg(default_value = "server.yml")]
        config: PathBuf,
        /// The folder to make; named after the day if nothing is said
        #[arg(long, value_name = "FOLDER")]
        to: Option<PathBuf>,
    },
    /// Bring a backup back, also on another computer; the server has to be stopped
    Restore {
        /// The file of the server; that of the backup if it is not there
        #[arg(default_value = "server.yml")]
        config: PathBuf,
        /// The folder of the backup
        #[arg(long, value_name = "FOLDER")]
        from: PathBuf,
        /// Remove what the server keeps now
        #[arg(long)]
        replace: bool,
    },
    /// Make a new link for whoever runs the server to sign in with; it ends the one before
    Link {
        /// The file of the server
        #[arg(default_value = "server.yml")]
        config: PathBuf,
        /// Your name, if you sign in for the first time
        #[arg(long)]
        name: Option<String>,
    },
}

#[derive(Subcommand)]
enum PluginCommand {
    /// Write an example that works, to change from there
    New {
        /// What it is to be: `fixture` for something to test, `format`, `report`, `secrets`, `connection`, `storage`, `files`, `sign-in`, `ci`, `agent` or `publisher`
        kind: String,
        /// Where to put it, such as `tools/our-report.mjs`
        file: PathBuf,
    },
    /// Run what the plugins of EveryTest itself have to pass
    Check {
        /// Its name, or where its file is
        plugin: String,
        /// Its options, as they would be in the file that names it, such as `host=build-box`
        #[arg(value_name = "NAME=VALUE", value_parser = flows::variable)]
        options: Vec<(String, String)>,
        /// What to try it with: files for a `format`, names of secrets that it knows for `secrets`
        #[arg(last = true)]
        files: Vec<PathBuf>,
    },
}

const TRACES: [&str; 7] = [
    "on",
    "off",
    "on-first-retry",
    "on-all-retries",
    "retain-on-failure",
    "retain-on-first-failure",
    "retain-on-failure-and-retries",
];

#[derive(Args)]
struct ProfileArgs {
    /// The file of a run, a copy of `.everytest/last-run.json`; the last run in this folder if nothing is said
    run: Option<PathBuf>,
    /// Everything that is known, for programs and agents
    #[arg(long)]
    json: bool,
    /// What became slower or faster since the run in this file
    #[arg(long, value_name = "FILE")]
    compare: Option<PathBuf>,
    /// Write the run as a trace that Perfetto and Chrome open
    #[arg(long, value_name = "FILE", conflicts_with_all = ["compare", "json"])]
    trace: Option<PathBuf>,
}

#[derive(Args)]
struct CaseArgs {
    /// Its place or a part of its title, such as `login.spec.ts:12`; the first that failed in the last run if nothing is said
    test: Option<String>,
    /// Run it again, also as it was before, to find the change that broke it
    #[arg(long)]
    why: bool,
    /// For programs
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct FixArgs {
    /// Its place or a part of its title, such as `login.spec.ts:12`; the first that failed in the last run if nothing is said
    test: Option<String>,
    /// The agent: a plugin, by its name or where its file is. `command` runs any command
    #[arg(long, value_name = "NAME")]
    agent: String,
    /// What the agent needs, such as `run=...` for `command`; can be there more than once
    #[arg(long = "option", value_name = "NAME=VALUE", value_parser = flows::variable)]
    options: Vec<(String, String)>,
    /// How long the agent may work, all tries together
    #[arg(long, default_value = "20", value_parser = minutes)]
    minutes: Duration,
    /// How often it may try, as it hears why a repair is refused
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..))]
    tries: u32,
    /// Who opens a draft pull request with a repair that is proven: a plugin, such as `github`
    #[arg(long, value_name = "NAME")]
    propose: Option<String>,
    /// What that plugin needs, such as `repository=owner/name`; can be there more than once
    #[arg(long = "propose-option", value_name = "NAME=VALUE", value_parser = flows::variable, requires = "propose")]
    propose_options: Vec<(String, String)>,
    /// The answer and its reasons, for programs
    #[arg(long)]
    json: bool,
}

fn minutes(given: &str) -> std::result::Result<Duration, String> {
    let minutes = given.parse::<f64>().ok().filter(|minutes| *minutes > 0.0);
    minutes.and_then(|minutes| Duration::try_from_secs_f64(minutes * 60.0).ok()).ok_or_else(|| "a number of minutes".to_owned())
}

#[derive(Args)]
struct ProveArgs {
    /// The commit before the repair; where this branch left the main one if nothing is said
    #[arg(long, value_name = "REF")]
    since: Option<String>,
    /// Config file; `everytest.config.*` or `playwright.config.*` by default
    #[arg(short, long)]
    config: Option<PathBuf>,
    /// How often the tests have to pass; more for one that failed at random
    #[arg(long, default_value_t = TIMES, value_parser = clap::value_parser!(u32).range(1..))]
    times: u32,
    /// Only compare the code of the tests, without running them
    #[arg(long)]
    only_code: bool,
    /// The answer and its reasons, for programs and agents
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct CheckArgs {
    /// Parts of test file paths, or regular expressions for them, optionally with a line: `login.spec.ts:12`
    filters: Vec<String>,
    /// Where to run them: a name in `machines.yml`, an address such as `ssh://build-box`, or `everytest` for a machine of the
    /// server; on this computer if nothing is said
    #[arg(long, value_name = "NAME")]
    on: Option<String>,
    /// Share the tests between this many of the machines that `--on` names
    #[arg(long, value_name = "NUMBER", requires = "on", value_parser = clap::value_parser!(u16).range(1..))]
    machines: Option<u16>,
    /// Leave the app on this computer: what `webServer` starts runs here, and the tests on the machine of `--on` reach it
    #[arg(long, requires = "on", conflicts_with = "machines")]
    app_here: bool,
    /// Config file; `everytest.config.*` or `playwright.config.*` by default
    #[arg(short, long)]
    config: Option<PathBuf>,
    /// Only run tests whose title matches this regular expression
    #[arg(short, long)]
    grep: Option<String>,
    /// Leave out tests whose title matches this regular expression
    #[arg(short = 'G', long)]
    grep_invert: Option<String>,
    /// Only run the tests that a file names, one on each line, such as `[chromium] › login.spec.ts › signs in`
    #[arg(long, value_name = "FILE")]
    test_list: Option<PathBuf>,
    /// Leave out the tests that a file names
    #[arg(long, value_name = "FILE")]
    test_list_invert: Option<PathBuf>,
    /// Run in this browser, if the config has no projects
    #[arg(long, value_parser = ["all", "chromium", "firefox", "webkit"], ignore_case = true)]
    browser: Option<String>,
    /// Only run these projects and what they depend on; `*` stands for anything
    #[arg(long, num_args = 1..)]
    project: Vec<String>,
    /// Run projects without what they depend on
    #[arg(long)]
    no_deps: bool,
    /// Only run what failed last time
    #[arg(long, visible_alias = "lf")]
    last_failed: bool,
    /// Where the last failures are kept, as Playwright writes them; also PLAYWRIGHT_LAST_RUN_OUTPUT_FILE
    #[arg(long, value_name = "FILE")]
    last_failed_file: Option<PathBuf>,
    /// Run in a random order; the same one again with its seed
    #[arg(long, value_name = "SEED", num_args = 0..=1, default_missing_value = "")]
    shuffle: Option<String>,
    /// When to keep a trace, whatever the config says
    #[arg(long, value_name = "WHEN", value_parser = TRACES)]
    trace: Option<String>,
    /// The tsconfig for all files, instead of the nearest one of each
    #[arg(long, value_name = "FILE")]
    tsconfig: Option<PathBuf>,
    /// Only run test files that changed, or import something that did, since a commit; since the last one if nothing is said
    #[arg(long, value_name = "REF", num_args = 0..=1, default_missing_value = "HEAD")]
    only_changed: Option<String>,
    /// Only run one part of all tests, such as `2/5`
    #[arg(long, value_name = "PART/ALL", value_parser = shard)]
    shard: Option<Shard>,
    /// Pass when there are no tests
    #[arg(long)]
    pass_with_no_tests: bool,
    /// Fail when a test uses `test.only`
    #[arg(long)]
    forbid_only: bool,
    /// How many workers to run at once, or a share of the processors such as `50%`
    #[arg(short = 'j', long)]
    workers: Option<String>,
    /// Whether tests of the same file run at once too
    #[arg(long)]
    fully_parallel: bool,
    /// How often to run every test
    #[arg(long, value_name = "TIMES")]
    repeat_each: Option<u32>,
    /// How often to retry a failed test
    #[arg(long)]
    retries: Option<u32>,
    /// Fail when a test only passed after a retry
    #[arg(long)]
    fail_on_flaky_tests: bool,
    /// Milliseconds a test may take; 0 for as long as it wants
    #[arg(long, value_name = "MS")]
    timeout: Option<u32>,
    /// Milliseconds the whole run may take
    #[arg(long, value_name = "MS")]
    global_timeout: Option<u32>,
    /// Milliseconds that loading a file, the global setup, the global teardown and a report of Playwright may take each,
    /// instead of 30 minutes; 0 for as long as they want
    #[arg(long, value_name = "MS")]
    stage_timeout: Option<u32>,
    /// Stop after this many failures
    #[arg(long)]
    max_failures: Option<usize>,
    /// Stop after the first failure
    #[arg(short = 'x', conflicts_with = "max_failures")]
    fail_fast: bool,
    /// Whether every test gets a new browser context. `false` resets one and shares it
    #[arg(long, value_name = "true|false", action = clap::ArgAction::Set)]
    isolate: Option<bool>,
    /// Whether a single test that fails waits where it stopped, for the next run to carry on from there.
    /// `auto` does so when it took a second or more to get there
    #[arg(long = "continue", value_name = "WHEN", default_value = "auto")]
    carry_on: CarryOn,
    /// Which snapshots to write; `changed` if nothing is said. Without the flag, missing ones are written and the test fails
    #[arg(short, long, value_name = "WHICH", num_args = 0..=1, default_missing_value = "changed", value_parser = ["all", "changed", "missing", "none"])]
    update_snapshots: Option<String>,
    /// Leave out what snapshots would check
    #[arg(long)]
    ignore_snapshots: bool,
    /// Where tests put their files; `test-results` by default
    #[arg(long, value_name = "DIRECTORY")]
    output: Option<PathBuf>,
    /// Show the browser while it is being used
    #[arg(long)]
    headed: bool,
    /// Leave out what tests print
    #[arg(long)]
    quiet: bool,
    /// Print the tests without running them
    #[arg(long)]
    list: bool,
    /// Start everything from scratch and leave nothing running; the default when `CI` is set
    #[arg(long)]
    no_session: bool,
    /// What to report, separated by commas: `list`, `line`, `dot`, `github`, `json`, `junit` or `null`, or the
    /// name of a plugin
    #[arg(long, value_name = "NAMES")]
    reporter: Option<String>,
    /// Reporters beside those of the config, separated by commas
    #[arg(long, value_name = "NAMES")]
    add_reporter: Option<String>,
    /// Open the project in Studio, which runs its tests and shows what they do
    #[arg(long)]
    ui: bool,
    /// The same as `--ui`, as Studio is an app and has no address
    #[arg(long, value_name = "HOST")]
    ui_host: Option<String>,
    /// The same as `--ui`, as Studio is an app and has no port
    #[arg(long, value_name = "PORT")]
    ui_port: Option<String>,
    /// Show the browser, one test at a time, and stop before each step until you go on. Nothing has a time limit then
    #[arg(long)]
    debug: bool,
    #[arg(long, hide = true, num_args = 0..=1, default_missing_value = "")]
    run_agents: Option<String>,
    #[arg(long, hide = true, num_args = 0..=1, default_missing_value = "")]
    update_source_method: Option<String>,
    /// Print everything that happens as lines of JSON, with pictures of the screen, for programs that show a run
    #[arg(long)]
    watch: bool,
    /// Whether to keep the run in `.everytest/runs`, for EveryTest Studio to open later. `pictures` keeps the screen after
    /// every step too, and not only of a failure, which takes longer. The default is `false` when `CI` is set, and
    /// neither `EVERYTEST_KEY` nor `EVERYTEST_PROJECT` is
    #[arg(long, value_name = "WHICH", value_parser = ["true", "false", "pictures"])]
    record: Option<String>,
    /// What the options of `cypress run` said, as JSON
    #[arg(long, hide = true)]
    cypress: Option<String>,
    #[command(flatten)]
    flows: FlowArgs,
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
            Self::Auto => Some(KEEP_AFTER),
            Self::Always => Some(0),
            Self::Never => None,
        }
    }
}

fn main() -> ExitCode {
    let (command, again) = asked();
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("  Error: cannot start: {error}");
            return ExitCode::FAILURE;
        }
    };
    let code = runtime.block_on(async {
        let code = act(command, again).await;
        farewell().await;
        code
    });
    // On Windows a process that was left behind can keep what is read from it open forever.
    runtime.shutdown_timeout(Duration::from_secs(1));
    code
}

/// The command line, with what it says in the words of Cypress in ours. Goes to the project that it names.
fn words(given: Vec<OsString>) -> Result<Vec<OsString>> {
    if given.get(1).is_none_or(|command| command != "check") {
        return Ok(given);
    }
    let directory = env::current_dir().unwrap_or_default();
    let has_key = env::var_os("CYPRESS_RECORD_KEY").is_some();
    let Some(meant) = cypress::meant(&given[2..], &directory, has_key, everytest_engine::is_cypress)? else { return Ok(given) };
    if let Some(project) = &meant.directory {
        let failed = |source| Error::Io { context: format!("cannot go to {}", project.display()), source };
        env::set_current_dir(project).map_err(failed)?;
    }
    for note in &meant.notes {
        eprintln!("{note}");
    }
    Ok(given[..2].iter().cloned().chain(meant.args).collect())
}

/// Reads the command line. That takes more than half of the 1 MB of stack that Windows gives the first thread, as long as nothing is
/// optimized, so it is over before anything else begins.
fn asked() -> (Command, Again) {
    let words = words(env::args_os().collect()).unwrap_or_else(|error| {
        eprintln!("  Error: {error}");
        std::process::exit(1)
    });
    match read(words) {
        // The tests of a run are checked as any others.
        (Command::Cloud(CloudCommand::Again { run, failed, on, server, .. }), _) => {
            let asked = on.iter().flat_map(|on| ["--on", on]);
            let (check, again) = read(["everytest", "check"].into_iter().chain(asked).map(OsString::from).collect());
            (Command::Cloud(CloudCommand::Again { run, failed, on, server, check: Some(Box::new(check)) }), again)
        }
        asked => asked,
    }
}

fn read(words: Vec<OsString>) -> (Command, Again) {
    let given = Cli::command().get_matches_from(words);
    let command = Cli::from_arg_matches(&given).unwrap_or_else(|error| error.exit()).command;
    (command, again(&given))
}

async fn act(command: Command, again: Again) -> ExitCode {
    let directory = env::current_dir().unwrap_or_default();
    let passed = match command {
        Command::Check(args) => check(*args, again, None).await,
        Command::ShowReport { report, host, port } => show_report(report.as_deref(), host.or(port).is_some(), &directory),
        Command::Appium(args) => appium::serve(args).await,
        Command::Mcp => mcp::serve().await.map(|()| true),
        Command::Stop { all } => stop(all).await.map(|()| true),
        Command::Profile(args) => profile(&args).map(|()| true),
        Command::Case(args) => case(&args).map(|()| true),
        Command::Fix(args) => match fix(args).await {
            Ok(code) => return ExitCode::from(code),
            Err(error) => Err(error),
        },
        Command::Prove(args) => match prove(args) {
            Ok(code) => return ExitCode::from(code),
            Err(error) => Err(error),
        },
        Command::Attach { on: Some(on), run: Some(run) } => {
            until_agreed(|| async { shown_afar(remote::join(&on, &run, &directory, &|output| output.print()).await).await }).await
        }
        Command::Attach { .. } => shown_afar(remote::attach(&directory, &|output| output.print()).await).await,
        Command::Machine { on } => until_agreed(|| remote::look(&on, &directory)).await,
        Command::Show { address } => server::show(None, &address, false).await.map(|()| true),
        Command::Sandbox => show_sandbox(&directory).await,
        Command::Login { link: Some(link), .. } => server::login_by_link(&link).await.map(|()| true),
        Command::Login { server, with, .. } => server::login(server.server.as_deref(), with.as_deref()).await.map(|()| true),
        Command::Logout { server } => server::logout(server.server.as_deref()).await.map(|()| true),
        Command::Cloud(CloudCommand::Allow { repository, to, at, server }) => {
            server::allow(server.server.as_deref(), repository, to, at).await.map(|()| true)
        }
        Command::Cloud(CloudCommand::Disallow { repository, to, server }) => {
            server::disallow(server.server.as_deref(), &repository, to).await.map(|()| true)
        }
        Command::Cloud(CloudCommand::Allowed { to, server }) => {
            server::allowed(server.server.as_deref(), to).await.map(|()| true)
        }
        Command::Cloud(CloudCommand::Runs { of, limit, look: LookArgs { json, server } }) => {
            server::runs(server.server.as_deref(), of.as_deref(), limit, json).await.map(|()| true)
        }
        Command::Cloud(CloudCommand::Run { run, look: LookArgs { json, server } }) => {
            server::show(server.server.as_deref(), &run, json).await.map(|()| true)
        }
        Command::Cloud(CloudCommand::Wait { run, look: LookArgs { json, server } }) => {
            match server::wait(server.server.as_deref(), &run, json).await {
                Ok(server::State::Passed) => Ok(true),
                Ok(server::State::Failed) => Ok(false),
                Ok(_) => return ExitCode::from(3),
                Err(error) => {
                    eprintln!("  Error: {error}");
                    return ExitCode::from(4);
                }
            }
        }
        Command::Cloud(CloudCommand::Again { run, failed, server, check: as_check, .. }) => {
            match (server::tests(server.server.as_deref(), &run, failed).await, as_check.map(|command| *command)) {
                (Ok(tests), Some(Command::Check(args))) if !tests.is_empty() => check(*args, again, Some(tests)).await,
                (Ok(_), _) => {
                    println!("  there is nothing to run again");
                    Ok(true)
                }
                (Err(error), _) => Err(error),
            }
        }
        Command::Cloud(CloudCommand::Stop { run, look: LookArgs { json, server } }) => {
            server::stop(server.server.as_deref(), &run, json).await.map(|()| true)
        }
        Command::Server { act: None, config } => server::serve(&config).await.map(|()| true),
        Command::Server { act: Some(ServerCommand::Setup { config, address, listen, name, service }), .. } => {
            server::setup(&config, server::Answers { address, listen, name, service }).await.map(|()| true)
        }
        Command::Server { act: Some(ServerCommand::Check { config }), .. } => server::check_up(&config).await,
        Command::Server { act: Some(ServerCommand::Backup { config, to }), .. } => {
            server::backup(&config, to).await.map(|()| true)
        }
        Command::Server { act: Some(ServerCommand::Restore { config, from, replace }), .. } => {
            server::restore(&config, &from, replace).await.map(|()| true)
        }
        Command::Server { act: Some(ServerCommand::Link { config, name }), .. } => {
            server::link(&config, name).await.map(|()| true)
        }
        Command::Plugin(PluginCommand::New { kind, file }) => remote::create(&kind, &file).map(|()| true),
        Command::Plugin(PluginCommand::Check { plugin, options, files }) => remote::examine(&plugin, &options, &files).await,
        Command::Pages => everytest_engine::pages::serve(directory, text_environment()).await.map(|()| true),
        Command::Recorder => recorder::serve(directory).await.map(|()| true),
        Command::Session { afar } => session::serve(directory, afar).await.map(|()| true),
        Command::Agent { act } => remote::act(&act).await.map(|()| true),
        Command::Tell => server::tell().await.map(|()| true),
        Command::Pack => server::carry().await.map(|()| true),
        Command::ForNode { file, output } => for_node::write(&file, &output).map(|()| true),
        Command::Untyped { file } => untyped(&file).map(|()| true),
        Command::ForCypress { output, files } => {
            let failed = |source| Error::Io { context: "cannot write the test files".into(), source };
            everytest_cypress::write(&files, &output).map(|()| true).map_err(failed)
        }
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

/// Whether a run on another machine passed. One that was interrupted ends as it would have here.
async fn shown_afar(ending: Result<remote::Ending>) -> Result<bool> {
    match ending? {
        remote::Ending::Stopped => {
            farewell().await;
            std::process::exit(130)
        }
        ending => Ok(ending == remote::Ending::Passed),
    }
}

fn untyped(file: &Path) -> Result<()> {
    let source = std::io::read_to_string(std::io::stdin())
        .map_err(|source| Error::Io { context: "cannot read the source".into(), source })?;
    let code = everytest_cypress::untyped(&source, file).map_err(|error| Error::Setup(format!("{}: {error}", file.display())))?;
    print!("{code}");
    Ok(())
}

/// Whether a run has all that `everytest.yml` asks for.
async fn show_sandbox(directory: &Path) -> Result<bool> {
    let Some(recipe) = sandbox::find(directory)? else {
        println!("  there is no {} here or in a folder above, so tests run as they are", sandbox::FILE);
        return Ok(true);
    };
    let (plan, is_complete) = sandbox::plan(&recipe, |name| env::var_os(name).is_some_and(|value| !value.is_empty()));
    println!("  {}\n", recipe.folder.join(sandbox::FILE).display());
    print!("{plan}");
    let Some(sandbox::Machine { plugin, options }) = recipe.machine else { return Ok(is_complete) };
    let why = remote::why_no_sandbox(plugin, options, &recipe.folder.join(sandbox::FILE)).await?;
    if let Some(why) = &why {
        println!("\n  ! There can be no such machine here, so no test would run: {why}");
    }
    Ok(is_complete && why.is_none())
}

/// Why a run is on its own, and may find the ports of its servers taken.
const BUSY: &str =
    "  ! Another run is going on in this folder, so this one starts servers of its own. If a port is taken, wait for the other.";

const STOPPED: &str = "somebody stopped this run on its page";

async fn stop(all: bool) -> Result<()> {
    let directory = env::current_dir().unwrap_or_default();
    let session::Stopped { ended, left } = session::stop((!all).then_some(&*directory)).await?;
    match (ended.len(), left.len()) {
        (0, 0) => println!("  no session"),
        (0, left) => println!("  no session in this folder; {left} in others, which --all stops"),
        (count, _) => println!("  stopped {count} session{}:", if count == 1 { "" } else { "s" }),
    }
    for directory in ended {
        println!("    {}", directory.display());
    }
    Ok(())
}

/// Where `everytest.yml` wants the tests to run.
#[derive(Clone)]
struct Sandbox {
    /// The variables it lets in.
    given: remote::Variables,
    machine: Option<sandbox::Machine>,
    file: PathBuf,
}

impl Sandbox {
    /// Runs the tests there, or on the machine `afar` if there is one.
    async fn check(
        self,
        directory: &Path,
        options: Options,
        afar: Option<remote::Afar>,
        show: &(dyn Fn(Output) + Sync),
    ) -> Result<remote::Ending> {
        let machine = self.machine.unwrap_or_else(|| sandbox::Machine { plugin: remote::FOLDER.to_owned(), options: Map::new() });
        let sandbox::Machine { plugin, options: sandbox } = machine;
        let asked = remote::Asked { plugin, options: sandbox, file: &self.file };
        remote::check_in(asked, directory, options, self.given, afar, show).await
    }
}

/// Puts what `everytest.yml` asks for into `options`, and answers where. None without such a file.
fn prepare(directory: &Path, options: &mut Options) -> Result<Option<Sandbox>> {
    // Looking for tests starts nothing.
    let Some(recipe) = (if options.list { None } else { sandbox::find(directory)? }) else { return Ok(None) };
    if !recipe.needs.is_empty() {
        eprintln!("  ! `needs` of {} does nothing yet, so all tests run on the same machine", sandbox::FILE);
    }
    if recipe.is_empty() {
        return Ok(None);
    }
    options.ground = recipe.ground();
    services::agree(&options.ground, &recipe.folder.join(sandbox::FILE))?;
    let given = recipe.secrets(&options.env)?;
    Ok(Some(Sandbox { given, file: recipe.folder.join(sandbox::FILE), machine: recipe.machine }))
}

fn profile(args: &ProfileArgs) -> Result<()> {
    let directory = env::current_dir().unwrap_or_default();
    let run = Run::read(&directory, args.run.as_deref())?;
    if let Some(file) = &args.trace {
        let context = format!("cannot write {}", file.display());
        fs::write(file, trace(&run).to_string()).map_err(|source| Error::Io { context, source })?;
        println!("  {} is for ui.perfetto.dev or chrome://tracing", file.display());
        return Ok(());
    }
    if let Some(before) = &args.compare {
        let comparison = compare(&Run::read(&directory, Some(before))?, &run);
        print!("{}", if args.json { json!(comparison).to_string() + "\n" } else { comparison.to_string() });
        return Ok(());
    }
    let profile = Profile::of(&run);
    print!("{}", if args.json { json!(profile).to_string() + "\n" } else { profile.to_string() });
    Ok(())
}

fn case(args: &CaseArgs) -> Result<()> {
    let case = everytest_proof::case::case(
        &env::current_dir().unwrap_or_default(),
        args.test.as_deref(),
        args.why.then_some(Wait::Early),
    )?;
    print!("{}", if args.json { json!(case).to_string() + "\n" } else { case.text() });
    Ok(())
}

/// Answers 0 if it is proven, 1 if it is refused and 3 if a person has to decide.
fn prove(args: ProveArgs) -> Result<u8> {
    let directory = env::current_dir().unwrap_or_default();
    let asked = Asked {
        directory,
        config: args.config,
        since: args.since,
        times: args.times,
        only_code: args.only_code,
        wait: Wait::Whole,
        hidden: Vec::new(),
    };
    let proof = everytest_proof::prove::prove(&asked)?;
    print!("{}", if args.json { json!(proof).to_string() + "\n" } else { proof.to_string() });
    Ok(code_of(proof.answer))
}

fn code_of(answer: Answer) -> u8 {
    match answer {
        Answer::Proven | Answer::Nothing => 0,
        Answer::Refused => 1,
        Answer::NeedsPerson => 3,
    }
}

async fn fix(args: FixArgs) -> Result<u8> {
    let directory = env::current_dir().unwrap_or_default();
    let read =
        |given: &[(String, String)]| given.iter().map(|(name, value)| (name.clone(), remote::read_option(value))).collect();
    let publisher = args.propose.map(|name| Publisher { name, options: read(&args.propose_options) });
    let by = Repairer { agent: args.agent, options: read(&args.options), limit: args.minutes, tries: args.tries, publisher };
    let show = |line: &str| eprintln!("  {line}");
    let fix = everytest_proof::fix::fix(&directory, args.test.as_deref(), &by, &show).await?;
    print!("{}", if args.json { json!(fix).to_string() + "\n" } else { fix.to_string() });
    Ok(code_of(fix.answer))
}

async fn check(mut args: CheckArgs, again: Again, only: Option<HashSet<String>>) -> Result<bool> {
    let directory = env::current_dir().unwrap_or_default();
    let is_debugged = debug(&mut args)?;
    let use_session = !args.no_session && env::var_os("CI").is_none();
    let (on, machines, app_here) = (args.on.clone(), args.machines, args.app_here);
    let proof = server::Proof::from_env();
    let is_kept = args.record.as_deref() != Some("false");
    if args.ui || args.ui_host.is_some() || args.ui_port.is_some() {
        return studio(&directory).await;
    }
    if let Some(missing) = missing(&args) {
        return Err(Error::Setup(missing));
    }
    if let Some(tsconfig) = args.tsconfig.as_ref().filter(|file| !directory.join(file).exists()) {
        return Err(Error::Setup(format!("--tsconfig \"{}\" does not exist", tsconfig.display())));
    }
    let mut options = Options { only, ..options(args, again, &directory)? };
    let sandbox = prepare(&directory, &mut options)?;
    if is_debugged {
        if let Some(Sandbox { machine: Some(_), .. }) = &sandbox {
            return Err(Error::Setup(format!(
                "--debug stops tests on this computer, and {} has them run on another",
                sandbox::FILE
            )));
        }
        options.debug = true;
        options.env.insert("PWDEBUG".into(), "1".into());
    }
    if let Some(on) = on {
        if options.last_run.is_some() || options.env.contains_key("PLAYWRIGHT_LAST_RUN_OUTPUT_FILE") {
            return Err(Error::Setup("--last-failed-file and its variable do not go with --on yet".into()));
        }
        let is_cloud = remote::is_from_server(&on, server::CLOUD, &directory)?;
        if machines.is_some() && (is_cloud || sandbox.as_ref().is_some_and(|sandbox| sandbox.machine.is_some())) {
            let with = if is_cloud { format!("--on {on}") } else { format!("`machine` in {}", sandbox::FILE) };
            return Err(Error::Setup(format!("--machines does not go with {with} yet")));
        }
        let has_app_in_file = !options.ground.servers.is_empty() || !options.ground.services.is_empty();
        if app_here && (is_cloud || has_app_in_file || sandbox.as_ref().is_some_and(|sandbox| sandbox.machine.is_some())) {
            let with =
                if is_cloud { format!("--on {on}") } else { format!("an app, services or `machine` in {}", sandbox::FILE) };
            return Err(Error::Setup(format!("--app-here does not go with {with} yet")));
        }
        if let Some(Sandbox { machine: Some(machine), .. }) = sandbox.as_ref().filter(|_| is_cloud) {
            return Err(Error::Setup(format!(
                "{} asks for the sandbox `{}`, which cannot start on {on}: each run has a machine of its own there. Without `machine`, \
                 the tests run in that one",
                sandbox::FILE,
                machine.plugin
            )));
        }
        if proof.is_some() && !is_cloud {
            eprintln!("  ! a run on another machine is not sent to the server yet");
        }
        let sandbox = match sandbox {
            Some(sandbox) if sandbox.machine.is_some() => {
                let run = || async {
                    let show = |output: Output| output.print();
                    let afar = remote::Afar::find(&on, &directory)?;
                    shown_afar(sandbox.clone().check(&directory, options.clone(), Some(afar), &show).await).await
                };
                return until_agreed(run).await;
            }
            sandbox => sandbox,
        };
        // In CI nobody comes back for a failed test.
        options.keep_after = options.keep_after.filter(|_| use_session);
        let given = sandbox.map(|sandbox| sandbox.given).unwrap_or_default();
        // A group of that name in `machines.yml` means what it says there.
        if is_cloud {
            let show = |output: Output| output.print();
            return shown_afar(Box::pin(server::check(&on, proof, &directory, options, given, &show)).await).await;
        }
        let run = || async {
            let show = |output: Output| output.print();
            shown_afar(match machines {
                Some(count) if !options.list => {
                    remote::check_several(&on, count.into(), &directory, options.clone(), given.clone(), &show).await
                }
                _ if app_here && !options.list => {
                    remote::check_app_here(&on, &directory, options.clone(), given.clone(), &show).await
                }
                _ => {
                    remote::check(&on, remote::find(&on, &directory)?, &directory, options.clone(), given.clone(), None, &show)
                        .await
                }
            })
            .await
        };
        return until_agreed(run).await;
    }
    if let Some(sandbox) = sandbox {
        if proof.is_some() {
            eprintln!("  ! a run with {} is not sent to the server yet", sandbox::FILE);
        }
        options.keep_after = options.keep_after.filter(|_| use_session);
        let run = || async {
            let show = |output: Output| output.print();
            shown_afar(sandbox.clone().check(&directory, options.clone(), None, &show).await).await
        };
        return until_agreed(run).await;
    }
    if is_kept && !options.list {
        server::tell_if_kept_back();
    }
    let sender = proof.filter(|_| options.record && !options.list).map(server::Sender::new);
    options.tells_where = sender.is_some();
    let take = sender.as_ref().map(server::Sender::folder);
    let show = move |output| match (output, &take) {
        (Output::Kept(folder), Some(take)) => take(folder),
        (output, _) => output.print(),
    };
    let stopped = || {
        let stopped = sender.as_ref().map(server::Sender::stopped);
        async { if let Some(stopped) = stopped { stopped.await } else { pending().await } }
    };
    let passed = until_agreed(|| check_here(directory.clone(), options.clone(), use_session, show.clone(), stopped())).await;
    if let Some(sender) = sender {
        sender.finish().await;
    }
    passed
}

/// Runs, and does it again after somebody agreed to a plugin.
async fn until_agreed<F: Future<Output = Result<bool>>>(run: impl Fn() -> F) -> Result<bool> {
    loop {
        // On the heap, as everything that waits for it would hold all of it too, and the stack is small on Windows.
        match Box::pin(run()).await {
            Err(Error::Asks(question)) => question.ask()?,
            outcome => return outcome,
        }
    }
}

async fn check_here(
    directory: PathBuf,
    mut options: Options,
    use_session: bool,
    show: impl Fn(Output) + Send + 'static,
    stopped: impl Future<Output = ()>,
) -> Result<bool> {
    let mut stopped = pin!(stopped);
    if use_session {
        // The session ends a run when nobody waits for it any more.
        let outcome = tokio::select! {
            outcome = session::run(&directory, &options, &show) => outcome,
            () = &mut stopped => return Err(Error::Setup(STOPPED.into())),
        };
        // A run there can also leave a failed test there to carry on with.
        match outcome {
            Ok(Some(outcome)) => return outcome,
            Ok(None) if !options.list => eprintln!("{BUSY}"),
            Ok(None) => {}
            Err(error) => eprintln!("  ! {error}"),
        }
    }
    options.keep_after = None;
    run_until(directory, options, show, stopped).await
}

async fn run_here(directory: PathBuf, options: Options, show: impl Fn(Output) + Send + 'static) -> Result<bool> {
    run_until(directory, options, show, pending()).await
}

async fn run_until(
    directory: PathBuf,
    options: Options,
    show: impl Fn(Output) + Send + 'static,
    stopped: impl Future<Output = ()>,
) -> Result<bool> {
    let mut engine = Engine::new(directory)?;
    engine.write_before_the_end();
    let (sender, mut output) = mpsc::unbounded_channel::<Output>();
    let print = async {
        while let Some(output) = output.recv().await {
            show(output);
        }
    };
    let run = async { tokio::join!(engine.run(options, sender), print).0 };
    let outcome = tokio::select! {
        outcome = Box::pin(run) => outcome,
        () = stopped => {
            engine.abandon().await;
            Err(Error::Setup(STOPPED.into()))
        }
    };
    // Windows cannot stop reading what they print, so the end of this process waits for them.
    if cfg!(windows) {
        for plugin in engine.end().await {
            eprintln!("  ! the {plugin} plugin did not end after the run, so it was stopped");
        }
    }
    outcome
}

fn shard(text: &str) -> std::result::Result<Shard, String> {
    let parts = text.split_once('/').and_then(|(current, total)| Some((current.parse().ok()?, total.parse().ok()?)));
    let shard = parts.map(|(current, total)| Shard { current, total }).filter(|shard| (1..=shard.total).contains(&shard.current));
    shard.ok_or_else(|| "it has to be like `2/5`".to_owned())
}

/// What the command line changes in the config.
fn overrides(args: &CheckArgs, directory: &Path) -> Value {
    let mut all = Map::new();
    let mut set = |name: &str, value: Option<Value>| all.extend(value.map(|value| (name.to_owned(), value)));
    let on = |is_on: bool| is_on.then_some(Value::Bool(true));
    set("failOnFlakyTests", on(args.fail_on_flaky_tests));
    set("forbidOnly", on(args.forbid_only));
    set("fullyParallel", on(args.fully_parallel));
    set("globalTimeout", args.global_timeout.map(Into::into));
    set("ignoreSnapshots", on(args.ignore_snapshots));
    set("maxFailures", if args.fail_fast { Some(1.into()) } else { args.max_failures.map(Into::into) });
    set("outputDir", args.output.as_ref().map(|output| directory.join(output).to_string_lossy().into()));
    set("quiet", on(args.quiet));
    set("repeatEach", args.repeat_each.map(Into::into));
    let reporters = args.reporter.as_ref().map(|names| names.split(',').map(|name| json!([name])).collect::<Vec<_>>());
    set("reporter", reporters.map(Into::into));
    set("retries", args.retries.map(Into::into));
    set("shard", args.shard.map(|shard| json!(shard)));
    set("timeout", args.timeout.map(Into::into));
    set("updateSnapshots", args.update_snapshots.as_deref().map(Into::into));
    set(
        "workers",
        args.workers.as_ref().map(|workers| workers.parse::<u32>().map_or_else(|_| workers.as_str().into(), Into::into)),
    );
    let mut options = Map::new();
    options.extend(args.isolate.map(|isolate| ("isolate".to_owned(), isolate.into())));
    options.extend(args.headed.then(|| ("headless".to_owned(), false.into())));
    options.extend(args.trace.as_deref().map(|when| ("trace".to_owned(), when.into())));
    if !options.is_empty() {
        all.insert("use".to_owned(), options.into());
    }
    if let Some(browser) = &args.browser {
        let name = browser.to_lowercase();
        let names = if name == "all" { vec!["chromium", "firefox", "webkit"] } else { vec![name.as_str()] };
        let projects = names.iter().map(|name| json!({ "name": name, "use": { "browserName": name } }));
        all.insert("projects".to_owned(), projects.collect());
    }
    all.extend(cypress::settings(args.cypress.as_deref()));
    all.extend(args.tsconfig.as_deref().map(|file| ("tsconfig".to_owned(), file.to_string_lossy().into())));
    all.into()
}

fn listed(file: &Path, directory: &Path) -> Result<Vec<Listed>> {
    let failed = |source| Error::Io { context: format!("cannot read the list of tests {}", file.display()), source };
    Listed::read(&std::fs::read_to_string(directory.join(file)).map_err(failed)?)
}

/// The seed that was given, or any.
fn seed(given: String) -> String {
    if given.is_empty() { (RandomState::new().build_hasher().finish() % 1_000_000_000).to_string() } else { given }
}

fn show_report(report: Option<&Path>, is_served: bool, directory: &Path) -> Result<bool> {
    if is_served {
        return Err(Error::Setup("no server is needed for the report, so --host and --port are not there".into()));
    }
    let file = show(report, directory, &env::vars().collect())?;
    println!("  The report: {}", file.display());
    Ok(true)
}

/// What `--debug` stands for, if that or `PWDEBUG` is given. Answers whether tests stop before each step.
fn debug(args: &mut CheckArgs) -> Result<bool> {
    let variable = env::var("PWDEBUG").unwrap_or_default();
    let is_asked = args.debug || !["", "0", "false"].contains(&variable.as_str());
    if !is_asked || args.list {
        return Ok(false);
    }
    let only_shows = !args.debug && variable == "console";
    let problem = if args.on.is_some() {
        Some("does not go with --on")
    } else {
        (!only_shows && !std::io::stdin().is_terminal()).then_some("stops before each step, which needs a terminal to go on from")
    };
    if let Some(problem) = problem {
        if args.debug {
            return Err(Error::Setup(format!("--debug {problem}")));
        }
        eprintln!("PWDEBUG does nothing here: it {problem}.");
        return Ok(false);
    }
    args.headed = true;
    args.timeout = Some(0);
    if only_shows {
        eprintln!(
            "PWDEBUG=console shows the browser and takes the time limit of tests away. There is no `playwright` in its console."
        );
        return Ok(false);
    }
    args.workers = Some("1".into());
    args.max_failures = args.max_failures.or(Some(1));
    args.no_session = true;
    Ok(true)
}

/// Opens the project in Studio, until its window is closed.
async fn studio(directory: &Path) -> Result<bool> {
    let program = plugin::locate(plugin::STUDIO, directory).or_else(|| {
        let app = "Applications/EveryTest Studio.app/Contents/MacOS/everytest-studio";
        let folders = [Some(PathBuf::from("/")), env::home_dir()].into_iter().flatten().filter(|_| cfg!(target_os = "macos"));
        folders.map(|folder| folder.join(app)).find(|program| program.is_file())
    });
    let Some(program) = program else {
        return Err(Error::Setup(
            "--ui opens Studio, and Studio is not installed. https://everytest.dev/docs/studio/ says how to install it".into(),
        ));
    };
    if env::args_os().skip(2).any(|word| word != "--ui") {
        eprintln!("Studio is an app on this computer and shows all tests of the project, so only --ui has an effect.");
    }
    let failed = |source| Error::Io { context: format!("cannot start {}", program.display()), source };
    let ended = plugin::command(&program).arg(directory).env("EVERYTEST", env::current_exe().map_err(failed)?).status().await;
    Ok(ended.map_err(failed)?.success())
}

/// What `playwright test` has and we do not, with what there is instead.
fn missing(args: &CheckArgs) -> Option<String> {
    let all = [
        ("--run-agents", &args.run_agents, "tests start no agents, and agents run tests with `everytest mcp`"),
        ("--update-source-method", &args.update_source_method, "-u writes snapshots to files, and never into a test"),
    ];
    let (name, _, instead) = all.into_iter().find(|(_, given, _)| given.is_some())?;
    Some(format!("EveryTest does not have {name}: {instead}"))
}

/// Whether to write in color, as Playwright decides it.
fn in_color(variable: &dyn Fn(&str) -> String, is_terminal: bool) -> bool {
    let is_no = |name| ["0", "false"].contains(&variable(name).as_str());
    let is_set = |name| !variable(name).is_empty();
    if is_set("NO_COLOR") || is_no("FORCE_COLOR") || is_no("DEBUG_COLORS") {
        return false;
    }
    let is_terminal = if is_set("PLAYWRIGHT_FORCE_TTY") { !is_no("PLAYWRIGHT_FORCE_TTY") } else { is_terminal };
    is_terminal || is_set("FORCE_COLOR") || is_set("DEBUG_COLORS")
}

/// The options that were given, for a command with the place of a test.
fn again(given: &ArgMatches) -> Again {
    let Some(given) = given.subcommand_matches("check") else { return Again::default() };
    let command = Cli::command();
    let Some(command) = command.find_subcommand("check") else { return Again::default() };
    let mut again = Again { finds: Vec::new(), others: Some(Vec::new()) };
    for option in command.get_arguments().filter(|option| is_given(option, given)) {
        match option.get_id().as_str() {
            // The place says which test, and the report which machine. One test has no order.
            "filters" | "grep" | "grep_invert" | "test_list" | "test_list_invert" | "last_failed" | "only_changed" | "on"
            | "shuffle" => {}
            "config" | "tsconfig" | "project" | "browser" => again.finds.extend(typed(option, given).unwrap_or_default()),
            // One test is in another part than it was among all, and a variable may be a secret.
            "shard" | "env" => again.others = None,
            "cypress" => {
                again.others = None;
                // A file of component tests is none of the others.
                if given.get_one::<String>("cypress").is_some_and(|said| said.contains(r#""component":true"#)) {
                    again.finds.push("--component".into());
                }
            }
            _ => {
                again.others = again.others.zip(typed(option, given)).map(|(mut others, words)| {
                    others.extend(words);
                    others
                });
            }
        }
    }
    again
}

fn is_given(option: &Arg, given: &ArgMatches) -> bool {
    given.value_source(option.get_id().as_str()) == Some(ValueSource::CommandLine)
}

/// An option in words, if all of them are valid text.
fn typed(option: &Arg, given: &ArgMatches) -> Option<Vec<String>> {
    let name = option.get_long().map(|long| format!("--{long}")).or_else(|| Some(format!("-{}", option.get_short()?)))?;
    if !option.get_action().takes_values() {
        return Some(vec![name]);
    }
    let mut words = Vec::new();
    for values in given.get_raw_occurrences(option.get_id().as_str())? {
        words.push(name.clone());
        let values: Option<Vec<_>> = values.map(|value| value.to_str().map(ToOwned::to_owned)).collect();
        match option.get_value_delimiter() {
            Some(delimiter) => words.push(values?.join(&delimiter.to_string())),
            None => words.extend(values?),
        }
    }
    Some(words)
}

fn options(args: CheckArgs, again: Again, directory: &Path) -> Result<Options> {
    let mut options = Options {
        overrides: overrides(&args, directory),
        stage_timeout: args.stage_timeout,
        config: args.config,
        filters: args.filters.iter().map(|filter| Filter::from(filter.as_str())).collect(),
        grep: args.grep,
        grep_invert: args.grep_invert,
        only_listed: args.test_list.map(|file| listed(&file, directory)).transpose()?,
        not_listed: args.test_list_invert.map(|file| listed(&file, directory)).transpose()?.unwrap_or_default(),
        only: None,
        projects: args.project,
        no_deps: args.no_deps,
        last_failed: args.last_failed,
        last_run: args.last_failed_file.map(|file| directory.join(file)),
        shuffle: args.shuffle.map(seed),
        add_reporters: args.add_reporter.iter().flat_map(|names| names.split(',')).map(str::to_owned).collect(),
        only_changed: args.only_changed,
        changed: None,
        kept_back: Vec::new(),
        part: None,
        pass_with_no_tests: args.pass_with_no_tests,
        list: args.list,
        keep_after: args.carry_on.keep_after(),
        live: None,
        env: text_environment(),
        ground: Default::default(),
        has_servers_afar: false,
        is_alone: false,
        only_set_up: false,
        color: in_color(&|name| env::var(name).unwrap_or_default(), std::io::stdout().is_terminal()),
        interactive: std::io::stdin().is_terminal(),
        watch: args.watch,
        hints: false,
        record: args
            .record
            .as_ref()
            .map_or_else(|| env::var_os("CI").is_none() || server::Proof::from_env().is_some(), |record| record != "false"),
        pictures: args.record.as_deref() == Some("pictures"),
        tells_where: false,
        debug: false,
        again,
    };
    args.flows.apply(&mut options, directory);
    Ok(options)
}

/// Variables that are not valid text cannot be sent to a worker, and Node could not show them either.
fn text_environment() -> HashMap<String, String> {
    env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?))).collect()
}

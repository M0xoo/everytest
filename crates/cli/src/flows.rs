//! Runs the flows of Maestro that the command line names, wherever they are.

use std::{
    env,
    path::{Path, PathBuf},
};

use everytest_engine::{Filter, Options, paths};
use everytest_maestro::{Workspace, is_flow, workspace};
use serde_json::{Map, Value, json};

/// What the command line can say about flows, the way it does for Maestro.
#[derive(clap::Args)]
#[command(next_help_heading = "Flows of Maestro")]
pub struct FlowArgs {
    /// A variable for flows; can be used several times
    #[arg(short, long = "env", value_name = "NAME=VALUE", value_parser = variable)]
    env: Vec<(String, String)>,
    /// Only run flows with one of these tags, separated by commas
    #[arg(long, value_name = "TAGS", value_delimiter = ',')]
    include_tags: Vec<String>,
    /// Leave out flows with one of these tags, separated by commas
    #[arg(long, value_name = "TAGS", value_delimiter = ',')]
    exclude_tags: Vec<String>,
    /// What flows run on; if nothing is said, `web` for those with a `url`, and the kind of phone the app is for
    #[arg(short, long, value_parser = ["android", "ios", "web"])]
    platform: Option<String>,
    /// The phone to run on, by its serial number, address or identifier; several, separated by commas, run tests side by side
    #[arg(long, visible_alias = "udid", value_name = "ID", value_delimiter = ',', help_heading = "Options")]
    device: Vec<String>,
    /// An app to install before the flows run
    #[arg(long, value_name = "FILE")]
    app: Option<PathBuf>,
    /// Who looks at the screen for `assertWithAI` and the like: the plugin of an agent, as for `everytest fix`
    #[arg(long, value_name = "NAME")]
    agent: Option<String>,
    /// What the agent needs, such as `run=...` for `command`; can be there more than once
    #[arg(long = "option", value_name = "NAME=VALUE", value_parser = variable, requires = "agent")]
    options: Vec<(String, String)>,
}

pub fn variable(text: &str) -> Result<(String, String), String> {
    let parts = text.split_once('=').ok_or_else(|| "it has to be like `NAME=value`".to_owned())?;
    Ok((parts.0.to_owned(), parts.1.to_owned()))
}

/// The flows a filter stands for, if it is the path of a flow or of a folder with some.
fn found(filter: &Filter, directory: &Path) -> Option<Workspace> {
    let path = paths::canonical(&directory.join(&filter.file)).ok()?;
    if path.is_dir() {
        return Some(workspace(&path)).filter(|found| !found.flows.is_empty());
    }
    is_flow(&path).then(|| Workspace { flows: vec![path], ..Workspace::default() })
}

fn tagged(tags: &[String]) -> Option<String> {
    let tags: Vec<_> = tags.iter().map(|tag| tag.trim_start_matches('@').replace('.', "\\.")).collect();
    (!tags.is_empty()).then(|| format!("/@(?:{})(?=\\s|$)/", tags.join("|")))
}

impl FlowArgs {
    /// Turns the options into those for flows, if that is what the filters name.
    pub fn apply(mut self, options: &mut Options, directory: &Path) {
        if !self.device.is_empty() {
            options.env.insert("EVERYTEST_DEVICE".to_owned(), self.device.join(","));
        }
        let found: Option<Vec<_>> = options.filters.iter().map(|filter| found(filter, directory)).collect();
        let Some(found) = found.filter(|found| !found.is_empty()) else { return };
        let mut flows = Vec::new();
        for workspace in found {
            flows.extend(workspace.flows);
            self.include_tags.extend(workspace.include_tags);
            self.exclude_tags.extend(workspace.exclude_tags);
        }
        let mut folder = flows[0].parent().unwrap_or(directory).to_owned();
        while !flows.iter().all(|flow| flow.starts_with(&folder)) && folder.pop() {}
        let wanted: Map<_, _> =
            self.options.iter().map(|(name, value)| (name.clone(), everytest_remote::read_option(value))).collect();
        if let Value::Object(overrides) = &mut options.overrides {
            overrides.insert("testDir".to_owned(), folder.to_string_lossy().into());
            overrides.insert("testMatch".to_owned(), json!(["**/*.yaml", "**/*.yml"]));
            // They share one phone, and a flow that waits for it would seem slow.
            overrides.entry("workers").or_insert(1.into());
            if let Some(agent) = &self.agent {
                overrides.insert("plugins".to_owned(), json!({ "agent": agent }));
                let shared = overrides.entry("use").or_insert_with(|| json!({}));
                shared["agentOptions"] = wanted.clone().into();
            }
        }
        options.filters = flows.iter().map(|flow| Filter { file: flow.to_string_lossy().into_owned(), line: None }).collect();
        options.grep = options.grep.take().or_else(|| tagged(&self.include_tags));
        options.grep_invert = options.grep_invert.take().or_else(|| tagged(&self.exclude_tags));
        // Variables with this name are for flows, as they are for Maestro.
        let variables = env::vars().filter(|(name, _)| name.starts_with("MAESTRO_")).chain(self.env);
        let variables: Map<_, _> = variables.map(|(name, value)| (name, value.into())).collect();
        let app = self.app.map(|app| directory.join(app));
        let is_for_ios = app.as_ref().and_then(|app| app.extension()).is_some_and(|kind| kind == "app" || kind == "ipa");
        let phone = if is_for_ios { "ios" } else { "android" };
        let mut told = json!({ "env": variables, "platform": self.platform, "phone": phone });
        if let Some(app) = app {
            told["app"] = app.to_string_lossy().into();
        }
        if self.agent.is_some() {
            told["agent"] = wanted.into();
        }
        if let Some(device) = self.device.first() {
            told["device"] = device.as_str().into();
        }
        options.env.insert("EVERYTEST_MAESTRO".to_owned(), told.to_string());
        // The place of a flow does not say which others make up its workspace.
        options.again.others = None;
    }
}

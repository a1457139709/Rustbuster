use clap::{ArgAction, Parser, ValueEnum};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum HttpMethod {
    Get,
    Head,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Parser)]
#[command(
    name = "rustbuster",
    version,
    about = "A fast async directory scanner written in Rust"
)]
pub struct Cli {
    #[arg(long)]
    pub config: Option<PathBuf>,

    #[arg(short, long)]
    pub url: Option<String>,

    #[arg(short, long)]
    pub wordlist: Option<PathBuf>,

    #[arg(short = 'X', long, value_enum)]
    pub method: Option<HttpMethod>,

    #[arg(short = 't', long = "threads")]
    pub threads: Option<usize>,

    #[arg(long)]
    pub timeout: Option<u64>,

    #[arg(long)]
    pub retries: Option<usize>,

    #[arg(short = 'H', long = "header", action = ArgAction::Append)]
    pub headers: Vec<String>,

    #[arg(short = 'a', long = "user-agent")]
    pub user_agent: Option<String>,

    #[arg(short = 's', long = "status", value_delimiter = ',')]
    pub status: Vec<u16>,

    #[arg(long = "exclude-status", value_delimiter = ',')]
    pub exclude_status: Vec<u16>,

    #[arg(short = 'x', long = "extensions", value_delimiter = ',')]
    pub extensions: Vec<String>,

    #[arg(long = "no-color", action = ArgAction::SetTrue)]
    pub no_color: bool,

    #[arg(short = 'k', long = "insecure", action = ArgAction::SetTrue)]
    pub insecure: bool,

    #[arg(short = 'r', long = "follow-redirects", action = ArgAction::SetTrue)]
    pub follow_redirects: bool,

    #[arg(short, long)]
    pub output: Option<PathBuf>,

    #[arg(short = 'v', long = "verbose", action = ArgAction::Count)]
    pub verbose: u8,

    #[arg(short = 'q', long = "quiet", action = ArgAction::SetTrue)]
    pub quiet: bool,

    #[arg(long = "show-length", action = ArgAction::SetTrue)]
    pub show_length: bool,

    #[arg(long, action = ArgAction::SetTrue)]
    pub baseline: bool,
}

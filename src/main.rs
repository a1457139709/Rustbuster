use anyhow::Result;
use clap::Parser;

use rustbuster::cli::Cli;
use rustbuster::run;

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    run(cli).await
}

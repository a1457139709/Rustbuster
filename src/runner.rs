use crate::cli::Cli;
use crate::config::AppConfig;
use crate::output::{emit_report, print_banner, print_config_summary};
use crate::scanner::{build_client, scan};
use crate::wordlist::load_targets;
use anyhow::{Context, Result};
use log::{debug, info};
use std::sync::Arc;

pub async fn run(cli: Cli) -> Result<()> {
    let config = AppConfig::from_cli(cli)?;
    init_logger(config.log_level);
    debug!("resolved config: {config:#?}");

    let targets = load_targets(&config).context("failed to prepare scan targets")?;
    let client = build_client(&config)
        .await
        .context("failed to build HTTP client")?;

    print_banner(&config);
    print_config_summary(&config, targets.len());
    info!(
        "starting scan against {} with {} paths",
        config.base_url,
        targets.len()
    );

    let report = scan(client, Arc::new(config.clone()), targets).await;
    emit_report(&report, &config)
}

fn init_logger(level: log::LevelFilter) {
    let mut builder = env_logger::Builder::new();
    builder.filter_level(level);

    if std::env::var_os("RUST_LOG").is_some() {
        builder.parse_default_env();
    }

    let _ = builder.try_init();
}

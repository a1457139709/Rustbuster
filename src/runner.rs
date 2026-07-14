use crate::cli::Cli;
use crate::config::AppConfig;
use crate::output::{ProgressRenderer, emit_report, print_banner, print_config_summary, print_hit};
use crate::scanner::{ScanEvent, build_client, scan};
use crate::wordlist::load_targets;
use anyhow::{Context, Result};
use log::{debug, info};
use std::sync::Arc;
use std::time::Instant;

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

    let total_targets = targets.len();
    let mut progress = ProgressRenderer::new(&config, total_targets);
    let started_at = Instant::now();
    let mut completed = 0_usize;

    progress.render(0, started_at, true)?;

    let report = scan(client, Arc::new(config.clone()), targets, |event| {
        completed += 1;

        if let ScanEvent::Hit(hit) = event {
            progress.clear()?;
            print_hit(hit, &config)?;
        }

        progress.render(completed, started_at, false)
    })
    .await?;

    progress.finish(completed, started_at)?;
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

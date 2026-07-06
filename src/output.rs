use crate::config::AppConfig;
use crate::scanner::{Hit, ScanReport};
use anyhow::{Context, Result};
use colorful::{Color, Colorful};
use itertools::Itertools;
use std::fs::File;
use std::io::{BufWriter, Write};

pub fn print_banner(config: &AppConfig) {
    if config.quiet {
        return;
    }

    let banner = r"____            __  __               __            
/ __ \__  ______/ /_/ /_  __  _______/ /____  _____
/ /_/ / / / / __  / __ \/ / / / ___/ __/ _ \/ ___/
/ _, _/ /_/ / /_/ / /_/ / /_/ (__  ) /_/  __/ /    
/_/ |_|\__,_/\__,_/_.___/\__,_/____/\__/\___/_/     ";

    if config.no_color {
        println!("{banner}");
    } else {
        println!("{}", banner.gradient(Color::Cyan).bold());
    }
}

pub fn print_config_summary(config: &AppConfig, prepared_targets: usize) {
    if config.quiet {
        return;
    }

    let summary = format_config_summary(config, prepared_targets);

    if config.no_color {
        eprintln!("{summary}");
    } else {
        let mut lines = summary.lines();
        if let Some(title) = lines.next() {
            eprintln!("{}", title.color(Color::Magenta).bold());
        }

        for line in lines {
            eprintln!("{line}");
        }
    }
}

pub fn emit_report(report: &ScanReport, config: &AppConfig) -> Result<()> {
    let lines = report
        .hits
        .iter()
        .sorted_by(|left, right| left.path.cmp(&right.path))
        .map(|hit| format_hit(hit, config, false))
        .collect_vec();

    for line in &lines {
        println!("{line}");
    }

    if let Some(path) = &config.output {
        let file = File::create(path)
            .with_context(|| format!("failed to create output file `{}`", path.display()))?;
        let mut writer = BufWriter::new(file);

        for hit in report
            .hits
            .iter()
            .sorted_by(|left, right| left.path.cmp(&right.path))
        {
            writeln!(writer, "{}", format_hit(hit, config, true))
                .with_context(|| format!("failed to write output file `{}`", path.display()))?;
        }
    }

    if !config.quiet {
        print_summary(report);
    }

    Ok(())
}

fn print_summary(report: &ScanReport) {
    let summary = format!(
        "attempted={} hits={} filtered={} errors={}",
        report.stats.attempted, report.stats.hits, report.stats.filtered, report.stats.errors
    );
    println!("{summary}");
}

fn format_hit(hit: &Hit, config: &AppConfig, force_plain: bool) -> String {
    let status_block = format!("[{:>3}]", hit.status);
    let length_block = if config.show_length {
        format!(
            "[{:>6}]",
            hit.content_length
                .map_or_else(|| "----".to_owned(), |length| format!("{length}B"))
        )
    } else {
        String::new()
    };
    let redirect_block = hit
        .redirect_location
        .as_ref()
        .map_or_else(String::new, |location| format!(" -> {location}"));
    let line = format!(
        "{}{} {}{}",
        colorize_status(&status_block, hit.status, config, force_plain),
        if config.show_length {
            format!(" {length_block}")
        } else {
            String::new()
        },
        hit.path,
        redirect_block
    );

    line
}

fn colorize_status(
    status_block: &str,
    status: u16,
    config: &AppConfig,
    force_plain: bool,
) -> String {
    if config.no_color || force_plain {
        return status_block.to_owned();
    }

    let color = match status {
        200..=299 => Color::Green,
        300..=399 => Color::Blue,
        400..=499 => Color::Yellow,
        _ => Color::Red,
    };

    status_block.color(color).bold().to_string()
}

fn format_config_summary(config: &AppConfig, prepared_targets: usize) -> String {
    let include_status = config.include_status.iter().join(",");
    let exclude_status = if config.exclude_status.is_empty() {
        "-".to_owned()
    } else {
        config.exclude_status.iter().join(",")
    };
    let extensions = if config.extensions.is_empty() {
        "-".to_owned()
    } else {
        config.extensions.iter().join(",")
    };
    let output = config
        .output
        .as_ref()
        .map_or_else(|| "-".to_owned(), |path| path.display().to_string());

    format!(
        concat!(
            "== Effective configuration ==\n",
            "  target: {}\n",
            "  wordlist: {}\n",
            "  method: {:?}\n",
            "  threads: {}\n",
            "  timeout_ms: {}\n",
            "  retries: {}\n",
            "  prepared_targets: {}\n",
            "  include_status: {}\n",
            "  exclude_status: {}\n",
            "  extensions: {}\n",
            "  headers: {}\n",
            "  follow_redirects: {}\n",
            "  insecure: {}\n",
            "  show_length: {}\n",
            "  baseline: {}\n",
            "  output: {}"
        ),
        config.base_url,
        config.wordlist.display(),
        config.method,
        config.concurrency,
        config.timeout.as_millis(),
        config.retries,
        prepared_targets,
        include_status,
        exclude_status,
        extensions,
        config.headers.len(),
        config.follow_redirects,
        config.insecure,
        config.show_length,
        config.baseline,
        output
    )
}

#[cfg(test)]
mod tests {
    use super::format_config_summary;
    use crate::cli::HttpMethod;
    use crate::config::AppConfig;
    use reqwest::header::HeaderMap;
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::time::Duration;
    use url::Url;

    #[test]
    fn config_summary_contains_effective_values() {
        let config = AppConfig {
            base_url: Url::parse("https://example.com/").expect("url should parse"),
            wordlist: PathBuf::from("wordlists/common.txt"),
            method: HttpMethod::Get,
            concurrency: 50,
            timeout: Duration::from_secs(5),
            retries: 1,
            headers: HeaderMap::new(),
            user_agent: "Rustbuster/0.1".to_owned(),
            include_status: BTreeSet::from([200_u16, 403_u16]),
            exclude_status: BTreeSet::from([404_u16]),
            extensions: vec!["php".to_owned(), "txt".to_owned()],
            insecure: false,
            follow_redirects: true,
            quiet: false,
            no_color: true,
            show_length: true,
            baseline: true,
            output: Some(PathBuf::from("results.txt")),
            log_level: log::LevelFilter::Info,
        };

        let summary = format_config_summary(&config, 1234);

        assert!(summary.contains("== Effective configuration =="));
        assert!(summary.contains("target: https://example.com/"));
        assert!(summary.contains("wordlist: wordlists/common.txt"));
        assert!(summary.contains("threads: 50"));
        assert!(summary.contains("timeout_ms: 5000"));
        assert!(summary.contains("prepared_targets: 1234"));
        assert!(summary.contains("include_status: 200,403"));
        assert!(summary.contains("exclude_status: 404"));
        assert!(summary.contains("extensions: php,txt"));
        assert!(summary.contains("follow_redirects: true"));
        assert!(summary.contains("baseline: true"));
        assert!(summary.contains("output: results.txt"));
    }
}

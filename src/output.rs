use crate::cli::HttpMethod;
use crate::config::AppConfig;
use crate::scanner::{Hit, ScanReport};
use anyhow::{Context, Result};
use colorful::{Color, Colorful};
use itertools::Itertools;
use std::cmp::Ordering;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::time::{Duration, Instant};

pub fn print_banner(config: &AppConfig) {
    if config.quiet {
        return;
    }

    let banner = r"____            __  __               __            
/ __ \__  ______/ /_/ /_  __  _______/ /____  _____
/ /_/ / / / / __  / __ \/ / / / ___/ __/ _ \/ ___/
/ _, _/ /_/ / /_/ / /_/ / /_/ (__  ) /_/  __/ /    
/_/ |_|\__,_/\__,_/_.___/\__,_/____/\__/\___/_/     ";

    let mut stderr = io::stderr().lock();

    if config.no_color {
        let _ = writeln!(stderr, "{banner}");
    } else {
        let _ = writeln!(stderr, "{}", banner.gradient(Color::Cyan).bold());
    }
}

pub fn print_config_summary(config: &AppConfig, prepared_targets: usize) {
    if config.quiet {
        return;
    }

    let summary = format_config_summary(config, prepared_targets);

    let mut stderr = io::stderr().lock();

    if config.no_color {
        let _ = writeln!(stderr, "{summary}");
        return;
    }

    for line in summary.lines() {
        if line.starts_with('=') {
            let _ = writeln!(stderr, "{}", line.color(Color::Magenta).bold());
            continue;
        }

        if let Some((label, value)) = line.split_once(':') {
            let styled_label = label.color(Color::Cyan).bold();
            let styled_value = colorize_summary_value(label.trim(), value.trim(), config);
            let _ = writeln!(stderr, "{styled_label}: {styled_value}");
            continue;
        }

        let _ = writeln!(stderr, "{line}");
    }
}

pub fn emit_report(report: &ScanReport, config: &AppConfig) -> Result<()> {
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

        writer
            .flush()
            .with_context(|| format!("failed to flush output file `{}`", path.display()))?;
    }

    if !config.quiet {
        print_summary(report);
    }

    Ok(())
}

pub fn print_hit(hit: &Hit, config: &AppConfig) -> Result<()> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{}", format_hit(hit, config, false))
        .context("failed to write hit to stdout")?;
    stdout.flush().context("failed to flush stdout")
}

fn print_summary(report: &ScanReport) {
    let summary = format!(
        "attempted={} hits={} filtered={} errors={}",
        report.stats.attempted, report.stats.hits, report.stats.filtered, report.stats.errors
    );
    let mut stderr = io::stderr().lock();
    let _ = writeln!(stderr, "{summary}");
}

pub fn format_hit(hit: &Hit, config: &AppConfig, force_plain: bool) -> String {
    let status_block = format!("{:<7}", hit.status);
    let method_block = format!("{:<8}", format_method(config.method));
    let lines_block = format!("{:>8}", format_metric(hit.line_count, 'l'));
    let words_block = format!("{:>8}", format_metric(hit.word_count, 'w'));
    let chars_block = format!("{:>8}", format_metric(hit.char_count, 'c'));
    let redirect_block = hit
        .redirect_location
        .as_ref()
        .map_or_else(String::new, |location| format!(" -> {location}"));

    format!(
        "{} {} {} {} {} {}{}",
        colorize_status(&status_block, hit.status, config, force_plain),
        method_block,
        lines_block,
        words_block,
        chars_block,
        hit.url,
        redirect_block
    )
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

const fn format_method(method: HttpMethod) -> &'static str {
    match method {
        HttpMethod::Get => "GET",
        HttpMethod::Head => "HEAD",
    }
}

fn format_metric(value: usize, suffix: char) -> String {
    format!("{value}{suffix}")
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
    let separator = "=".repeat(60);

    format!(
        concat!(
            "{}\n",
            "== Effective configuration ==\n",
            "{}\n",
            "  target            : {}\n",
            "  wordlist          : {}\n",
            "  method            : {:?}\n",
            "  threads           : {}\n",
            "  timeout_ms        : {}\n",
            "  retries           : {}\n",
            "  prepared_targets  : {}\n",
            "  include_status    : {}\n",
            "  exclude_status    : {}\n",
            "  extensions        : {}\n",
            "  headers           : {}\n",
            "  follow_redirects  : {}\n",
            "  insecure          : {}\n",
            "  show_length       : {}\n",
            "  baseline          : {}\n",
            "  output            : {}\n",
            "{}"
        ),
        separator,
        separator,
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
        output,
        separator
    )
}

fn colorize_summary_value(label: &str, value: &str, config: &AppConfig) -> String {
    if config.no_color {
        return value.to_owned();
    }

    match label {
        "target" => value.color(Color::Green).bold().to_string(),
        "follow_redirects" | "insecure" | "show_length" | "baseline" => colorize_bool(value),
        "output" if value != "-" => value.color(Color::Yellow).to_string(),
        _ => value.to_owned(),
    }
}

fn colorize_bool(value: &str) -> String {
    match value {
        "true" => value.color(Color::Green).bold().to_string(),
        "false" => value.color(Color::Red).bold().to_string(),
        _ => value.to_owned(),
    }
}

pub struct ProgressRenderer {
    enabled: bool,
    base_url: String,
    total: usize,
    last_len: usize,
    last_draw: Option<Instant>,
}

impl ProgressRenderer {
    const BAR_WIDTH: usize = 20;
    const REFRESH_INTERVAL: Duration = Duration::from_millis(125);

    pub fn new(config: &AppConfig, total: usize) -> Self {
        Self {
            enabled: !config.quiet,
            base_url: config.base_url.to_string(),
            total,
            last_len: 0,
            last_draw: None,
        }
    }

    pub fn render(&mut self, completed: usize, started_at: Instant, force: bool) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }

        if !force
            && self
                .last_draw
                .is_some_and(|last| last.elapsed() < Self::REFRESH_INTERVAL)
        {
            return Ok(());
        }

        let elapsed = started_at.elapsed();
        let line = format_progress_line(completed, self.total, elapsed, &self.base_url);
        let mut stderr = io::stderr().lock();
        write!(stderr, "\r{line}")?;

        if self.last_len > line.len() {
            write!(stderr, "{}", " ".repeat(self.last_len - line.len()))?;
            write!(stderr, "\r{line}")?;
        }

        stderr.flush()?;
        self.last_len = line.len();
        self.last_draw = Some(Instant::now());

        Ok(())
    }

    pub fn clear(&mut self) -> Result<()> {
        if !self.enabled || self.last_len == 0 {
            return Ok(());
        }

        let mut stderr = io::stderr().lock();
        write!(stderr, "\r{}\r", " ".repeat(self.last_len))?;
        stderr.flush()?;
        self.last_len = 0;
        self.last_draw = None;
        Ok(())
    }

    pub fn finish(&mut self, completed: usize, started_at: Instant) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }

        self.render(completed, started_at, true)?;
        let mut stderr = io::stderr().lock();
        writeln!(stderr)?;
        stderr.flush()?;
        self.last_len = 0;
        Ok(())
    }
}

fn format_progress_line(
    completed: usize,
    total: usize,
    elapsed: Duration,
    base_url: &str,
) -> String {
    let progress_bar = render_progress_bar(completed, total, ProgressRenderer::BAR_WIDTH);
    let rate = average_rate(completed, elapsed);

    format!(
        "{progress_bar} - {} {completed}/{total} {rate}/s {base_url}",
        format_elapsed(elapsed)
    )
}

fn render_progress_bar(completed: usize, total: usize, width: usize) -> String {
    if width == 0 {
        return "[]".to_owned();
    }

    if total == 0 {
        return format!("[{}]", "=".repeat(width));
    }

    if completed >= total {
        return format!("[{}]", "=".repeat(width));
    }

    let filled = completed.saturating_mul(width) / total;
    let mut bar = String::with_capacity(width + 2);
    bar.push('[');

    for index in 0..width {
        let ch = match index.cmp(&filled) {
            Ordering::Less => '=',
            Ordering::Equal => '>',
            Ordering::Greater => '-',
        };
        bar.push(ch);
    }

    bar.push(']');
    bar
}

fn average_rate(completed: usize, elapsed: Duration) -> usize {
    let elapsed_millis = elapsed.as_millis();
    let completed = completed as u128;
    let rounded = completed
        .saturating_mul(1000)
        .saturating_add(elapsed_millis / 2)
        .checked_div(elapsed_millis)
        .unwrap_or(completed);

    usize::try_from(rounded).unwrap_or(usize::MAX)
}

fn format_elapsed(elapsed: Duration) -> String {
    let total_seconds = elapsed.as_secs();

    if total_seconds >= 3600 {
        let hours = total_seconds / 3600;
        let minutes = (total_seconds % 3600) / 60;
        let seconds = total_seconds % 60;
        format!("{hours:02}h{minutes:02}m{seconds:02}s")
    } else if total_seconds >= 60 {
        let minutes = total_seconds / 60;
        let seconds = total_seconds % 60;
        format!("{minutes:02}m{seconds:02}s")
    } else {
        format!("{total_seconds}s")
    }
}

#[cfg(test)]
mod tests {
    use super::{format_config_summary, format_hit, format_progress_line};
    use crate::cli::HttpMethod;
    use crate::config::AppConfig;
    use crate::scanner::Hit;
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

        assert!(summary.contains("============================================================"));
        assert!(summary.contains("== Effective configuration =="));
        assert!(summary.contains("target            : https://example.com/"));
        assert!(summary.contains("wordlist          : wordlists/common.txt"));
        assert!(summary.contains("threads           : 50"));
        assert!(summary.contains("timeout_ms        : 5000"));
        assert!(summary.contains("prepared_targets  : 1234"));
        assert!(summary.contains("include_status    : 200,403"));
        assert!(summary.contains("exclude_status    : 404"));
        assert!(summary.contains("extensions        : php,txt"));
        assert!(summary.contains("follow_redirects  : true"));
        assert!(summary.contains("baseline          : true"));
        assert!(summary.contains("output            : results.txt"));
    }

    #[test]
    fn progress_line_contains_expected_sections() {
        let line = format_progress_line(
            849,
            90_000,
            Duration::from_secs(1),
            "https://106.14.45.131/",
        );

        assert!(line.starts_with('['));
        assert!(line.contains(" - 1s "));
        assert!(line.contains("849/90000"));
        assert!(line.contains("/s https://106.14.45.131/"));
    }

    #[test]
    fn hit_line_uses_feroxbuster_like_layout() {
        let config = AppConfig {
            base_url: Url::parse("https://example.com/").expect("url should parse"),
            wordlist: PathBuf::from("wordlists/common.txt"),
            method: HttpMethod::Get,
            concurrency: 50,
            timeout: Duration::from_secs(5),
            retries: 1,
            headers: HeaderMap::new(),
            user_agent: "Rustbuster/0.1".to_owned(),
            include_status: BTreeSet::from([200_u16]),
            exclude_status: BTreeSet::new(),
            extensions: Vec::new(),
            insecure: false,
            follow_redirects: false,
            quiet: false,
            no_color: true,
            show_length: true,
            baseline: false,
            output: None,
            log_level: log::LevelFilter::Info,
        };
        let hit = Hit {
            path: "/zentao/".to_owned(),
            url: "https://mapi.ahtv.cn/zentao/".to_owned(),
            status: 429,
            content_length: Some(162),
            line_count: 7,
            word_count: 13,
            char_count: 162,
            redirect_location: None,
            elapsed: Duration::from_millis(50),
        };

        let line = format_hit(&hit, &config, true);

        assert!(line.contains("429"));
        assert!(line.contains("GET"));
        assert!(line.contains("7l"));
        assert!(line.contains("13w"));
        assert!(line.contains("162c"));
        assert!(line.ends_with("https://mapi.ahtv.cn/zentao/"));
    }
}

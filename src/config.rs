use crate::cli::{Cli, HttpMethod};
use anyhow::{Context, Result, anyhow, bail};
use itertools::{Itertools, chain};
use log::LevelFilter;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use url::Url;

const DEFAULT_INCLUDE_STATUSES: [u16; 8] = [200, 204, 301, 302, 307, 308, 401, 403];
const DEFAULT_CONFIG_FILES: [&str; 2] = ["rustbuster-config.toml", "rustbuster.toml"];
const DEFAULT_THREADS: usize = 50;
const DEFAULT_TIMEOUT_MS: u64 = 5000;
const DEFAULT_RETRIES: usize = 1;
const DEFAULT_USER_AGENT: &str = "Rustbuster/0.1";
const DEFAULT_WORDLIST_CANDIDATES: [&str; 2] = ["wordlists/common.txt", "common.txt"];

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(transparent)]
struct FileHeaders(BTreeMap<String, String>);

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct FileConfig {
    url: Option<String>,
    wordlist: Option<PathBuf>,
    method: Option<HttpMethod>,
    threads: Option<usize>,
    timeout: Option<u64>,
    retries: Option<usize>,
    headers: FileHeaders,
    user_agent: Option<String>,
    status: Vec<u16>,
    exclude_status: Vec<u16>,
    extensions: Vec<String>,
    no_color: Option<bool>,
    insecure: Option<bool>,
    follow_redirects: Option<bool>,
    output: Option<PathBuf>,
    verbose: Option<u8>,
    quiet: Option<bool>,
    show_length: Option<bool>,
    baseline: Option<bool>,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug)]
pub struct AppConfig {
    pub base_url: Url,
    pub wordlist: PathBuf,
    pub method: HttpMethod,
    pub concurrency: usize,
    pub timeout: Duration,
    pub retries: usize,
    pub headers: HeaderMap,
    pub user_agent: String,
    pub include_status: BTreeSet<u16>,
    pub exclude_status: BTreeSet<u16>,
    pub extensions: Vec<String>,
    pub insecure: bool,
    pub follow_redirects: bool,
    pub quiet: bool,
    pub no_color: bool,
    pub show_length: bool,
    pub baseline: bool,
    pub output: Option<PathBuf>,
    pub log_level: LevelFilter,
}

impl AppConfig {
    pub fn from_cli(cli: Cli) -> Result<Self> {
        let file_config = load_file_config(cli.config.as_deref())?;

        let concurrency = cli
            .threads
            .or(file_config.threads)
            .unwrap_or(DEFAULT_THREADS);
        if concurrency == 0 {
            bail!("--threads must be greater than 0");
        }

        let base_url =
            normalize_base_url(&cli.url.or(file_config.url).context(
                "missing target URL, use --url or set `url` in rustbuster-config.toml",
            )?)?;
        let wordlist = cli
            .wordlist
            .or(file_config.wordlist)
            .or_else(discover_default_wordlist_path)
            .context(
                "missing wordlist, use --wordlist, set `wordlist` in rustbuster-config.toml, or place `wordlists/common.txt` next to the binary/current directory",
            )?;
        let method = cli.method.or(file_config.method).unwrap_or(HttpMethod::Get);
        let timeout = Duration::from_millis(
            cli.timeout
                .or(file_config.timeout)
                .unwrap_or(DEFAULT_TIMEOUT_MS),
        );
        let retries = cli
            .retries
            .or(file_config.retries)
            .unwrap_or(DEFAULT_RETRIES);
        let headers = parse_headers(&pick_headers(cli.headers, file_config.headers))?;
        let user_agent = cli
            .user_agent
            .or(file_config.user_agent)
            .unwrap_or_else(|| DEFAULT_USER_AGENT.to_owned());

        let raw_include_status = pick_vec(cli.status, file_config.status);
        let include_status = if raw_include_status.is_empty() {
            DEFAULT_INCLUDE_STATUSES.into_iter().collect()
        } else {
            raw_include_status.into_iter().collect()
        };
        let exclude_status = pick_vec(cli.exclude_status, file_config.exclude_status)
            .into_iter()
            .collect();
        let extensions = pick_vec(cli.extensions, file_config.extensions)
            .into_iter()
            .map(|extension| extension.trim().trim_start_matches('.').to_owned())
            .filter(|extension| !extension.is_empty())
            .unique()
            .collect_vec();
        let quiet = pick_flag(cli.quiet, file_config.quiet);
        let no_color = pick_flag(cli.no_color, file_config.no_color);
        let show_length = pick_flag(cli.show_length, file_config.show_length);
        let baseline = pick_flag(cli.baseline, file_config.baseline);
        let insecure = pick_flag(cli.insecure, file_config.insecure);
        let follow_redirects = pick_flag(cli.follow_redirects, file_config.follow_redirects);
        let verbose = if cli.verbose > 0 {
            cli.verbose
        } else {
            file_config.verbose.unwrap_or(0)
        };

        Ok(Self {
            base_url,
            wordlist,
            method,
            concurrency,
            timeout,
            retries,
            headers,
            user_agent,
            include_status,
            exclude_status,
            extensions,
            insecure,
            follow_redirects,
            quiet,
            no_color,
            show_length,
            baseline,
            output: cli.output.or(file_config.output),
            log_level: derive_log_level(verbose, quiet),
        })
    }

    pub fn should_include_status(&self, status: u16) -> bool {
        if self.exclude_status.contains(&status) {
            return false;
        }

        let include_status = if self.include_status.is_empty() {
            DEFAULT_INCLUDE_STATUSES.as_slice()
        } else {
            &[]
        };

        if include_status.is_empty() {
            self.include_status.contains(&status)
        } else {
            include_status.contains(&status)
        }
    }
}

fn load_file_config(path: Option<&Path>) -> Result<FileConfig> {
    let path = path.map_or_else(discover_default_config_path, |path| {
        Some(path.to_path_buf())
    });

    let Some(path) = path else {
        return Ok(FileConfig::default());
    };

    let raw = fs::read_to_string(&path)
        .with_context(|| format!("failed to read config file `{}`", path.display()))?;

    toml::from_str(&raw)
        .with_context(|| format!("failed to parse config file `{}`", path.display()))
}

fn discover_default_config_path() -> Option<PathBuf> {
    let executable_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let current_dir = std::env::current_dir().ok();

    chain!(
        executable_dir
            .into_iter()
            .flat_map(default_config_candidates),
        current_dir.into_iter().flat_map(default_config_candidates)
    )
    .unique()
    .find(|path| path.is_file())
}

fn discover_default_wordlist_path() -> Option<PathBuf> {
    let executable_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let current_dir = std::env::current_dir().ok();

    chain!(
        executable_dir
            .into_iter()
            .flat_map(default_wordlist_candidates),
        current_dir
            .into_iter()
            .flat_map(default_wordlist_candidates)
    )
    .unique()
    .find(|path| path.is_file())
}

fn default_config_candidates(directory: PathBuf) -> impl Iterator<Item = PathBuf> {
    DEFAULT_CONFIG_FILES
        .iter()
        .map(move |file_name| directory.join(file_name))
}

fn default_wordlist_candidates(directory: PathBuf) -> impl Iterator<Item = PathBuf> {
    DEFAULT_WORDLIST_CANDIDATES
        .iter()
        .map(move |file_name| directory.join(file_name))
}

const fn derive_log_level(verbose: u8, quiet: bool) -> LevelFilter {
    if quiet {
        return LevelFilter::Error;
    }

    match verbose {
        0 => LevelFilter::Info,
        1 => LevelFilter::Debug,
        _ => LevelFilter::Trace,
    }
}

fn pick_flag(cli: bool, file: Option<bool>) -> bool {
    if cli { true } else { file.unwrap_or(false) }
}

fn pick_vec<T>(cli: Vec<T>, file: Vec<T>) -> Vec<T> {
    if cli.is_empty() { file } else { cli }
}

fn pick_headers(cli: Vec<String>, file: FileHeaders) -> Vec<String> {
    if cli.is_empty() {
        file.0
            .into_iter()
            .map(|(name, value)| format!("{name}: {value}"))
            .collect()
    } else {
        cli
    }
}

fn normalize_base_url(raw: &str) -> Result<Url> {
    let mut url = Url::parse(raw).with_context(|| format!("failed to parse target URL: {raw}"))?;

    if url.scheme() != "http" && url.scheme() != "https" {
        bail!("target URL must use http or https");
    }

    if url.host_str().is_none() {
        bail!("target URL must include a host");
    }

    if !url.path().ends_with('/') {
        let normalized = format!("{}/", url.path());
        url.set_path(&normalized);
    }

    Ok(url)
}

fn parse_headers(headers: &[String]) -> Result<HeaderMap> {
    headers.iter().try_fold(HeaderMap::new(), |mut map, raw| {
        let (name, value) = raw
            .split_once(':')
            .ok_or_else(|| anyhow!("invalid header format `{raw}`, expected `Key: Value`"))?;

        let name = HeaderName::from_bytes(name.trim().as_bytes())
            .with_context(|| format!("invalid header name in `{raw}`"))?;
        let value = HeaderValue::from_str(value.trim())
            .with_context(|| format!("invalid header `{raw}`"))?;

        map.insert(name, value);
        Ok(map)
    })
}

#[cfg(test)]
mod tests {
    use super::{
        AppConfig, DEFAULT_INCLUDE_STATUSES, FileConfig, load_file_config, normalize_base_url,
        parse_headers,
    };
    use crate::cli::{Cli, HttpMethod};
    use itertools::Itertools;
    use std::fs;
    use std::path::PathBuf;
    use std::time::Duration;

    #[test]
    fn normalize_base_url_appends_trailing_slash() {
        let url = normalize_base_url("https://example.com/admin").expect("url should parse");
        assert_eq!(url.as_str(), "https://example.com/admin/");
    }

    #[test]
    fn parse_headers_accepts_key_value_pairs() {
        let headers = parse_headers(&["X-Test: ok".to_owned()]).expect("header should parse");
        assert_eq!(headers["x-test"], "ok");
    }

    #[test]
    fn config_rejects_zero_threads() {
        let cli = Cli {
            config: None,
            url: Some("https://example.com".to_owned()),
            wordlist: Some(PathBuf::from("words.txt")),
            method: Some(HttpMethod::Get),
            threads: Some(0),
            timeout: Some(1000),
            retries: Some(0),
            headers: Vec::new(),
            user_agent: Some("Rustbuster/0.1".to_owned()),
            status: Vec::new(),
            exclude_status: Vec::new(),
            extensions: Vec::new(),
            no_color: false,
            insecure: false,
            follow_redirects: false,
            output: None,
            verbose: 0,
            quiet: false,
            show_length: false,
            baseline: false,
        };

        assert!(AppConfig::from_cli(cli).is_err());
    }

    #[test]
    fn config_uses_default_status_filter_when_unspecified() {
        let cli = Cli {
            config: None,
            url: Some("https://example.com".to_owned()),
            wordlist: Some(PathBuf::from("words.txt")),
            method: Some(HttpMethod::Get),
            threads: Some(10),
            timeout: Some(1000),
            retries: Some(0),
            headers: Vec::new(),
            user_agent: Some("Rustbuster/0.1".to_owned()),
            status: Vec::new(),
            exclude_status: Vec::new(),
            extensions: Vec::new(),
            no_color: false,
            insecure: false,
            follow_redirects: false,
            output: None,
            verbose: 0,
            quiet: false,
            show_length: false,
            baseline: false,
        };

        let config = AppConfig::from_cli(cli).expect("config should parse");
        assert_eq!(
            config.include_status.iter().copied().collect_vec(),
            DEFAULT_INCLUDE_STATUSES
        );
    }

    #[test]
    fn config_file_supplies_required_values() {
        let temp_dir = std::env::temp_dir().join("rustbuster-config-tests");
        fs::create_dir_all(&temp_dir).expect("temp dir should exist");

        let config_path = temp_dir.join("rustbuster-config.toml");
        fs::write(
            &config_path,
            r#"
url = "https://example.com"
wordlist = "wordlist.txt"
threads = 25
status = [200, 301]
"#,
        )
        .expect("config should be written");

        let cli = Cli {
            config: Some(config_path),
            url: None,
            wordlist: None,
            method: None,
            threads: None,
            timeout: None,
            retries: None,
            headers: Vec::new(),
            user_agent: None,
            status: Vec::new(),
            exclude_status: Vec::new(),
            extensions: Vec::new(),
            no_color: false,
            insecure: false,
            follow_redirects: false,
            output: None,
            verbose: 0,
            quiet: false,
            show_length: false,
            baseline: false,
        };

        let config = AppConfig::from_cli(cli).expect("config should load");
        assert_eq!(config.base_url.as_str(), "https://example.com/");
        assert_eq!(config.wordlist, PathBuf::from("wordlist.txt"));
        assert_eq!(config.concurrency, 25);
        assert_eq!(
            config.include_status.iter().copied().collect_vec(),
            vec![200, 301]
        );
    }

    #[test]
    fn cli_overrides_config_file_values() {
        let temp_dir = std::env::temp_dir().join("rustbuster-config-override-tests");
        fs::create_dir_all(&temp_dir).expect("temp dir should exist");

        let config_path = temp_dir.join("rustbuster-config.toml");
        fs::write(
            &config_path,
            r#"
url = "https://from-config.example"
wordlist = "config-wordlist.txt"
threads = 25
timeout = 7000
status = [200, 301]
extensions = ["php"]
show_length = true
"#,
        )
        .expect("config should be written");

        let cli = Cli {
            config: Some(config_path),
            url: Some("https://from-cli.example".to_owned()),
            wordlist: Some(PathBuf::from("cli-wordlist.txt")),
            method: None,
            threads: Some(80),
            timeout: Some(1500),
            retries: None,
            headers: Vec::new(),
            user_agent: None,
            status: vec![403],
            exclude_status: Vec::new(),
            extensions: vec!["txt".to_owned()],
            no_color: false,
            insecure: false,
            follow_redirects: false,
            output: None,
            verbose: 0,
            quiet: false,
            show_length: false,
            baseline: false,
        };

        let config = AppConfig::from_cli(cli).expect("config should merge");
        assert_eq!(config.base_url.as_str(), "https://from-cli.example/");
        assert_eq!(config.wordlist, PathBuf::from("cli-wordlist.txt"));
        assert_eq!(config.concurrency, 80);
        assert_eq!(config.timeout, Duration::from_millis(1500));
        assert_eq!(config.extensions, vec!["txt".to_owned()]);
        assert_eq!(
            config.include_status.iter().copied().collect_vec(),
            vec![403]
        );
        assert!(config.show_length);
    }

    #[test]
    fn load_file_config_parses_optional_fields() {
        let temp_dir = std::env::temp_dir().join("rustbuster-load-file-config-tests");
        fs::create_dir_all(&temp_dir).expect("temp dir should exist");

        let config_path = temp_dir.join("rustbuster-config.toml");
        fs::write(
            &config_path,
            r#"
wordlist = "words.txt"
verbose = 2
baseline = true
[headers]
Authorization = "Bearer test"
"#,
        )
        .expect("config should be written");

        let config = load_file_config(Some(&config_path)).expect("file config should parse");
        let FileConfig {
            wordlist,
            headers,
            verbose,
            baseline,
            ..
        } = config;

        assert_eq!(wordlist, Some(PathBuf::from("words.txt")));
        assert_eq!(
            headers.0.into_iter().collect_vec(),
            vec![("Authorization".to_owned(), "Bearer test".to_owned())]
        );
        assert_eq!(verbose, Some(2));
        assert_eq!(baseline, Some(true));
    }

    #[test]
    fn load_file_config_accepts_inline_headers() {
        let temp_dir = std::env::temp_dir().join("rustbuster-inline-headers-config-tests");
        fs::create_dir_all(&temp_dir).expect("temp dir should exist");

        let config_path = temp_dir.join("rustbuster-config.toml");
        fs::write(
            &config_path,
            r#"
headers = { Authorization = "Bearer test", X-Test = "1" }
"#,
        )
        .expect("config should be written");

        let config = load_file_config(Some(&config_path)).expect("file config should parse");
        let headers = config.headers.0.into_iter().collect_vec();

        assert_eq!(
            headers,
            vec![
                ("Authorization".to_owned(), "Bearer test".to_owned()),
                ("X-Test".to_owned(), "1".to_owned())
            ]
        );
    }

    #[test]
    fn load_file_config_accepts_commented_template() {
        let temp_dir = std::env::temp_dir().join("rustbuster-commented-config-tests");
        fs::create_dir_all(&temp_dir).expect("temp dir should exist");

        let config_path = temp_dir.join("rustbuster-config.toml");
        fs::write(
            &config_path,
            r#"# wordlist = "commented-out.txt"
# threads = 5
# [headers]
# Authorization = "Bearer token"
"#,
        )
        .expect("commented config should be written");

        let config = load_file_config(Some(&config_path)).expect("commented config should parse");
        assert_eq!(config.wordlist, None);
        assert_eq!(config.threads, None);
        assert!(config.headers.0.is_empty());
    }

    #[test]
    fn config_uses_default_wordlist_when_unspecified() {
        let temp_dir = std::env::temp_dir().join("rustbuster-default-wordlist-tests");
        let wordlists_dir = temp_dir.join("wordlists");
        fs::create_dir_all(&wordlists_dir).expect("wordlists dir should exist");
        fs::write(wordlists_dir.join("common.txt"), "admin\nlogin\n")
            .expect("default wordlist should be written");

        let previous_dir = std::env::current_dir().expect("current dir should exist");
        std::env::set_current_dir(&temp_dir).expect("should change current dir");

        let cli = Cli {
            config: None,
            url: Some("https://example.com".to_owned()),
            wordlist: None,
            method: None,
            threads: None,
            timeout: None,
            retries: None,
            headers: Vec::new(),
            user_agent: None,
            status: Vec::new(),
            exclude_status: Vec::new(),
            extensions: Vec::new(),
            no_color: false,
            insecure: false,
            follow_redirects: false,
            output: None,
            verbose: 0,
            quiet: false,
            show_length: false,
            baseline: false,
        };

        let config = AppConfig::from_cli(cli).expect("config should find default wordlist");
        assert_eq!(
            config.wordlist,
            temp_dir.join("wordlists").join("common.txt")
        );

        std::env::set_current_dir(previous_dir).expect("should restore current dir");
    }
}

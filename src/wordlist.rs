use crate::config::AppConfig;
use anyhow::{Context, Result};
use itertools::{Itertools, chain, iproduct};
use std::fs::File;
use std::io::{BufRead, BufReader};
use url::Url;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScanTarget {
    pub path: String,
    pub url: Url,
}

pub fn load_targets(config: &AppConfig) -> Result<Vec<ScanTarget>> {
    let file = File::open(&config.wordlist)
        .with_context(|| format!("failed to open wordlist `{}`", config.wordlist.display()))?;
    let reader = BufReader::new(file);

    let words = reader
        .lines()
        .map(|line| line.context("failed to read wordlist line"))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.trim_start_matches('/').to_owned())
        .filter(|line| !line.is_empty())
        .unique()
        .collect_vec();

    let expanded = if config.extensions.is_empty() {
        words
    } else {
        chain!(
            words.iter().cloned(),
            iproduct!(words.iter(), config.extensions.iter())
                .map(|(word, extension)| format!("{word}.{extension}"))
        )
        .unique()
        .collect_vec()
    };

    expanded
        .into_iter()
        .map(|entry| {
            let path = format!("/{}", entry.trim_start_matches('/'));
            let url = config
                .base_url
                .join(entry.trim_start_matches('/'))
                .with_context(|| format!("failed to build URL for path `{entry}`"))?;

            Ok(ScanTarget { path, url })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::load_targets;
    use crate::cli::HttpMethod;
    use crate::config::AppConfig;
    use reqwest::header::HeaderMap;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::PathBuf;
    use std::time::Duration;
    use url::Url;

    #[test]
    fn load_targets_expands_extensions() {
        let temp_dir = std::env::temp_dir().join("rustbuster-tests");
        fs::create_dir_all(&temp_dir).expect("temp dir should exist");

        let wordlist = temp_dir.join("words.txt");
        fs::write(&wordlist, "admin\n# comment\nlogin\n").expect("wordlist should be written");

        let config = AppConfig {
            base_url: Url::parse("https://example.com/base/").expect("url should parse"),
            wordlist,
            method: HttpMethod::Get,
            concurrency: 10,
            timeout: Duration::from_secs(1),
            retries: 0,
            headers: HeaderMap::new(),
            user_agent: "ua".to_owned(),
            include_status: BTreeSet::new(),
            exclude_status: BTreeSet::new(),
            extensions: vec!["php".to_owned()],
            insecure: false,
            follow_redirects: false,
            quiet: false,
            no_color: true,
            show_length: false,
            baseline: false,
            output: None,
            log_level: log::LevelFilter::Info,
        };

        let paths = load_targets(&config)
            .expect("targets should load")
            .into_iter()
            .map(|target| target.path)
            .collect::<Vec<_>>();

        assert_eq!(
            paths,
            vec![
                "/admin".to_owned(),
                "/login".to_owned(),
                "/admin.php".to_owned(),
                "/login.php".to_owned()
            ]
        );
    }

    #[allow(clippy::needless_pass_by_value)]
    fn _keep_pathbuf(_path: PathBuf) {}
}

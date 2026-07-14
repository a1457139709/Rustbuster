use crate::cli::HttpMethod;
use crate::config::AppConfig;
use crate::wordlist::ScanTarget;
use anyhow::Result;
use futures::stream::{self, StreamExt};
use log::{debug, trace, warn};
use reqwest::header::LOCATION;
use reqwest::{Client, Response, StatusCode};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Baseline {
    pub status: u16,
    pub content_length: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hit {
    pub path: String,
    pub url: String,
    pub status: u16,
    pub content_length: Option<u64>,
    pub line_count: usize,
    pub word_count: usize,
    pub char_count: usize,
    pub redirect_location: Option<String>,
    pub elapsed: Duration,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestError {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct ScanStats {
    pub attempted: usize,
    pub hits: usize,
    pub filtered: usize,
    pub errors: usize,
}

#[derive(Debug, Default)]
pub struct ScanReport {
    pub hits: Vec<Hit>,
    pub stats: ScanStats,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScanEvent {
    Hit(Hit),
    Filtered,
    Error(RequestError),
}

enum ScanOutcome {
    Hit(Hit),
    Filtered,
    Error(RequestError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ResponseMetrics {
    status: u16,
    content_length: Option<u64>,
    line_count: usize,
    word_count: usize,
    char_count: usize,
    redirect_location: Option<String>,
}

pub async fn build_client(config: &AppConfig) -> anyhow::Result<Client> {
    let redirect_policy = if config.follow_redirects {
        reqwest::redirect::Policy::limited(10)
    } else {
        reqwest::redirect::Policy::none()
    };

    reqwest::Client::builder()
        .danger_accept_invalid_certs(config.insecure)
        .default_headers(config.headers.clone())
        .redirect(redirect_policy)
        .timeout(config.timeout)
        .user_agent(config.user_agent.clone())
        .build()
        .map_err(Into::into)
}

pub async fn detect_baseline(client: &Client, config: &AppConfig) -> Option<Baseline> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let random_path = format!("rustbuster-baseline-{now}");
    let url = config.base_url.join(&random_path).ok()?;

    match send_request(client, config, &url).await {
        Ok(response) => {
            let status = response.status().as_u16();
            let content_length = response.content_length();
            debug!("baseline response status={status}, content_length={content_length:?}");

            Some(Baseline {
                status,
                content_length,
            })
        }
        Err(error) => {
            warn!("baseline detection failed: {error}");
            None
        }
    }
}

pub async fn scan<F>(
    client: Client,
    config: Arc<AppConfig>,
    targets: Vec<ScanTarget>,
    mut on_event: F,
) -> Result<ScanReport>
where
    F: FnMut(&ScanEvent) -> Result<()>,
{
    let baseline = if config.baseline {
        detect_baseline(&client, &config).await
    } else {
        None
    };

    let mut stream = stream::iter(targets.into_iter().map(|target| {
        let client = client.clone();
        let config = Arc::clone(&config);
        let baseline = baseline.clone();

        async move { scan_target(&client, &config, baseline.as_ref(), target).await }
    }))
    .buffer_unordered(config.concurrency);

    let mut report = ScanReport::default();

    while let Some(outcome) = stream.next().await {
        report.stats.attempted += 1;

        match outcome {
            ScanOutcome::Hit(hit) => {
                report.stats.hits += 1;
                let event = ScanEvent::Hit(hit.clone());
                report.hits.push(hit);
                on_event(&event)?;
            }
            ScanOutcome::Filtered => {
                report.stats.filtered += 1;
                on_event(&ScanEvent::Filtered)?;
            }
            ScanOutcome::Error(error) => {
                report.stats.errors += 1;
                debug!("request failed for {}: {}", error.path, error.reason);
                let event = ScanEvent::Error(error);
                on_event(&event)?;
            }
        }
    }

    Ok(report)
}

async fn scan_target(
    client: &Client,
    config: &AppConfig,
    baseline: Option<&Baseline>,
    target: ScanTarget,
) -> ScanOutcome {
    trace!("scanning {}", target.url);
    let started = Instant::now();

    match send_with_retries(client, config, &target).await {
        Ok(metrics) => {
            let hit = Hit {
                path: target.path,
                url: target.url.to_string(),
                status: metrics.status,
                content_length: metrics.content_length,
                line_count: metrics.line_count,
                word_count: metrics.word_count,
                char_count: metrics.char_count,
                redirect_location: metrics.redirect_location,
                elapsed: started.elapsed(),
            };

            if !config.should_include_status(hit.status) || matches_baseline(&hit, baseline) {
                ScanOutcome::Filtered
            } else {
                ScanOutcome::Hit(hit)
            }
        }
        Err(error) => ScanOutcome::Error(RequestError {
            path: target.path,
            reason: error,
        }),
    }
}

async fn send_with_retries(
    client: &Client,
    config: &AppConfig,
    target: &ScanTarget,
) -> Result<ResponseMetrics, String> {
    let attempts = config.retries.saturating_add(1);
    let mut last_error = String::new();

    for attempt in 1..=attempts {
        match send_request(client, config, &target.url).await {
            Ok(response) => return collect_response_metrics(response, config.method).await,
            Err(error) => {
                last_error = error;

                if attempt < attempts {
                    debug!(
                        "retrying {} ({attempt}/{attempts}) after error: {last_error}",
                        target.path
                    );
                }
            }
        }
    }

    Err(last_error)
}

async fn send_request(
    client: &Client,
    config: &AppConfig,
    url: &reqwest::Url,
) -> Result<Response, String> {
    let request = match config.method {
        HttpMethod::Get => client.get(url.clone()),
        HttpMethod::Head => client.head(url.clone()),
    };

    request.send().await.map_err(|error| error.to_string())
}

fn parse_redirect(response: &Response) -> Option<String> {
    if !is_redirect(response.status()) {
        return None;
    }

    response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned)
}

fn is_redirect(status: StatusCode) -> bool {
    status.is_redirection()
}

async fn collect_response_metrics(
    response: Response,
    method: HttpMethod,
) -> Result<ResponseMetrics, String> {
    let status = response.status().as_u16();
    let content_length = response.content_length();
    let redirect_location = parse_redirect(&response);

    let (line_count, word_count, char_count) = match method {
        HttpMethod::Head => (0, 0, 0),
        HttpMethod::Get => {
            let body = response.bytes().await.map_err(|error| error.to_string())?;
            calculate_body_metrics(&body)
        }
    };

    Ok(ResponseMetrics {
        status,
        content_length: content_length.or_else(|| u64::try_from(char_count).ok()),
        line_count,
        word_count,
        char_count,
        redirect_location,
    })
}

fn calculate_body_metrics(body: &[u8]) -> (usize, usize, usize) {
    if body.is_empty() {
        return (0, 0, 0);
    }

    let text = String::from_utf8_lossy(body);
    let line_count = text.lines().count();
    let word_count = text.split_whitespace().count();
    let char_count = text.chars().count();

    (line_count, word_count, char_count)
}

fn matches_baseline(hit: &Hit, baseline: Option<&Baseline>) -> bool {
    baseline.is_some_and(|baseline| {
        baseline.status == hit.status && baseline.content_length == hit.content_length
    })
}

#[cfg(test)]
mod tests {
    use super::{
        Baseline, Hit, ScanEvent, build_client, calculate_body_metrics, matches_baseline, scan,
    };
    use crate::cli::HttpMethod;
    use crate::config::AppConfig;
    use crate::wordlist::ScanTarget;
    use anyhow::Result;
    use reqwest::header::HeaderMap;
    use std::collections::BTreeSet;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::thread;
    use std::time::Duration;
    use url::Url;

    #[test]
    fn baseline_match_filters_equal_responses() {
        let hit = Hit {
            path: "/admin".to_owned(),
            url: "https://example.com/admin".to_owned(),
            status: 404,
            content_length: Some(512),
            line_count: 1,
            word_count: 1,
            char_count: 512,
            redirect_location: None,
            elapsed: Duration::from_millis(1),
        };
        let baseline = Baseline {
            status: 404,
            content_length: Some(512),
        };

        assert!(matches_baseline(&hit, Some(&baseline)));
    }

    #[test]
    fn baseline_mismatch_keeps_hit() {
        let hit = Hit {
            path: "/admin".to_owned(),
            url: "https://example.com/admin".to_owned(),
            status: 403,
            content_length: Some(512),
            line_count: 1,
            word_count: 1,
            char_count: 512,
            redirect_location: None,
            elapsed: Duration::from_millis(1),
        };
        let baseline = Baseline {
            status: 404,
            content_length: Some(512),
        };

        assert!(!matches_baseline(&hit, Some(&baseline)));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn scan_filters_not_found_by_default_and_collects_hits() {
        let (base_url, handle) = spawn_test_server(4);
        let config = test_config(base_url, false, BTreeSet::new());
        let client = build_client(&config).await.expect("client should build");
        let targets = test_targets(&config.base_url, &["admin", "login", "redirect", "missing"]);
        let events = Mutex::new(Vec::new());

        let report = scan(client, Arc::new(config), targets, |event| {
            events
                .lock()
                .expect("events lock should succeed")
                .push(event.clone());
            Result::Ok(())
        })
        .await
        .expect("scan should succeed");

        assert_eq!(report.stats.attempted, 4);
        assert_eq!(report.stats.hits, 3);
        assert_eq!(report.stats.filtered, 1);
        assert_eq!(report.stats.errors, 0);
        assert_eq!(events.lock().expect("events lock should succeed").len(), 4);
        assert_eq!(
            events
                .lock()
                .expect("events lock should succeed")
                .iter()
                .filter(|event| matches!(event, ScanEvent::Hit(_)))
                .count(),
            3
        );
        assert!(report.hits.iter().any(|hit| {
            hit.path == "/admin"
                && hit.status == 200
                && hit.line_count == 1
                && hit.word_count == 1
                && hit.char_count == 5
        }));
        assert!(report.hits.iter().any(|hit| {
            hit.path == "/login"
                && hit.status == 403
                && hit.line_count == 1
                && hit.word_count == 1
                && hit.char_count == 6
        }));
        assert!(
            report.hits.iter().any(|hit| hit.path == "/redirect"
                && hit.redirect_location.as_deref() == Some("/signin"))
        );

        handle.join().expect("server thread should join");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn baseline_filters_matching_soft_404_response() {
        let (base_url, handle) = spawn_test_server(2);
        let config = test_config(base_url, true, BTreeSet::from([404_u16]));
        let client = build_client(&config).await.expect("client should build");
        let targets = test_targets(&config.base_url, &["missing"]);

        let report = scan(client, Arc::new(config), targets, |_| Result::Ok(()))
            .await
            .expect("scan should succeed");

        assert_eq!(report.stats.attempted, 1);
        assert_eq!(report.stats.hits, 0);
        assert_eq!(report.stats.filtered, 1);
        assert_eq!(report.stats.errors, 0);

        handle.join().expect("server thread should join");
    }

    #[test]
    fn calculate_body_metrics_counts_lines_words_and_chars() {
        let metrics = calculate_body_metrics(b"hello world\nrustbuster");

        assert_eq!(metrics, (2, 3, 22));
    }

    fn spawn_test_server(expected_requests: usize) -> (Url, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener should bind");
        let address = listener.local_addr().expect("address should exist");
        let handle = thread::spawn(move || serve_requests(listener, expected_requests));
        let base_url = Url::parse(&format!("http://{address}/")).expect("base url should parse");

        (base_url, handle)
    }

    #[allow(clippy::needless_pass_by_value)]
    fn serve_requests(listener: TcpListener, expected_requests: usize) {
        for _ in 0..expected_requests {
            let (mut stream, _) = listener.accept().expect("connection should accept");
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .expect("read timeout should be set");
            handle_connection(&mut stream);
        }
    }

    fn handle_connection(stream: &mut TcpStream) {
        let mut buffer = [0_u8; 2048];
        let read = stream
            .read(&mut buffer)
            .expect("request should be readable");
        let request = String::from_utf8_lossy(&buffer[..read]);
        let request_line = request.lines().next().expect("request line should exist");
        let path = request_line
            .split_whitespace()
            .nth(1)
            .expect("path should exist");

        let response = match path {
            "/admin" => build_response(200, "OK", None, "admin"),
            "/login" => build_response(403, "Forbidden", None, "denied"),
            "/redirect" => build_response(301, "Moved Permanently", Some("/signin"), ""),
            "/signin" => build_response(200, "OK", None, "signin"),
            _ => build_response(404, "Not Found", None, "missing"),
        };

        stream
            .write_all(response.as_bytes())
            .expect("response should be writable");
        stream.flush().expect("response should flush");
    }

    fn build_response(status: u16, reason: &str, location: Option<&str>, body: &str) -> String {
        let location_header =
            location.map_or_else(String::new, |value| format!("Location: {value}\r\n"));
        format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n{location_header}\r\n{body}",
            body.len()
        )
    }

    fn test_targets(base_url: &Url, entries: &[&str]) -> Vec<ScanTarget> {
        entries
            .iter()
            .map(|entry| ScanTarget {
                path: format!("/{entry}"),
                url: base_url.join(entry).expect("target url should build"),
            })
            .collect()
    }

    fn test_config(base_url: Url, baseline: bool, include_status: BTreeSet<u16>) -> AppConfig {
        AppConfig {
            base_url,
            wordlist: std::env::temp_dir().join("wordlist.txt"),
            method: HttpMethod::Get,
            concurrency: 4,
            timeout: Duration::from_secs(2),
            retries: 0,
            headers: HeaderMap::new(),
            user_agent: "Rustbuster/0.1".to_owned(),
            include_status,
            exclude_status: BTreeSet::new(),
            extensions: Vec::new(),
            insecure: false,
            follow_redirects: false,
            quiet: false,
            no_color: true,
            show_length: true,
            baseline,
            output: None,
            log_level: log::LevelFilter::Info,
        }
    }

    #[allow(dead_code)]
    fn _keep_socket_addr(_address: SocketAddr) {}
}

//! Measure HTTP latency and throughput using Cloudflare's speed-test endpoints.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Ping,
    Download,
    Upload,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedProgress {
    pub phase: Phase,
    pub value: Option<f64>,
    pub measurements: Option<SpeedResult>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedResult {
    pub download_mbps: Option<f64>,
    pub upload_mbps: Option<f64>,
    pub ping_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub loss_pct: Option<f64>,
    pub download_bytes: Option<usize>,
    pub upload_bytes: Option<usize>,
    pub server: String,
}

const SERVER: &str = "speed.cloudflare.com";
const DOWNLOAD: &str = "https://speed.cloudflare.com/__down";
const UPLOAD: &str = "https://speed.cloudflare.com/__up";
const PINGS: usize = 6;
const DOWNLOAD_SIZES: &[usize] = &[250_000, 2_000_000, 10_000_000, 25_000_000];
const UPLOAD_SIZES: &[usize] = &[100_000, 250_000, 500_000, 1_000_000, 2_000_000, 4_000_000];

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SpeedProvider {
    Cloudflare,
    Ookla,
}

pub fn ookla_program() -> Option<std::path::PathBuf> {
    let installed = crate::engine::binaries::installed_program(&[
        "Ookla/Speedtest CLI/speedtest.exe",
        "Ookla/Speedtest/speedtest.exe",
        "Speedtest CLI/speedtest.exe",
    ]);
    installed
        .or_else(|| {
            let path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                .join("Microsoft/WinGet/Links/speedtest.exe");
            path.is_file().then_some(path)
        })
        .or_else(|| {
            let path = crate::storage::data_dir().join("tools/speedtest.exe");
            path.is_file().then_some(path)
        })
}

pub async fn run_ookla(progress: impl Fn(SpeedProgress)) -> Result<SpeedResult> {
    use tokio::io::{AsyncBufReadExt, BufReader};

    let program = ookla_program().ok_or_else(|| Error::Other("Install the official Ookla Speedtest CLI or put its speedtest.exe in the BterNet tools directory".into()))?;
    let mut child = crate::engine::process::command(&program)
        .args(["--format=jsonl", "--progress=yes"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| Error::Other("Ookla output unavailable".into()))?;
    let mut lines = BufReader::new(stdout).lines();
    let mut measured = SpeedResult {
        server: "Ookla Speedtest".into(),
        ..Default::default()
    };
    let mut report = None;
    let mut complete = false;
    while let Some(line) = lines.next_line().await? {
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        match json["type"].as_str() {
            Some("ping") => {
                measured.ping_ms = json["ping"]["latency"].as_f64().or(measured.ping_ms);
                measured.jitter_ms = json["ping"]["jitter"].as_f64().or(measured.jitter_ms);
                tick(&progress, Phase::Ping, measured.ping_ms, Some(&measured));
            }
            Some("download") | Some("upload") => {
                let download = json["type"] == "download";
                let sample = &json[if download { "download" } else { "upload" }];
                let value = sample["bandwidth"]
                    .as_f64()
                    .map(|speed| speed * 8.0 / 1_000_000.0);
                if json["progress"]
                    .as_f64()
                    .or_else(|| sample["progress"].as_f64())
                    .is_some_and(|value| value >= 1.0)
                {
                    set_ookla_transfer(&mut measured, sample, download);
                }
                tick(
                    &progress,
                    if download {
                        Phase::Download
                    } else {
                        Phase::Upload
                    },
                    value,
                    Some(&measured),
                );
            }
            Some("result") => {
                set_ookla_transfer(&mut measured, &json["download"], true);
                set_ookla_transfer(&mut measured, &json["upload"], false);
                measured.ping_ms = json["ping"]["latency"].as_f64().or(measured.ping_ms);
                measured.jitter_ms = json["ping"]["jitter"].as_f64().or(measured.jitter_ms);
                measured.loss_pct = json["packetLoss"].as_f64();
                if let Some(name) = json["server"]["name"].as_str() {
                    measured.server = name.into();
                }
                complete = true;
            }
            Some("log") => report = json["message"].as_str().map(str::to_owned).or(report),
            _ => {}
        }
    }
    if child.wait().await?.success() && complete {
        return Ok(measured);
    }
    Err(Error::Other(report.unwrap_or_else(|| {
        "Ookla did not complete. Run the official CLI once to review its first-run terms".into()
    })))
}

fn set_ookla_transfer(result: &mut SpeedResult, transfer: &serde_json::Value, download: bool) {
    let speed = transfer["bandwidth"]
        .as_f64()
        .map(|value| value * 8.0 / 1_000_000.0);
    let bytes = transfer["bytes"]
        .as_u64()
        .and_then(|value| value.try_into().ok());
    if download {
        result.download_mbps = speed;
        result.download_bytes = bytes;
    } else {
        result.upload_mbps = speed;
        result.upload_bytes = bytes;
    }
}

pub const GAUGE_MAX_MBPS: f64 = 140.0;

pub fn gauge_offset(value_mbps: f64) -> f64 {
    const CIRCUMFERENCE: f64 = 540.4;
    CIRCUMFERENCE * (1.0 - (value_mbps / GAUGE_MAX_MBPS).clamp(0.0, 1.0))
}

pub async fn run(
    socks_port: Option<u16>,
    use_windows_proxy: bool,
    progress: impl Fn(SpeedProgress),
) -> Result<SpeedResult> {
    let client = super::http::client(
        Duration::from_secs(20),
        socks_port,
        use_windows_proxy,
        reqwest::redirect::Policy::none(),
    )?;
    let mut result = SpeedResult {
        server: SERVER.into(),
        ..Default::default()
    };

    let latency = measure_ping(&client, DOWNLOAD, &mut result, &progress).await;
    let download =
        measure_download(&client, DOWNLOAD, DOWNLOAD_SIZES, &mut result, &progress).await;
    let upload = measure_upload(&client, UPLOAD, UPLOAD_SIZES, &mut result, &progress).await;
    if download.is_err() && upload.is_err() {
        latency?;
        download?;
        upload?;
    }
    Ok(result)
}

fn tick(
    progress: &impl Fn(SpeedProgress),
    phase: Phase,
    value: Option<f64>,
    measurements: Option<&SpeedResult>,
) {
    progress(SpeedProgress {
        phase,
        value,
        measurements: measurements.cloned(),
    });
}

async fn measure_ping(
    client: &reqwest::Client,
    url: &str,
    result: &mut SpeedResult,
    progress: &impl Fn(SpeedProgress),
) -> Result<()> {
    tick(progress, Phase::Ping, None, None);
    let mut pings = Vec::with_capacity(PINGS);
    let mut error = None;
    for _ in 0..PINGS {
        let start = Instant::now();
        let response = client
            .get(url)
            .query(&[("bytes", 1)])
            .timeout(Duration::from_secs(5))
            .send()
            .await;
        match response.and_then(reqwest::Response::error_for_status) {
            Ok(response) => {
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                match response.bytes().await {
                    Ok(body) if body.len() == 1 => {
                        pings.push(ms);
                        result.ping_ms = Some(median(&pings));
                        tick(progress, Phase::Ping, Some(ms), Some(result));
                    }
                    Ok(_) => error = Some("unexpected response body".into()),
                    Err(err) => error = Some(err.without_url().to_string()),
                }
            }
            Err(err) => error = Some(err.without_url().to_string()),
        }
    }

    result.loss_pct = Some((PINGS - pings.len()) as f64 * 100.0 / PINGS as f64);
    result.ping_ms = (!pings.is_empty()).then(|| median(&pings));
    if pings.len() > 1 {
        result.jitter_ms = Some(
            pings
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).abs())
                .sum::<f64>()
                / (pings.len() - 1) as f64,
        );
    }
    tick(progress, Phase::Ping, result.ping_ms, Some(result));
    result.ping_ms.map(|_| ()).ok_or_else(|| {
        Error::Other(format!(
            "Cloudflare latency: {}",
            error.as_deref().unwrap_or("no response")
        ))
    })
}

fn median(samples: &[f64]) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len() % 2 == 0 {
        (sorted[middle - 1] + sorted[middle]) / 2.0
    } else {
        sorted[middle]
    }
}

async fn measure_download(
    client: &reqwest::Client,
    url: &str,
    sizes: &[usize],
    result: &mut SpeedResult,
    progress: &impl Fn(SpeedProgress),
) -> Result<()> {
    tick(progress, Phase::Download, Some(0.0), Some(result));
    let phase_start = Instant::now();
    for &size in sizes {
        let start = Instant::now();
        match download_sample(client, url, size, start, result, progress).await {
            Ok((received, response_ms)) => {
                result.ping_ms.get_or_insert(response_ms);
                result.download_mbps = Some(mbps(received, start));
                result.download_bytes = Some(received);
                tick(
                    progress,
                    Phase::Download,
                    result.download_mbps,
                    Some(result),
                );
                if start.elapsed() >= Duration::from_secs(3)
                    || phase_start.elapsed() >= Duration::from_secs(8)
                {
                    break;
                }
            }
            Err(error) if result.download_mbps.is_none() => return Err(error),
            Err(_) => break,
        }
    }
    Ok(())
}

async fn download_sample(
    client: &reqwest::Client,
    url: &str,
    size: usize,
    start: Instant,
    result: &mut SpeedResult,
    progress: &impl Fn(SpeedProgress),
) -> Result<(usize, f64)> {
    let mut response = client
        .get(url)
        .query(&[("bytes", size)])
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(request_error)?;
    let response_ms = start.elapsed().as_secs_f64() * 1000.0;
    let mut received = 0;
    let mut last_tick = Instant::now();
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        received += chunk.len();
        if received > size {
            return Err(Error::Other(
                "Cloudflare sent more bytes than requested".into(),
            ));
        }
        if last_tick.elapsed() >= Duration::from_millis(75) {
            let current = mbps(received, start);
            result.download_mbps = Some(current);
            tick(progress, Phase::Download, Some(current), Some(result));
            last_tick = Instant::now();
        }
    }
    if received != size {
        return Err(Error::Other(
            "Cloudflare sent an incomplete download sample".into(),
        ));
    }
    Ok((received, response_ms))
}

async fn measure_upload(
    client: &reqwest::Client,
    url: &str,
    sizes: &[usize],
    result: &mut SpeedResult,
    progress: &impl Fn(SpeedProgress),
) -> Result<()> {
    tick(progress, Phase::Upload, Some(0.0), Some(result));
    let phase_start = Instant::now();
    for &size in sizes {
        let start = Instant::now();
        match upload_sample(client, url, size).await {
            Ok(()) => {
                result.upload_mbps = Some(mbps(size, start));
                result.upload_bytes = Some(size);
                tick(progress, Phase::Upload, result.upload_mbps, Some(result));
                if start.elapsed() >= Duration::from_secs(3)
                    || phase_start.elapsed() >= Duration::from_secs(8)
                {
                    break;
                }
            }
            Err(error) if result.upload_mbps.is_none() => return Err(error),
            Err(_) => break,
        }
    }
    Ok(())
}

async fn upload_sample(client: &reqwest::Client, url: &str, size: usize) -> Result<()> {
    client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
        .body(vec![0_u8; size])
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(request_error)?
        .bytes()
        .await
        .map_err(request_error)?;
    Ok(())
}

fn mbps(bytes: usize, start: Instant) -> f64 {
    bytes as f64 * 8.0 / (start.elapsed().as_secs_f64().max(0.001) * 1_000_000.0)
}

fn request_error(error: reqwest::Error) -> Error {
    Error::Other(format!("Cloudflare speed test: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gauge maths is shared with the UI; it must not drift.
    #[test]
    fn gauge_offset_matches_the_designs_formula() {
        // Empty gauge at zero.
        assert!((gauge_offset(0.0) - 540.4).abs() < 0.001);
        // Full at the design's ceiling.
        assert!(gauge_offset(140.0).abs() < 0.001);
        // Half.
        assert!((gauge_offset(70.0) - 270.2).abs() < 0.001);
    }

    #[test]
    fn the_gauge_clamps_beyond_full_scale() {
        assert_eq!(gauge_offset(500.0), 0.0);
        assert!((gauge_offset(-5.0) - 540.4).abs() < 0.001);
    }

    #[test]
    fn phases_serialize_as_the_ui_expects() {
        assert_eq!(
            serde_json::to_string(&Phase::Download).unwrap(),
            "\"download\""
        );
    }

    #[tokio::test]
    async fn results_report_completed_bytes_and_survive_a_later_error() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let responses = tokio::spawn(async move {
            for request in 0..PINGS + 3 {
                let (mut stream, _) = server.accept().await.unwrap();
                let mut data = Vec::new();
                let mut buffer = [0; 4096];
                let header_end = loop {
                    let count = stream.read(&mut buffer).await.unwrap();
                    assert_ne!(count, 0);
                    data.extend_from_slice(&buffer[..count]);
                    if let Some(index) = data.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                        break index + 4;
                    }
                };
                let headers = String::from_utf8_lossy(&data[..header_end]);
                let body_length = if request < PINGS {
                    assert!(headers.starts_with("GET /?bytes=1 "));
                    1
                } else if request == PINGS {
                    assert!(headers.starts_with("GET /?bytes=4096 "));
                    4096
                } else {
                    assert!(headers.starts_with("POST / "));
                    while data.len() < header_end + 8192 {
                        let count = stream.read(&mut buffer).await.unwrap();
                        assert_ne!(count, 0);
                        data.extend_from_slice(&buffer[..count]);
                    }
                    assert_eq!(data.len() - header_end, 8192);
                    0
                };
                let status = if request == PINGS + 2 {
                    "503 Unavailable"
                } else {
                    "200 OK"
                };
                let header = format!("HTTP/1.1 {status}\r\nContent-Length: {body_length}\r\nConnection: close\r\n\r\n");
                stream.write_all(header.as_bytes()).await.unwrap();
                stream.write_all(&vec![0; body_length]).await.unwrap();
            }
        });

        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let mut result = SpeedResult::default();
        let snapshots = std::cell::RefCell::new(Vec::new());
        let progress = |tick: SpeedProgress| {
            if let Some(measurements) = tick.measurements {
                snapshots.borrow_mut().push(measurements);
            }
        };
        measure_ping(&client, &url, &mut result, &progress)
            .await
            .unwrap();
        assert!(result.ping_ms.is_some());
        assert!(result.jitter_ms.is_some());
        assert_eq!(result.loss_pct, Some(0.0));
        measure_download(&client, &url, &[4096], &mut result, &progress)
            .await
            .unwrap();
        assert_eq!(result.download_bytes, Some(4096));
        assert!(result.download_mbps.unwrap() > 0.0);
        assert!(
            measure_upload(&client, &url, &[8192], &mut result, &progress)
                .await
                .is_ok()
        );
        assert_eq!(result.upload_bytes, Some(8192));
        assert!(result.upload_mbps.unwrap() > 0.0);
        assert!(upload_sample(&client, &url, 8192).await.is_err());
        assert_eq!(
            snapshots.borrow().last().unwrap().download_bytes,
            Some(4096)
        );
        responses.await.unwrap();
    }
}

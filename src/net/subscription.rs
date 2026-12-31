//! Downloading a subscription URL.
//!
//! A subscription is a plain HTTP endpoint that answers with a list of share
//! links — usually base64-encoded, one link per line once decoded. Parsing is
//! the frontend's job (`src/services/shareLinks.ts`); this module only fetches
//! the body, because a browser `fetch()` from the webview cannot: the response
//! carries no CORS headers, and it must be able to travel through the tunnel.
//!
//! **Through the tunnel when one is up**, for the same reason the public-IP
//! lookup does: a subscription host is very often the first thing blocked, and
//! a user who has just connected expects "update" to work — that is half the
//! reason they connected.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// A subscription response: the link list, plus what the panel says about the
/// account.
///
/// The metadata rides on HTTP headers rather than in the body — a convention
/// with no specification behind it, only near-universal adoption. Every field
/// is optional because plenty of panels send none of them, and a subscription
/// that only returns servers is still perfectly usable.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionBody {
    /// The raw response — base64 or plain links. Parsed on the frontend.
    pub body: String,
    /// `profile-title`. The panel's own name for this subscription.
    pub title: Option<String>,
    /// Bytes uploaded, from `subscription-userinfo`.
    pub upload: Option<u64>,
    /// Bytes downloaded.
    pub download: Option<u64>,
    /// Plan size in bytes. Zero means unlimited, and is normalised to `None`.
    pub total: Option<u64>,
    /// Expiry, Unix seconds. Zero means never, and is normalised to `None`.
    pub expire: Option<i64>,
    /// The panel explicitly sent expire=0.
    pub no_expiry: bool,
}

/// Longer than the public-IP timeout: this may be a slow host reached through a
/// DNS tunnel, and the user pressed a button and is watching.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Cap on the response body.
///
/// A subscription is a list of links; the largest real ones run to tens of
/// kilobytes. Without a cap, a hostile or simply wrong URL could stream until
/// memory ran out — and the paste path means the URL is whatever happened to be
/// on the clipboard.
const MAX_BYTES: usize = 2 * 1024 * 1024;

/// Fetch a subscription body.
///
/// `socks_port` is the terminal link's local SOCKS when a chain is running;
/// `None` fetches directly.
pub async fn fetch(
    url: &str,
    socks_port: Option<u16>,
    system_proxy: bool,
) -> Result<SubscriptionBody> {
    // Scheme check first, and against the parsed URL rather than the raw text.
    // The input reaches here straight from the clipboard, so `file:///` would
    // otherwise turn a paste into "read a file off my disk and parse it", and
    // `data:` into a way to smuggle configs past the same check.
    let parsed = reqwest::Url::parse(url)
        .map_err(|_| Error::Other("The subscription address is invalid".into()))?;

    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(Error::Other(format!(
            "subscription: `{}` is not an http(s) URL",
            parsed.scheme()
        )));
    }

    let https_only = parsed.scheme() == "https";
    let redirects = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 8 || (https_only && attempt.url().scheme() != "https") {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });
    let client = super::http::client(TIMEOUT, socks_port, system_proxy, redirects)?;
    let mut response = client
        .get(parsed)
        .header(reqwest::header::USER_AGENT, "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .send()
        .await
        .map_err(subscription_error)?;
    if !response.status().is_success() {
        return Err(Error::Other(format!(
            "The subscription server returned HTTP {}",
            response.status().as_u16()
        )));
    }

    // Headers first: the body read consumes the response.
    let meta = parse_headers(response.headers());

    // Refuse early when the server is honest about the size.
    if let Some(len) = response.content_length() {
        if len as usize > MAX_BYTES {
            return Err(Error::Other(format!(
                "subscription: response is {len} bytes, over the {MAX_BYTES} limit"
            )));
        }
    }

    // Read in chunks rather than `.text()`, so a server that sends no
    // `Content-Length` cannot stream past the cap either.
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(subscription_error)? {
        if body.len() + chunk.len() > MAX_BYTES {
            return Err(Error::Other(format!(
                "subscription: response is over the {MAX_BYTES} byte limit"
            )));
        }
        body.extend_from_slice(&chunk);
    }

    if body.is_empty() {
        return Err(Error::Other("subscription: the response was empty".into()));
    }

    // Lossy on purpose. A body that is base64 with one stray byte is still a
    // usable list of links, and failing the whole import over it would leave
    // the user with no way forward and no idea why.
    Ok(SubscriptionBody {
        body: String::from_utf8_lossy(&body).into_owned(),
        ..meta
    })
}

fn subscription_error(error: reqwest::Error) -> Error {
    let message = if error.is_timeout() {
        "The subscription server did not respond in time"
    } else if error.is_connect() {
        "Could not connect to the subscription server"
    } else {
        "Could not download the subscription"
    };
    Error::Other(message.into())
}

/// Pull the panel's metadata off the response headers.
///
/// Everything here is best-effort: a malformed header costs that one field and
/// nothing else, because the servers are the point of the request and the usage
/// box is a bonus on top.
fn parse_headers(headers: &reqwest::header::HeaderMap) -> SubscriptionBody {
    let get = |name: &str| -> Option<&str> { headers.get(name)?.to_str().ok() };

    let mut meta = SubscriptionBody {
        title: get("profile-title").and_then(decode_title),
        ..Default::default()
    };

    // `upload=1234; download=5678; total=107374182400; expire=1767225600`
    if let Some(raw) = get("subscription-userinfo") {
        for pair in raw.split(';') {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            let value = value.trim();

            match key.trim().to_ascii_lowercase().as_str() {
                "upload" => meta.upload = value.parse().ok(),
                "download" => meta.download = value.parse().ok(),
                // Zero is the convention for "unlimited" in both fields. Kept as
                // `None` so the UI has one absent case to handle, not two.
                "total" => meta.total = value.parse().ok().filter(|v| *v > 0),
                "expire" => {
                    let timestamp = value.parse::<i64>().ok();
                    meta.no_expiry = timestamp == Some(0);
                    meta.expire = timestamp.filter(|v| *v > 0);
                }
                _ => {}
            }
        }
    }

    meta
}

/// Decode `profile-title`, which is either plain text or `base64:<blob>`.
///
/// The prefixed form exists because the header must be ASCII and these titles
/// are routinely Persian, Chinese or emoji.
fn decode_title(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let Some(blob) = trimmed.strip_prefix("base64:") else {
        return Some(trimmed.to_string());
    };

    let decoded = base64_decode(blob.trim())?;
    let text = String::from_utf8_lossy(&decoded).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Minimal base64 decoder, tolerating the URL-safe alphabet and absent padding.
///
/// A dependency for thirty lines used in exactly one place would be a
/// dependency to audit and update forever; this is the whole of what is needed.
fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn value(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a') as u32 + 26),
            b'0'..=b'9' => Some((b - b'0') as u32 + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }

    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut bits = 0;

    for byte in input.bytes() {
        if byte == b'=' || byte.is_ascii_whitespace() {
            continue;
        }

        acc = (acc << 6) | value(byte)?;
        bits += 6;

        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clipboard is the input here, so the scheme check is the one piece of
    /// this module that must never regress.
    #[tokio::test]
    async fn non_http_schemes_are_refused() {
        for url in [
            "file:///C:/Users/someone/.ssh/id_ed25519",
            "data:text/plain;base64,dmxlc3M6Ly8=",
            "ftp://example.com/list.txt",
        ] {
            let err = fetch(url, None, false).await.unwrap_err().to_string();
            assert!(err.contains("not an http(s) URL"), "{url} gave: {err}");
        }
    }

    #[tokio::test]
    async fn garbage_is_not_treated_as_a_url() {
        assert!(fetch("just some text", None, false).await.is_err());
        assert!(fetch("", None, false).await.is_err());
    }

    fn headers(pairs: &[(&str, &str)]) -> reqwest::header::HeaderMap {
        let mut map = reqwest::header::HeaderMap::new();
        for (k, v) in pairs {
            map.insert(
                reqwest::header::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                v.parse().unwrap(),
            );
        }
        map
    }

    #[tokio::test]
    async fn http_failures_report_status_without_the_private_subscription_path() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request).await.unwrap();
            stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
        });

        let url = format!("http://{address}/s/private-test-subscription");
        let error = fetch(&url, None, false).await.unwrap_err().to_string();
        assert!(error.contains("HTTP 404"));
        assert!(!error.contains("private-test-subscription"));
        server.await.unwrap();
    }

    #[test]
    fn reads_the_usage_header() {
        let meta = parse_headers(&headers(&[(
            "subscription-userinfo",
            "upload=1024; download=2048; total=107374182400; expire=1767225600",
        )]));

        assert_eq!(meta.upload, Some(1024));
        assert_eq!(meta.download, Some(2048));
        assert_eq!(meta.total, Some(107_374_182_400));
        assert_eq!(meta.expire, Some(1_767_225_600));
    }

    /// Zero means "unlimited" and "never" in these two fields, and the UI has
    /// one absent case rather than two to render.
    #[test]
    fn zero_total_and_expiry_mean_unlimited() {
        let meta = parse_headers(&headers(&[(
            "subscription-userinfo",
            "upload=0; download=99; total=0; expire=0",
        )]));

        assert_eq!(meta.total, None);
        assert_eq!(meta.expire, None);
        assert!(meta.no_expiry);
        // Zero uploaded is a real number, not an absent one.
        assert_eq!(meta.upload, Some(0));
        assert_eq!(meta.download, Some(99));
    }

    #[test]
    fn a_broken_usage_header_costs_only_that_field() {
        let meta = parse_headers(&headers(&[(
            "subscription-userinfo",
            "upload=notanumber; download=500; nonsense; total",
        )]));

        assert_eq!(meta.upload, None);
        assert_eq!(meta.download, Some(500));
    }

    #[test]
    fn reads_a_plain_title() {
        let meta = parse_headers(&headers(&[("profile-title", "  My Panel  ")]));
        assert_eq!(meta.title.as_deref(), Some("My Panel"));
    }

    /// Titles are routinely Persian or Chinese, which cannot travel in an ASCII
    /// header — hence the `base64:` form.
    #[test]
    fn reads_a_base64_title() {
        // "سرویس من"
        let meta = parse_headers(&headers(&[(
            "profile-title",
            "base64:2LPYsdmI2YrYsyDZhdmG",
        )]));
        assert_eq!(meta.title.as_deref(), Some("سرويس من"));
    }

    #[test]
    fn no_headers_means_no_metadata() {
        let meta = parse_headers(&headers(&[]));
        assert!(meta.title.is_none());
        assert!(meta.total.is_none());
        assert!(meta.expire.is_none());
        assert!(!meta.no_expiry);
    }

    #[test]
    fn base64_tolerates_url_alphabet_and_missing_padding() {
        assert_eq!(base64_decode("aGVsbG8").unwrap(), b"hello");
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("_-8").unwrap(), vec![0xff, 0xef]);
        assert!(base64_decode("not valid!").is_none());
    }
}

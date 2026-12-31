use std::time::Duration;

use crate::error::{Error, Result};

/// A caller with an active BterNet connection supplies its own route. A
/// disconnected caller can honor Windows' explicit HTTPS proxy.
pub fn client(
    timeout: Duration,
    socks: Option<u16>,
    use_windows_proxy: bool,
    redirect: reqwest::redirect::Policy,
) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("BterNet/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(8))
        .timeout(timeout)
        .redirect(redirect)
        .no_proxy();
    let proxy = if let Some(port) = socks {
        Some(format!("socks5h://127.0.0.1:{port}"))
    } else if use_windows_proxy {
        crate::sys::proxy::read_current()
            .ok()
            .filter(|settings| settings.enabled)
            .and_then(|settings| settings.server.as_deref().and_then(https_proxy))
    } else {
        None
    };
    if let Some(proxy) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(proxy).map_err(http_error)?);
    }
    builder.build().map_err(http_error)
}

pub fn http_error(error: reqwest::Error) -> Error {
    // reqwest otherwise includes the entire request URL, possibly with tokens.
    Error::Other(error.without_url().to_string())
}

fn https_proxy(server: &str) -> Option<String> {
    let sections = server.trim();
    if !sections.contains('=') {
        return proxy_url(sections, "http");
    }
    for scheme in ["https", "socks"] {
        let address = sections
            .split(';')
            .filter_map(|s| s.split_once('='))
            .find_map(|(name, target)| {
                name.trim()
                    .eq_ignore_ascii_case(scheme)
                    .then_some(target.trim())
            });
        if let Some(address) = address {
            return proxy_url(address, if scheme == "socks" { "socks5h" } else { "http" });
        }
    }
    None
}

fn proxy_url(address: &str, scheme: &str) -> Option<String> {
    if address.is_empty() {
        return None;
    }
    let address = if address.contains("://") {
        address.to_owned()
    } else {
        format!("{scheme}://{address}")
    };
    let url = reqwest::Url::parse(&address).ok()?;
    if !matches!(url.scheme(), "http" | "https" | "socks5" | "socks5h") || url.host().is_none() {
        return None;
    }
    Some(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honors_https_and_socks_system_proxy_entries() {
        assert_eq!(
            https_proxy("http=127.0.0.1:8080;https=127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890/")
        );
        assert_eq!(
            https_proxy("socks=127.0.0.1:1080").as_deref(),
            Some("socks5h://127.0.0.1:1080")
        );
        assert!(https_proxy("http=127.0.0.1:8080").is_none());
    }
}

//! Small reusable HTTPS client with bounded responses and no automatic redirects.

use std::{
    fmt,
    io::{Read, Write},
    net::{Ipv4Addr, Ipv6Addr},
    time::Duration,
};

use reqwest::{blocking::Client, redirect::Policy};
use url::{Host, Url};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const USER_AGENT: &str = concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION"));

#[derive(Debug)]
pub enum NetworkError {
    InvalidUrl,
    InvalidRedirect,
    TooManyRedirects,
    RequestFailed,
    WriteFailed,
    HttpStatus(u16),
    ResponseTooLarge { limit: u64 },
}

impl fmt::Display for NetworkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl => {
                formatter.write_str("request URL must use HTTPS and include a host")
            }
            Self::InvalidRedirect => formatter.write_str("server redirected to an unapproved URL"),
            Self::TooManyRedirects => formatter.write_str("server redirected too many times"),
            Self::RequestFailed => formatter.write_str("HTTPS request failed"),
            Self::WriteFailed => formatter.write_str("download could not be written to staging"),
            Self::HttpStatus(status) => write!(formatter, "server returned HTTP status {status}"),
            Self::ResponseTooLarge { limit } => {
                write!(formatter, "server response exceeds the {limit}-byte limit")
            }
        }
    }
}

impl std::error::Error for NetworkError {}

pub struct HttpsClient {
    client: Client,
}

impl HttpsClient {
    pub fn new() -> Result<Self, NetworkError> {
        Self::with_timeouts(CONNECT_TIMEOUT, REQUEST_TIMEOUT)
    }

    pub fn with_timeouts(
        connect_timeout: Duration,
        request_timeout: Duration,
    ) -> Result<Self, NetworkError> {
        let client = Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .connect_timeout(connect_timeout)
            .timeout(request_timeout)
            .user_agent(USER_AGENT)
            .build()
            .map_err(|_| NetworkError::RequestFailed)?;
        Ok(Self { client })
    }

    /// Fetch a response body without following redirects or buffering beyond the
    /// caller's explicit byte limit. Error messages never include the URL.
    pub fn get_bounded(&self, url: &Url, limit: u64) -> Result<Vec<u8>, NetworkError> {
        self.get_bounded_with_redirect_hosts(url, limit, &[])
    }

    /// Fetch a bounded HTTPS response while following at most three redirects,
    /// and only to exact, caller-approved DNS hostnames.
    pub fn get_bounded_with_redirect_hosts(
        &self,
        url: &Url,
        limit: u64,
        allowed_hosts: &[&str],
    ) -> Result<Vec<u8>, NetworkError> {
        let mut bytes = Vec::new();
        self.get_bounded_to(url, limit, allowed_hosts, &mut bytes)?;
        Ok(bytes)
    }

    /// Stream a bounded HTTPS response into a caller-owned staging writer.
    /// The caller must discard the partial output if this returns an error.
    pub fn get_bounded_to<W: Write>(
        &self,
        url: &Url,
        limit: u64,
        allowed_hosts: &[&str],
        output: &mut W,
    ) -> Result<u64, NetworkError> {
        let mut response = self.response_for(url, allowed_hosts)?;
        if !response.status().is_success() {
            return Err(NetworkError::HttpStatus(response.status().as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|length| length > limit)
        {
            return Err(NetworkError::ResponseTooLarge { limit });
        }
        let mut total = 0_u64;
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let read = response
                .read(&mut buffer)
                .map_err(|_| NetworkError::RequestFailed)?;
            if read == 0 {
                return Ok(total);
            }
            total = total
                .checked_add(read as u64)
                .ok_or(NetworkError::ResponseTooLarge { limit })?;
            if total > limit {
                return Err(NetworkError::ResponseTooLarge { limit });
            }
            output
                .write_all(&buffer[..read])
                .map_err(|_| NetworkError::WriteFailed)?;
        }
    }

    fn response_for(
        &self,
        url: &Url,
        allowed_hosts: &[&str],
    ) -> Result<reqwest::blocking::Response, NetworkError> {
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.port_or_known_default() != Some(443)
            || !has_public_host(url)
        {
            return Err(NetworkError::InvalidUrl);
        }
        if !allowed_hosts.is_empty() && !allowed_url_host(url, allowed_hosts) {
            return Err(NetworkError::InvalidUrl);
        }

        let mut current = url.clone();
        for redirect_count in 0..=3 {
            let response = self
                .client
                .get(current.clone())
                .send()
                .map_err(|_| NetworkError::RequestFailed)?;
            if !response.status().is_redirection() {
                return Ok(response);
            }
            if redirect_count == 3 || allowed_hosts.is_empty() {
                return Err(NetworkError::TooManyRedirects);
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or(NetworkError::InvalidRedirect)?;
            current = current
                .join(location)
                .map_err(|_| NetworkError::InvalidRedirect)?;
            if !allowed_url_host(&current, allowed_hosts) {
                return Err(NetworkError::InvalidRedirect);
            }
        }
        Err(NetworkError::TooManyRedirects)
    }
}

fn allowed_url_host(url: &Url, allowed_hosts: &[&str]) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.port_or_known_default() == Some(443)
        && has_public_host(url)
        && url.host_str().is_some_and(|host| {
            allowed_hosts
                .iter()
                .any(|allowed| host.eq_ignore_ascii_case(allowed))
        })
}

fn has_public_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => {
            let trimmed = domain.trim_end_matches('.');
            !trimmed.is_empty()
                && !trimmed.eq_ignore_ascii_case("localhost")
                && !trimmed.to_ascii_lowercase().ends_with(".localhost")
        }
        Some(Host::Ipv4(ipv4)) => !is_non_public_ipv4(ipv4),
        Some(Host::Ipv6(ipv6)) => !is_non_public_ipv6(ipv6),
        None => false,
    }
}

fn is_non_public_ipv4(addr: Ipv4Addr) -> bool {
    let octets = addr.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
    addr.is_loopback()
        || addr.is_private()
        || addr.is_link_local()
        || addr.is_unspecified()
        || addr.is_broadcast()
        || addr.is_multicast()
        || addr.is_documentation()
        || is_cgnat
}

fn is_non_public_ipv6(addr: Ipv6Addr) -> bool {
    let first = addr.segments()[0];
    let is_unique_local = (first & 0xfe00) == 0xfc00;
    let is_link_local = (first & 0xffc0) == 0xfe80;
    addr.is_loopback()
        || addr.is_unspecified()
        || addr.is_multicast()
        || is_unique_local
        || is_link_local
        || addr.to_ipv4_mapped().is_some_and(is_non_public_ipv4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_https_urls_before_sending_a_request() {
        let client = HttpsClient::new().expect("build HTTPS client");
        let url = Url::parse("http://example.org/metadata.json").expect("parse test URL");
        assert!(matches!(
            client.get_bounded(&url, 1024),
            Err(NetworkError::InvalidUrl)
        ));
    }

    #[test]
    fn rejects_non_standard_ports_and_non_public_hosts_before_sending_a_request() {
        let client = HttpsClient::new().expect("build HTTPS client");
        for raw in [
            "https://127.0.0.1:8443/index.json",
            "https://127.0.0.1/index.json",
            "https://10.0.0.5/index.json",
            "https://192.168.1.1/index.json",
            "https://169.254.169.254/latest/meta-data",
            "https://0.0.0.0/index.json",
            "https://[::1]/index.json",
            "https://[fe80::1]/index.json",
            "https://[fc00::1]/index.json",
            "https://[::ffff:127.0.0.1]/index.json",
            "https://localhost/index.json",
            "https://sub.localhost/index.json",
            "https://example.org:8443/index.json",
        ] {
            let url = Url::parse(raw).expect("parse test URL");
            assert!(
                matches!(
                    client.get_bounded(&url, 1024),
                    Err(NetworkError::InvalidUrl)
                ),
                "expected InvalidUrl for {raw}"
            );
        }
    }
}

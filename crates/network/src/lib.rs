//! Small reusable HTTPS client with bounded responses and no automatic redirects.

use std::{
    fmt,
    future::Future,
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs},
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    task::{Context, Poll, Waker},
    thread,
    time::Duration,
};

use reqwest::{
    blocking::{Client, Response},
    dns::{Addrs, Name, Resolve, Resolving},
    redirect::Policy,
};
use url::{Host, Url};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESOLVED_ADDRS: usize = 64;
const USER_AGENT: &str = concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION"));

type BoxDnsError = Box<dyn std::error::Error + Send + Sync>;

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

struct ResolveSlot {
    result: Option<Result<Vec<SocketAddr>, BoxDnsError>>,
    waker: Option<Waker>,
}

struct PublicDnsFuture {
    slot: Arc<Mutex<ResolveSlot>>,
}

impl Future for PublicDnsFuture {
    type Output = Result<Addrs, BoxDnsError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(result) = slot.result.take() {
            return Poll::Ready(result.map(|addrs| Box::new(addrs.into_iter()) as Addrs));
        }
        slot.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

struct PublicDnsResolver;

impl Resolve for PublicDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        let unbracketed = host
            .strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'))
            .unwrap_or(&host);
        if let Ok(ip) = unbracketed.parse::<IpAddr>() {
            let outcome = if is_non_public_ip(ip) {
                Err(Box::new(non_public_ip_error()) as BoxDnsError)
            } else {
                let addr = SocketAddr::new(ip, 0);
                Ok(Box::new(std::iter::once(addr)) as Addrs)
            };
            return Box::pin(std::future::ready(outcome));
        }
        if !is_public_domain(&host) {
            let error: BoxDnsError = Box::new(non_public_ip_error());
            return Box::pin(std::future::ready(Err(error)));
        }

        let slot = Arc::new(Mutex::new(ResolveSlot {
            result: None,
            waker: None,
        }));
        let thread_slot = Arc::clone(&slot);
        let spawn_result = thread::Builder::new()
            .name("waypoint-dns".to_owned())
            .spawn(move || {
                let outcome = resolve_public_host(&host);
                let waker = {
                    let mut guard = thread_slot.lock().unwrap_or_else(PoisonError::into_inner);
                    guard.result = Some(outcome);
                    guard.waker.take()
                };
                if let Some(waker) = waker {
                    waker.wake();
                }
            });
        if let Err(error) = spawn_result {
            return Box::pin(std::future::ready(Err(Box::new(error) as BoxDnsError)));
        }
        Box::pin(PublicDnsFuture { slot })
    }
}

fn resolve_public_host(host: &str) -> Result<Vec<SocketAddr>, BoxDnsError> {
    let addrs: Vec<SocketAddr> = (host, 0)
        .to_socket_addrs()?
        .take(MAX_RESOLVED_ADDRS)
        .collect();
    validate_resolved_addrs(addrs).map_err(Into::into)
}

fn validate_resolved_addrs(addrs: Vec<SocketAddr>) -> io::Result<Vec<SocketAddr>> {
    if addrs.is_empty() || addrs.iter().any(|addr| is_non_public_ip(addr.ip())) {
        return Err(non_public_ip_error());
    }
    Ok(addrs)
}

fn non_public_ip_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "resolved address is not a public IP",
    )
}

struct BoundedReader<R> {
    inner: R,
    remaining: u64,
    exceeded: bool,
}

impl<R> BoundedReader<R> {
    fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            remaining: limit,
            exceeded: false,
        }
    }
}

impl<R: Read> Read for BoundedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.exceeded {
            return Err(size_limit_error());
        }
        if buf.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            let mut probe = [0_u8; 1];
            return match self.inner.read(&mut probe) {
                Ok(0) => Ok(0),
                Ok(_) => {
                    self.exceeded = true;
                    Err(size_limit_error())
                }
                Err(error) => Err(error),
            };
        }
        let allowed = usize::try_from(self.remaining).unwrap_or(usize::MAX);
        let max_read = buf.len().min(allowed);
        let read = self.inner.read(&mut buf[..max_read])?;
        self.remaining -= read as u64;
        Ok(read)
    }
}

fn size_limit_error() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "response exceeded size limit")
}

/// Streaming HTTPS response reader bounded to an explicit byte budget.
pub struct BoundedResponseReader {
    inner: BoundedReader<Response>,
}

impl BoundedResponseReader {
    fn new(response: Response, limit: u64) -> Self {
        Self {
            inner: BoundedReader::new(response, limit),
        }
    }
}

impl Read for BoundedResponseReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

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
            .dns_resolver(Arc::new(PublicDnsResolver))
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

    /// Open a streaming HTTPS response reader enforcing an explicit byte budget
    /// and the same hardened redirect and public-IP checks as `get_bounded_to`.
    pub fn get_bounded_reader(
        &self,
        url: &Url,
        limit: u64,
        allowed_hosts: &[&str],
    ) -> Result<BoundedResponseReader, NetworkError> {
        let response = self.open_bounded_response(url, limit, allowed_hosts)?;
        Ok(BoundedResponseReader::new(response, limit))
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
        let mut response = self.open_bounded_response(url, limit, allowed_hosts)?;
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

    fn open_bounded_response(
        &self,
        url: &Url,
        limit: u64,
        allowed_hosts: &[&str],
    ) -> Result<Response, NetworkError> {
        let response = self.response_for(url, allowed_hosts)?;
        if !response.status().is_success() {
            return Err(NetworkError::HttpStatus(response.status().as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|length| length > limit)
        {
            return Err(NetworkError::ResponseTooLarge { limit });
        }
        Ok(response)
    }

    fn response_for(&self, url: &Url, allowed_hosts: &[&str]) -> Result<Response, NetworkError> {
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

fn is_public_domain(domain: &str) -> bool {
    let trimmed = domain.trim_end_matches('.');
    if trimmed.is_empty() {
        return false;
    }
    let lowered = trimmed.to_ascii_lowercase();
    lowered != "localhost"
        && lowered != "local"
        && lowered != "internal"
        && !lowered.ends_with(".localhost")
        && !lowered.ends_with(".local")
        && !lowered.ends_with(".internal")
}

pub fn has_public_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => is_public_domain(domain),
        Some(Host::Ipv4(ipv4)) => !is_non_public_ip(IpAddr::V4(ipv4)),
        Some(Host::Ipv6(ipv6)) => !is_non_public_ip(IpAddr::V6(ipv6)),
        None => false,
    }
}

fn is_non_public_ip(addr: IpAddr) -> bool {
    match addr {
        IpAddr::V4(ipv4) => is_non_public_ipv4(ipv4),
        IpAddr::V6(ipv6) => is_non_public_ipv6(ipv6),
    }
}

fn is_non_public_ipv4(addr: Ipv4Addr) -> bool {
    let octets = addr.octets();
    let is_this_network = octets[0] == 0;
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
    let is_ietf_protocol = octets[0] == 192 && octets[1] == 0 && octets[2] == 0;
    let is_benchmarking = octets[0] == 198 && (octets[1] & 0b1111_1110) == 18;
    let is_reserved = octets[0] >= 240;
    addr.is_loopback()
        || addr.is_private()
        || addr.is_link_local()
        || is_this_network
        || addr.is_broadcast()
        || addr.is_multicast()
        || addr.is_documentation()
        || is_cgnat
        || is_ietf_protocol
        || is_benchmarking
        || is_reserved
}

fn is_non_public_ipv6(addr: Ipv6Addr) -> bool {
    let segments = addr.segments();
    let first = segments[0];
    let is_unique_local = (first & 0xfe00) == 0xfc00;
    let is_link_local = (first & 0xffc0) == 0xfe80;
    let is_site_local = (first & 0xffc0) == 0xfec0;
    let is_documentation = (segments[0] == 0x2001 && segments[1] == 0x0db8)
        || (segments[0] == 0x3fff && (segments[1] & 0xf000) == 0);
    let is_discard = segments[0..4] == [0x0100, 0, 0, 0];
    let is_teredo = segments[0] == 0x2001 && segments[1] == 0x0000;
    let is_benchmarking = segments[0..3] == [0x2001, 0x0002, 0x0000];
    let is_6to4 = first == 0x2002;
    let is_ipv4_translated = segments[0..6] == [0, 0, 0, 0, 0xffff, 0];
    let is_nat64_local = segments[0..3] == [0x0064, 0xff9b, 0x0001];
    let nat64_v4 = Ipv4Addr::from((u32::from(segments[6]) << 16) | u32::from(segments[7]));
    let is_nat64_non_public = segments[0] == 0x0064
        && segments[1] == 0xff9b
        && segments[2..6] == [0, 0, 0, 0]
        && is_non_public_ipv4(nat64_v4);
    addr.is_loopback()
        || addr.is_unspecified()
        || addr.is_multicast()
        || is_unique_local
        || is_link_local
        || is_site_local
        || is_documentation
        || is_discard
        || is_teredo
        || is_benchmarking
        || is_6to4
        || is_ipv4_translated
        || is_nat64_local
        || addr.to_ipv4_mapped().is_some_and(is_non_public_ipv4)
        || addr.to_ipv4().is_some_and(is_non_public_ipv4)
        || is_nat64_non_public
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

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
            "https://0.1.2.3/index.json",
            "https://100.64.0.1/index.json",
            "https://192.0.0.1/index.json",
            "https://198.18.0.1/index.json",
            "https://240.0.0.1/index.json",
            "https://[::1]/index.json",
            "https://[fe80::1]/index.json",
            "https://[fec0::1]/index.json",
            "https://[fc00::1]/index.json",
            "https://[2001:db8::1]/index.json",
            "https://[100::1]/index.json",
            "https://[::ffff:127.0.0.1]/index.json",
            "https://[::ffff:169.254.169.254]/index.json",
            "https://[::ffff:0:127.0.0.1]/index.json",
            "https://[64:ff9b::127.0.0.1]/index.json",
            "https://[64:ff9b:1::1]/index.json",
            "https://[2002:7f00:1::1]/index.json",
            "https://[2001::1]/index.json",
            "https://[2001:2::1]/index.json",
            "https://[3fff::1]/index.json",
            "https://localhost/index.json",
            "https://sub.localhost/index.json",
            "https://printer.local/index.json",
            "https://metadata.google.internal/index.json",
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
            assert!(
                matches!(
                    client.get_bounded_reader(&url, 1024, &[]),
                    Err(NetworkError::InvalidUrl)
                ),
                "expected InvalidUrl from get_bounded_reader for {raw}"
            );
        }
    }

    #[test]
    fn ipv4_blocklist_rejects_special_ranges_and_allows_public_addresses() {
        for raw in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.0.1",
            "169.254.169.254",
            "0.0.0.0",
            "0.255.255.255",
            "255.255.255.255",
            "224.0.0.1",
            "192.0.2.1",
            "198.51.100.1",
            "203.0.113.1",
            "100.64.0.1",
            "100.127.255.254",
            "192.0.0.1",
            "198.18.0.1",
            "198.19.255.254",
            "240.0.0.1",
            "250.10.20.30",
        ] {
            let addr: Ipv4Addr = raw.parse().expect("parse IPv4");
            assert!(is_non_public_ipv4(addr), "expected {raw} to be non-public");
        }

        for raw in [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "192.0.1.1",
            "198.17.255.255",
            "198.20.0.1",
            "223.255.255.254",
        ] {
            let addr: Ipv4Addr = raw.parse().expect("parse IPv4");
            assert!(!is_non_public_ipv4(addr), "expected {raw} to be public");
        }
    }

    #[test]
    fn ipv6_blocklist_rejects_special_and_embedded_ipv4_ranges() {
        for raw in [
            "::1",
            "::",
            "ff02::1",
            "fc00::1",
            "fd12:3456:789a::1",
            "fe80::1",
            "fec0::1",
            "2001:db8::1",
            "3fff::1",
            "3fff:fff:ffff::1",
            "100::1",
            "2001::1",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "2001:2::1",
            "2001:2:0:ffff::1",
            "2002:7f00:1::1",
            "2002:101:101::1",
            "::ffff:0:127.0.0.1",
            "::ffff:0:1.1.1.1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:100.64.0.1",
            "::127.0.0.1",
            "::10.0.0.1",
            "64:ff9b::127.0.0.1",
            "64:ff9b::169.254.169.254",
            "64:ff9b::10.0.0.1",
            "64:ff9b:1::1",
            "64:ff9b:1::127.0.0.1",
        ] {
            let addr: Ipv6Addr = raw.parse().expect("parse IPv6");
            assert!(is_non_public_ipv6(addr), "expected {raw} to be non-public");
        }

        for raw in [
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
            "2001:1::1",
            "2001:2:1::1",
            "3fff:1000::1",
            "::ffff:1.1.1.1",
            "64:ff9b::1.1.1.1",
            "64:ff9b:2::1",
            "100:0:0:1::1",
        ] {
            let addr: Ipv6Addr = raw.parse().expect("parse IPv6");
            assert!(!is_non_public_ipv6(addr), "expected {raw} to be public");
        }
    }

    #[test]
    fn validate_resolved_addrs_fails_closed_on_empty_or_mixed_lists() {
        let empty = validate_resolved_addrs(Vec::new()).expect_err("empty list must fail");
        assert_eq!(empty.kind(), io::ErrorKind::PermissionDenied);

        let public_v4: SocketAddr = "1.1.1.1:443".parse().expect("parse socket addr");
        let public_v6: SocketAddr = "[2606:4700:4700::1111]:443"
            .parse()
            .expect("parse socket addr");
        let private_v4: SocketAddr = "127.0.0.1:443".parse().expect("parse socket addr");
        let nat64_meta: SocketAddr = "[64:ff9b::169.254.169.254]:443"
            .parse()
            .expect("parse socket addr");

        let mixed = validate_resolved_addrs(vec![public_v4, private_v4])
            .expect_err("mixed public and private list must fail");
        assert_eq!(mixed.kind(), io::ErrorKind::PermissionDenied);

        let mixed_nat64 = validate_resolved_addrs(vec![public_v4, nat64_meta])
            .expect_err("mixed public and NAT64 metadata list must fail");
        assert_eq!(mixed_nat64.kind(), io::ErrorKind::PermissionDenied);

        let allowed = validate_resolved_addrs(vec![public_v4, public_v6])
            .expect("public addresses must be allowed");
        assert_eq!(allowed, vec![public_v4, public_v6]);
    }

    #[test]
    fn bounded_reader_enforces_exact_and_exceeded_limits() {
        fn assert_impl_read<T: Read>() {}
        assert_impl_read::<BoundedResponseReader>();

        let mut exact = BoundedReader::new(Cursor::new(b"hello".to_vec()), 5);
        let mut out = Vec::new();
        exact.read_to_end(&mut out).expect("exact limit succeeds");
        assert_eq!(out, b"hello");

        let mut empty_zero = BoundedReader::new(Cursor::new(Vec::<u8>::new()), 0);
        let mut zero_out = Vec::new();
        empty_zero
            .read_to_end(&mut zero_out)
            .expect("zero limit with empty stream succeeds");
        assert!(zero_out.is_empty());

        let mut over = BoundedReader::new(Cursor::new(b"hello!".to_vec()), 5);
        let mut over_out = Vec::new();
        let error = over
            .read_to_end(&mut over_out)
            .expect_err("exceeding limit must fail");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "response exceeded size limit");
        let mut probe = [0_u8; 4];
        let retry = over
            .read(&mut probe)
            .expect_err("subsequent read after limit violation must keep failing");
        assert_eq!(retry.kind(), io::ErrorKind::InvalidData);

        let mut chunked = BoundedReader::new(Cursor::new(b"abcdef".to_vec()), 4);
        let mut small = [0_u8; 2];
        assert_eq!(chunked.read(&mut small).expect("chunk 1"), 2);
        assert_eq!(&small, b"ab");
        assert_eq!(chunked.read(&mut small).expect("chunk 2"), 2);
        assert_eq!(&small, b"cd");
        let chunk_error = chunked
            .read(&mut small)
            .expect_err("chunk 3 exceeds 4-byte limit");
        assert_eq!(chunk_error.kind(), io::ErrorKind::InvalidData);
    }
}

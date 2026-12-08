//! Safe ingestion of `https://` Git repositories.
//!
//! Cloning a repository from a URL is the only part of Orion that is allowed to
//! touch the network, so it is treated as hostile input:
//!
//! - Only `https://` URLs are accepted; credentials in the URL, a leading dash
//!   (argument injection) and non-default ports are rejected.
//! - Every address the host resolves to must be public. Private, loopback,
//!   link-local (including `169.254.169.254`), multicast, unspecified,
//!   documentation, IPv6 unique-local/link-local and IPv4-mapped equivalents
//!   are refused. An optional `ORION_GIT_ALLOWED_HOSTS` allowlist can only
//!   narrow the set of hosts; it never skips the address checks.
//! - The validated address is pinned with `http.curloptResolve` so Git connects
//!   to the address that was checked instead of resolving the host again.
//! - Git runs with hardened configuration, a wall-clock timeout and a process
//!   group kill, and the clone directory is removed on every exit path.
//!
//! The clone command is assembled by [`build_clone_invocation`], a pure
//! function, so the exact flags can be unit-tested without running Git.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use url::{Host, Url};

use crate::error::{OrionError, Result};

/// Environment variable holding a comma-separated host allowlist.
pub const ENV_ALLOWED_HOSTS: &str = "ORION_GIT_ALLOWED_HOSTS";

/// Environment variable holding the post-clone size ceiling in MiB.
pub const ENV_MAX_MB: &str = "ORION_GIT_MAX_MB";

/// Default wall-clock timeout for a clone.
pub const DEFAULT_CLONE_TIMEOUT: Duration = Duration::from_secs(120);

/// Default post-clone repository size ceiling: 200 MiB.
pub const DEFAULT_MAX_CLONE_BYTES: u64 = 200 * 1024 * 1024;

/// Number of stderr bytes kept from a failed or timed-out Git process.
const MAX_LOG_BYTES: usize = 16 * 1024;

/// Maximum characters reproduced from untrusted process output in an error.
const MAX_ERROR_CHARS: usize = 400;

/// Resolves a host name to every address it currently points at.
///
/// The trait exists so validation can be unit-tested without DNS or network
/// access. Production code uses [`SystemResolver`], which performs the system
/// lookup for the requested port.
pub trait Resolver {
    /// Resolve `host` for `port`, returning every address.
    ///
    /// # Errors
    ///
    /// Returns the underlying I/O error when the lookup fails.
    fn resolve(&self, host: &str, port: u16) -> std::io::Result<Vec<IpAddr>>;
}

/// Resolver backed by the operating system's DNS configuration.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemResolver;

impl Resolver for SystemResolver {
    fn resolve(&self, host: &str, port: u16) -> std::io::Result<Vec<IpAddr>> {
        if let Ok(address) = host.parse::<IpAddr>() {
            return Ok(vec![address]);
        }
        let mut addresses = Vec::new();
        for address in (host, port).to_socket_addrs()? {
            addresses.push(address.ip());
        }
        Ok(addresses)
    }
}

/// Optional host allowlist from [`ENV_ALLOWED_HOSTS`].
///
/// An empty allowlist imposes no extra restriction. A non-empty allowlist
/// requires the URL host to be listed. It is applied on top of, never instead
/// of, the resolved-address checks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowlist {
    hosts: Vec<String>,
}

impl Allowlist {
    /// Build an allowlist from arbitrary entries.
    ///
    /// Entries are trimmed, lowercased and deduplicated; empty entries are
    /// dropped. A trailing dot is removed so `example.com` and `example.com.`
    /// compare equal.
    #[must_use]
    pub fn new<I, S>(hosts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut normalized: Vec<String> = hosts
            .into_iter()
            .filter_map(|host| normalize_host(host.as_ref()))
            .collect();
        normalized.sort();
        normalized.dedup();
        Self { hosts: normalized }
    }

    /// Read the allowlist from [`ENV_ALLOWED_HOSTS`].
    #[must_use]
    pub fn from_env() -> Self {
        match std::env::var(ENV_ALLOWED_HOSTS) {
            Ok(raw) => Self::new(raw.split(',')),
            Err(_) => Self::empty(),
        }
    }

    /// An allowlist that does not restrict hosts.
    #[must_use]
    pub const fn empty() -> Self {
        Self { hosts: Vec::new() }
    }

    /// Whether the allowlist imposes no host restriction.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }

    /// Whether `host` is accepted by the allowlist.
    ///
    /// An empty allowlist accepts every host. This only answers the hostname
    /// question; callers must still validate every resolved address.
    #[must_use]
    pub fn allows(&self, host: &str) -> bool {
        if self.hosts.is_empty() {
            return true;
        }
        normalize_host(host).is_some_and(|host| self.hosts.iter().any(|entry| entry == &host))
    }
}

fn normalize_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

/// A URL that passed all scheme, host, port and address checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedUrl {
    url: String,
    host: String,
    port: u16,
    address: IpAddr,
    literal: bool,
}

impl ValidatedUrl {
    /// The original URL, unchanged.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.url
    }

    /// The normalized host name (or literal address without brackets).
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The connection port; always `443`.
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// The public address selected for pinning.
    #[must_use]
    pub const fn address(&self) -> IpAddr {
        self.address
    }

    /// Whether the URL host is an IP literal rather than a name.
    #[must_use]
    pub const fn is_ip_literal(&self) -> bool {
        self.literal
    }
}

/// Validate an `https://` Git URL before any clone is attempted.
///
/// The checks are, in order: scheme, leading dash, credentials in the URL,
/// port, host presence, optional allowlist, and every resolved address.
///
/// # Errors
///
/// Returns [`OrionError::InvalidInput`] describing the first failed check.
pub fn validate_git_url(
    url: &str,
    resolver: &dyn Resolver,
    allowlist: &Allowlist,
) -> Result<ValidatedUrl> {
    if url.trim_start().starts_with('-') {
        return Err(invalid("git URL must not start with a dash"));
    }

    let parsed =
        Url::parse(url).map_err(|error| invalid(format!("could not parse git URL: {error}")))?;

    if parsed.scheme() != "https" {
        return Err(invalid(format!(
            "only https:// git URLs are allowed; got scheme {:?}",
            sanitize(parsed.scheme())
        )));
    }

    if has_userinfo(url)
        || has_userinfo(parsed.as_str())
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(invalid(
            "git URLs must not contain credentials (userinfo is not allowed)",
        ));
    }

    let port = match parsed.port() {
        Some(port) if port != 443 => {
            return Err(invalid(format!(
                "only the default https port 443 is allowed; got port {port}"
            )));
        }
        _ => 443,
    };

    let (host, literal_address) = match parsed.host() {
        Some(Host::Domain(domain)) => {
            let Some(host) = normalize_host(domain) else {
                return Err(invalid("git URL has an empty host"));
            };
            (host, None)
        }
        Some(Host::Ipv4(address)) => (address.to_string(), Some(IpAddr::V4(address))),
        Some(Host::Ipv6(address)) => (address.to_string(), Some(IpAddr::V6(address))),
        None => return Err(invalid("git URL has no host")),
    };

    if !allowlist.allows(&host) {
        return Err(invalid(format!(
            "host {} is not in the {ENV_ALLOWED_HOSTS} allowlist",
            quote(&host)
        )));
    }

    let addresses = match literal_address {
        Some(address) => vec![address],
        None => {
            let resolved = resolver.resolve(&host, port).map_err(|error| {
                invalid(format!(
                    "could not resolve git host {}: {}",
                    quote(&host),
                    sanitize(&error.to_string())
                ))
            })?;
            if resolved.is_empty() {
                return Err(invalid(format!(
                    "git host {} resolved to no addresses",
                    quote(&host)
                )));
            }
            resolved
        }
    };

    let mut pinned = None;
    for address in addresses {
        if is_disallowed_address(address) {
            return Err(invalid(format!(
                "git host {} resolves to non-public address {address}; refusing to clone an internal target",
                quote(&host)
            )));
        }
        if pinned.is_none() {
            pinned = Some(address);
        }
    }

    let Some(address) = pinned else {
        return Err(invalid(format!(
            "git host {} resolved to no addresses",
            quote(&host)
        )));
    };

    Ok(ValidatedUrl {
        url: parsed.to_string(),
        host,
        port,
        address,
        literal: literal_address.is_some(),
    })
}

/// Whether an address must never be connected to.
///
/// IPv4-mapped IPv6 addresses are classified as their embedded IPv4 address so
/// `::ffff:10.0.0.1` is rejected exactly like `10.0.0.1`. Special-purpose
/// ranges that [`Ipv4Addr`] does not classify (CGNAT, benchmarking and the
/// reserved `240/4` block) are rejected explicitly.
#[must_use]
pub fn is_disallowed_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_disallowed_ipv4(address),
        IpAddr::V6(address) => {
            if let Some(mapped) = address.to_ipv4_mapped() {
                return is_disallowed_ipv4(mapped);
            }
            address.is_unspecified()
                || address.is_loopback()
                || address.is_unique_local()
                || address.is_unicast_link_local()
                || address.is_multicast()
                || is_ipv6_documentation(address)
                || is_ipv6_site_local(address)
        }
    }
}

fn is_disallowed_ipv4(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    address.is_unspecified()
        || address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || address.is_multicast()
        || address.is_broadcast()
        || address.is_documentation()
        // "This network" 0.0.0.0/8.
        || octets[0] == 0
        // Shared address space (CGNAT) 100.64.0.0/10.
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
        // IETF protocol assignments 192.0.0.0/24.
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
        // 6to4 relay anycast 192.88.99.0/24.
        || (octets[0] == 192 && octets[1] == 88 && octets[2] == 99)
        // Benchmarking 198.18.0.0/15.
        || (octets[0] == 198 && matches!(octets[1], 18 | 19))
        // Reserved 240.0.0.0/4.
        || octets[0] >= 240
}

/// RFC 3849 documentation prefix `2001:db8::/32`.
fn is_ipv6_documentation(address: Ipv6Addr) -> bool {
    let segments = address.segments();
    segments[0] == 0x2001 && segments[1] == 0x0db8
}

/// Deprecated site-local prefix `fec0::/10`.
fn is_ipv6_site_local(address: Ipv6Addr) -> bool {
    address.segments()[0] & 0xffc0 == 0xfec0
}

fn has_userinfo(raw: &str) -> bool {
    let Some((_scheme, rest)) = raw.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    authority.contains('@')
}

/// A fully assembled Git invocation that can be inspected before it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneInvocation {
    /// Program to execute; always `git`.
    pub program: OsString,
    /// Arguments in execution order.
    pub args: Vec<OsString>,
    /// Environment variables set on the child, in order.
    pub env: Vec<(OsString, OsString)>,
}

impl CloneInvocation {
    /// Build a [`Command`] from this invocation without running it.
    #[must_use]
    pub fn to_command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        command.envs(self.env.iter().map(|(key, value)| (key, value)));
        command
    }

    /// Consume this invocation into a [`Command`] without running it.
    #[must_use]
    pub fn into_command(self) -> Command {
        let mut command = Command::new(self.program);
        command.args(self.args);
        command.envs(self.env);
        command
    }
}

/// Build the hardened shallow-clone command for a validated URL.
///
/// This function is pure: it never touches the filesystem or starts a process.
/// When `pin_address` is set and the host is a name, the validated address is
/// pinned through `http.curloptResolve`, closing the resolve-then-connect DNS
/// rebinding window on Git versions that support the option.
#[must_use]
pub fn build_clone_invocation(
    validated: &ValidatedUrl,
    target: &Path,
    pin_address: bool,
) -> CloneInvocation {
    let mut args: Vec<OsString> = [
        "clone",
        "--depth",
        "1",
        "--single-branch",
        "--no-tags",
        "--no-recurse-submodules",
        "-c",
        "protocol.file.allow=never",
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "transfer.fsckObjects=true",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();

    if pin_address && !validated.is_ip_literal() {
        args.push(OsString::from("-c"));
        args.push(OsString::from(format!(
            "http.curloptResolve={}",
            resolve_entry(validated)
        )));
    }

    args.push(OsString::from("--"));
    args.push(OsString::from(validated.as_str()));
    args.push(target.as_os_str().to_os_string());

    CloneInvocation {
        program: OsString::from("git"),
        args,
        env: vec![
            (OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0")),
            (OsString::from("GIT_CONFIG_NOSYSTEM"), OsString::from("1")),
        ],
    }
}

fn resolve_entry(validated: &ValidatedUrl) -> String {
    let address = match validated.address() {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => format!("[{address}]"),
    };
    format!("{}:{}:{address}", validated.host(), validated.port())
}

/// Limits applied to one clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneOptions {
    /// Wall-clock timeout. The whole Git process group is killed on expiry.
    pub timeout: Duration,
    /// Post-clone size ceiling in bytes, including the `.git` directory.
    pub max_bytes: u64,
    /// Pin the validated address with `http.curloptResolve` when possible.
    pub pin_address: bool,
}

impl CloneOptions {
    /// Build options from the environment, using documented defaults.
    #[must_use]
    pub fn from_env() -> Self {
        let max_bytes = std::env::var(ENV_MAX_MB)
            .ok()
            .and_then(|raw| raw.trim().parse::<u64>().ok())
            .filter(|megabytes| *megabytes > 0)
            .map_or(DEFAULT_MAX_CLONE_BYTES, |megabytes| {
                megabytes.saturating_mul(1024 * 1024)
            });
        Self {
            timeout: DEFAULT_CLONE_TIMEOUT,
            max_bytes,
            pin_address: true,
        }
    }
}

impl Default for CloneOptions {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_CLONE_TIMEOUT,
            max_bytes: DEFAULT_MAX_CLONE_BYTES,
            pin_address: true,
        }
    }
}

/// A shallow clone that deletes its temporary directory when dropped.
#[derive(Debug)]
pub struct ClonedRepo {
    root: PathBuf,
    _tempdir: tempfile::TempDir,
}

impl ClonedRepo {
    /// Absolute path to the cloned repository.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }
}

/// Validate and shallow-clone `url` into a temporary directory.
///
/// Uses [`SystemResolver`], [`Allowlist::from_env`] and
/// [`CloneOptions::from_env`].
///
/// # Errors
///
/// Returns [`OrionError::InvalidInput`] when the URL fails validation and
/// [`OrionError::Scan`] when Git fails, times out or produces an oversized
/// clone. The temporary directory is removed on every error path.
pub fn clone_repository(url: &str) -> Result<ClonedRepo> {
    let resolver = SystemResolver;
    let allowlist = Allowlist::from_env();
    clone_repository_with(url, &resolver, &allowlist, &CloneOptions::from_env())
}

/// Validate and shallow-clone `url` with explicit dependencies and limits.
///
/// # Errors
///
/// See [`clone_repository`].
pub fn clone_repository_with(
    url: &str,
    resolver: &dyn Resolver,
    allowlist: &Allowlist,
    options: &CloneOptions,
) -> Result<ClonedRepo> {
    let validated = validate_git_url(url, resolver, allowlist)?;

    let tempdir = tempfile::Builder::new()
        .prefix("orion_clone_")
        .tempdir()
        .map_err(|error| {
            OrionError::Scan(format!(
                "could not create temporary clone directory: {error}"
            ))
        })?;

    let invocation = build_clone_invocation(&validated, tempdir.path(), options.pin_address);
    let mut command = invocation.into_command();

    // Keep Git's diagnostics out of a pipe so a chatty clone can never block on
    // a full pipe while we are polling for completion.
    let mut log = tempfile::tempfile()
        .map_err(|error| OrionError::Scan(format!("could not create clone log file: {error}")))?;
    let log_writer = log.try_clone().map_err(|error| {
        OrionError::Scan(format!("could not duplicate clone log handle: {error}"))
    })?;

    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_writer));

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A dedicated process group lets the timeout kill git *and* every
        // helper it spawned (git-remote-https, index-pack, ...).
        let _ = command.process_group(0);
    }

    let mut child = command
        .spawn()
        .map_err(|error| OrionError::Scan(format!("could not start git clone process: {error}")))?;

    let status = wait_with_timeout(&mut child, options.timeout)?;
    if !status.success() {
        let detail = read_log(&mut log);
        let detail = sanitize(&detail);
        let suffix = if detail.is_empty() {
            String::new()
        } else {
            format!(": {detail}")
        };
        return Err(OrionError::Scan(format!(
            "git clone failed with status {status}{suffix}"
        )));
    }

    let size = directory_size(tempdir.path())?;
    if size > options.max_bytes {
        let limit_mb = options.max_bytes / (1024 * 1024);
        let size_mb = size / (1024 * 1024);
        return Err(OrionError::Scan(format!(
            "cloned repository is {size_mb} MB ({size} bytes), exceeding the {ENV_MAX_MB} ceiling of {limit_mb} MB"
        )));
    }

    Ok(ClonedRepo {
        root: tempdir.path().to_path_buf(),
        _tempdir: tempdir,
    })
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Result<std::process::ExitStatus> {
    let Some(deadline) = Instant::now().checked_add(timeout) else {
        terminate(child);
        return Err(OrionError::Scan(
            "git clone timeout is too large to represent".to_owned(),
        ));
    };
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) => {
                terminate(child);
                return Err(OrionError::Scan(format!(
                    "could not wait for git clone process: {error}"
                )));
            }
        }

        if Instant::now() >= deadline {
            terminate(child);
            return Err(OrionError::Scan(format!(
                "git clone timed out after {}s",
                timeout.as_secs()
            )));
        }

        std::thread::sleep(Duration::from_millis(20));
    }
}

fn terminate(child: &mut Child) {
    #[cfg(unix)]
    {
        let group = rustix::process::Pid::from_child(child);
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn read_log(log: &mut File) -> String {
    if log.seek(SeekFrom::Start(0)).is_err() {
        return String::new();
    }
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    while buffer.len() < MAX_LOG_BYTES {
        match log.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                let remaining = MAX_LOG_BYTES - buffer.len();
                let take = remaining.min(read);
                buffer.extend_from_slice(&chunk[..take]);
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

fn directory_size(root: &Path) -> Result<u64> {
    let mut total = 0_u64;
    let mut pending = vec![root.to_path_buf()];

    while let Some(directory) = pending.pop() {
        let entries =
            fs::read_dir(&directory).map_err(|error| OrionError::io(&directory, error))?;
        for entry in entries {
            let entry = entry.map_err(|error| OrionError::io(&directory, error))?;
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| OrionError::io(&path, error))?;
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file() {
                let length = entry
                    .metadata()
                    .map_err(|error| OrionError::io(&path, error))?
                    .len();
                total = total.saturating_add(length);
            }
        }
    }

    Ok(total)
}

fn invalid(message: impl Into<String>) -> OrionError {
    OrionError::InvalidInput(message.into())
}

/// Collapse untrusted text to a single printable, length-bounded line.
fn sanitize(raw: &str) -> String {
    let mut out = String::new();
    let mut last_was_space = false;
    for character in raw.chars() {
        let character = if character.is_control() {
            ' '
        } else {
            character
        };
        if character == ' ' {
            if last_was_space {
                continue;
            }
            last_was_space = true;
        } else {
            last_was_space = false;
        }
        out.push(character);
        if out.chars().count() >= MAX_ERROR_CHARS {
            out.push_str("...");
            break;
        }
    }
    out.trim().to_owned()
}

fn quote(raw: &str) -> String {
    format!("{:?}", sanitize(raw))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    use std::path::Path;

    use super::{
        Allowlist, CloneOptions, Resolver, build_clone_invocation, is_disallowed_address,
        validate_git_url,
    };

    #[derive(Default)]
    struct FakeResolver {
        answers: HashMap<String, Vec<IpAddr>>,
    }

    impl FakeResolver {
        fn with(mut self, host: &str, addresses: &[&str]) -> Self {
            let parsed = addresses
                .iter()
                .filter_map(|address| address.parse().ok())
                .collect();
            self.answers.insert(host.to_owned(), parsed);
            self
        }
    }

    impl Resolver for FakeResolver {
        fn resolve(&self, host: &str, _port: u16) -> io::Result<Vec<IpAddr>> {
            self.answers
                .get(host)
                .cloned()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no fake answer for host"))
        }
    }

    fn public(host: &str) -> FakeResolver {
        FakeResolver::default().with(host, &["93.184.216.34"])
    }

    fn args_of(invocation: &super::CloneInvocation) -> Vec<String> {
        invocation
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn rejects_non_https_schemes() {
        let resolver = FakeResolver::default();
        let allowlist = Allowlist::empty();
        for url in [
            "http://example.com/repo.git",
            "file:///tmp/repo",
            "ssh://git@example.com/repo.git",
            "git://example.com/repo.git",
            "ftp://example.com/repo.git",
        ] {
            let result = validate_git_url(url, &resolver, &allowlist);
            assert!(result.is_err(), "expected rejection for {url}");
        }
    }

    #[test]
    fn rejects_userinfo() {
        let resolver = public("example.com");
        let allowlist = Allowlist::empty();
        for url in [
            "https://user:secret@example.com/repo.git",
            "https://user@example.com/repo.git",
            "https://@example.com/repo.git",
        ] {
            let error = validate_git_url(url, &resolver, &allowlist).unwrap_err();
            assert!(
                error.to_string().contains("credentials"),
                "unexpected error for {url}: {error}"
            );
        }
    }

    #[test]
    fn rejects_a_leading_dash() {
        let resolver = public("example.com");
        let allowlist = Allowlist::empty();
        let error =
            validate_git_url("-https://example.com/repo.git", &resolver, &allowlist).unwrap_err();
        assert!(error.to_string().contains("dash"), "{error}");
    }

    #[test]
    fn rejects_non_default_ports() {
        let resolver = public("example.com");
        let allowlist = Allowlist::empty();
        let error = validate_git_url("https://example.com:8443/repo.git", &resolver, &allowlist)
            .unwrap_err();
        assert!(error.to_string().contains("443"), "{error}");

        assert!(
            validate_git_url("https://example.com:443/repo.git", &resolver, &allowlist).is_ok()
        );
    }

    #[test]
    fn rejects_disallowed_literal_addresses() {
        let resolver = FakeResolver::default();
        let allowlist = Allowlist::empty();
        for url in [
            "https://127.0.0.1/repo.git",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/repo.git",
            "https://10.0.0.1/repo.git",
            "https://[::ffff:10.0.0.1]/repo.git",
            "https://192.0.2.10/repo.git",
            "https://[2001:db8::1]/repo.git",
            "https://0.0.0.0/repo.git",
            "https://[fe80::1]/repo.git",
            "https://[fc00::1]/repo.git",
        ] {
            let result = validate_git_url(url, &resolver, &allowlist);
            assert!(result.is_err(), "expected rejection for {url}");
        }
    }

    #[test]
    fn rejects_hosts_resolving_to_private_addresses() {
        let allowlist = Allowlist::empty();
        for resolved in [
            "127.0.0.1",
            "10.1.2.3",
            "169.254.169.254",
            "::1",
            "::ffff:192.168.1.1",
        ] {
            let resolver = FakeResolver::default().with("internal.example", &[resolved]);
            let error =
                validate_git_url("https://internal.example/repo.git", &resolver, &allowlist)
                    .unwrap_err();
            assert!(
                error.to_string().contains("non-public"),
                "unexpected error for {resolved}: {error}"
            );
        }

        let resolver = FakeResolver::default().with("localhost", &["127.0.0.1"]);
        assert!(validate_git_url("https://localhost/repo.git", &resolver, &allowlist).is_err());
    }

    #[test]
    fn rejects_when_any_resolved_address_is_private() {
        let resolver =
            FakeResolver::default().with("mixed.example", &["93.184.216.34", "10.0.0.5"]);
        let allowlist = Allowlist::empty();
        assert!(validate_git_url("https://mixed.example/repo.git", &resolver, &allowlist).is_err());
    }

    #[test]
    fn allowlist_cannot_bypass_address_checks() {
        let resolver = FakeResolver::default().with("internal.example", &["10.0.0.5"]);
        let allowlist = Allowlist::new(["internal.example"]);
        let error = validate_git_url("https://internal.example/repo.git", &resolver, &allowlist)
            .unwrap_err();
        assert!(error.to_string().contains("non-public"), "{error}");
    }

    #[test]
    fn allowlist_restricts_public_hosts_it_does_not_list() {
        let resolver = public("example.com");
        let allowlist = Allowlist::new(["trusted.example"]);
        let error =
            validate_git_url("https://example.com/repo.git", &resolver, &allowlist).unwrap_err();
        assert!(error.to_string().contains("allowlist"), "{error}");
    }

    #[test]
    fn accepts_a_public_host() {
        let resolver = FakeResolver::default().with("example.com", &["93.184.216.34"]);
        let allowlist = Allowlist::new(["example.com"]);
        let validated =
            validate_git_url("https://example.com/org/repo.git", &resolver, &allowlist).unwrap();
        assert_eq!(validated.host(), "example.com");
        assert_eq!(validated.port(), 443);
        assert_eq!(
            validated.address(),
            IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))
        );
        assert!(!validated.is_ip_literal());
    }

    #[test]
    fn classifies_addresses() {
        let allowed = ["93.184.216.34", "1.1.1.1", "2606:4700:4700::1111"];
        for address in allowed {
            let address: IpAddr = address.parse().unwrap();
            assert!(
                !is_disallowed_address(address),
                "{address} should be public"
            );
        }

        let rejected = [
            "0.0.0.0",
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.0.1",
            "169.254.169.254",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.2.1",
            "::",
            "::1",
            "fe80::1",
            "fc00::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.1.1",
            "::ffff:169.254.169.254",
        ];
        for address in rejected {
            let address: IpAddr = address.parse().unwrap();
            assert!(
                is_disallowed_address(address),
                "{address} should be disallowed"
            );
        }

        let mapped: IpAddr = "::ffff:8.8.8.8".parse().unwrap();
        assert!(!is_disallowed_address(mapped));
        assert_eq!(
            mapped,
            IpAddr::V6(Ipv6Addr::from(
                0x0000_0000_0000_0000_0000_ffff_0808_0808_u128
            ))
        );
    }

    #[test]
    fn clone_command_uses_the_hardened_flags() {
        let resolver = FakeResolver::default().with("example.com", &["93.184.216.34"]);
        let validated = validate_git_url(
            "https://example.com/org/repo.git",
            &resolver,
            &Allowlist::empty(),
        )
        .unwrap();

        let invocation = build_clone_invocation(&validated, Path::new("/tmp/orion-clone"), true);

        assert_eq!(invocation.program.to_string_lossy(), "git");
        assert_eq!(
            args_of(&invocation),
            vec![
                "clone",
                "--depth",
                "1",
                "--single-branch",
                "--no-tags",
                "--no-recurse-submodules",
                "-c",
                "protocol.file.allow=never",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "transfer.fsckObjects=true",
                "-c",
                "http.curloptResolve=example.com:443:93.184.216.34",
                "--",
                "https://example.com/org/repo.git",
                "/tmp/orion-clone",
            ]
        );
        let env: Vec<(String, String)> = invocation
            .env
            .iter()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.to_string_lossy().into_owned(),
                )
            })
            .collect();
        assert_eq!(
            env,
            vec![
                ("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()),
                ("GIT_CONFIG_NOSYSTEM".to_owned(), "1".to_owned()),
            ]
        );
    }

    #[test]
    fn pin_can_be_disabled_and_ip_literals_need_no_pin() {
        let resolver = FakeResolver::default().with("example.com", &["93.184.216.34"]);
        let validated = validate_git_url(
            "https://example.com/repo.git",
            &resolver,
            &Allowlist::empty(),
        )
        .unwrap();
        let invocation = build_clone_invocation(&validated, Path::new("/tmp/x"), false);
        assert!(
            !args_of(&invocation)
                .iter()
                .any(|arg| arg.starts_with("http.curloptResolve="))
        );

        let literal = validate_git_url(
            "https://93.184.216.34/repo.git",
            &resolver,
            &Allowlist::empty(),
        )
        .unwrap();
        let invocation = build_clone_invocation(&literal, Path::new("/tmp/x"), true);
        assert!(
            !args_of(&invocation)
                .iter()
                .any(|arg| arg.starts_with("http.curloptResolve="))
        );
    }

    #[test]
    fn max_size_environment_is_parsed_with_a_safe_default() {
        let defaults = CloneOptions::default();
        assert_eq!(defaults.max_bytes, super::DEFAULT_MAX_CLONE_BYTES);
        assert_eq!(defaults.timeout, super::DEFAULT_CLONE_TIMEOUT);
        assert!(defaults.pin_address);
    }
}

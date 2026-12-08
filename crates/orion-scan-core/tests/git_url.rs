//! URL-validation and clone-command tests for `https://` ingestion.
//!
//! Every test here is offline: DNS is replaced by [`FakeResolver`]. The single
//! test that talks to the network is marked `#[ignore]`.

use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::path::Path;

use orion_scan_core::git_url::{
    Allowlist, Resolver, build_clone_invocation, clone_repository, validate_git_url,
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

fn rejected(url: &str, resolver: &FakeResolver, allowlist: &Allowlist) -> String {
    match validate_git_url(url, resolver, allowlist) {
        Ok(validated) => panic!("expected {url} to be rejected, got {validated:?}"),
        Err(error) => error.to_string(),
    }
}

mod git_url {
    use super::*;

    #[test]
    fn non_https_schemes_are_rejected() {
        let resolver = FakeResolver::default();
        let allowlist = Allowlist::empty();
        for url in [
            "http://example.com/repo.git",
            "file:///tmp/repo",
            "ssh://git@example.com/repo.git",
            "git://example.com/repo.git",
        ] {
            let message = rejected(url, &resolver, &allowlist);
            assert!(message.contains("https"), "{url}: {message}");
        }
    }

    #[test]
    fn embedded_credentials_are_rejected() {
        let resolver = public("example.com");
        let allowlist = Allowlist::empty();
        for url in [
            "https://user:secret@example.com/repo.git",
            "https://user@example.com/repo.git",
        ] {
            let message = rejected(url, &resolver, &allowlist);
            assert!(message.contains("credentials"), "{url}: {message}");
        }
    }

    #[test]
    fn a_leading_dash_is_rejected() {
        let resolver = public("example.com");
        let message = rejected(
            "-https://example.com/repo.git",
            &resolver,
            &Allowlist::empty(),
        );
        assert!(message.contains("dash"), "{message}");
    }

    #[test]
    fn blocked_literal_hosts_are_rejected() {
        let resolver = FakeResolver::default();
        let allowlist = Allowlist::empty();
        for url in [
            "https://127.0.0.1/repo.git",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/repo.git",
            "https://10.0.0.1/repo.git",
            "https://[::ffff:10.0.0.1]/repo.git",
            "https://192.168.1.1/repo.git",
            "https://[fe80::1]/repo.git",
            "https://[fc00::1]/repo.git",
            "https://[2001:db8::1]/repo.git",
        ] {
            assert!(
                validate_git_url(url, &resolver, &allowlist).is_err(),
                "expected {url} to be rejected"
            );
        }
    }

    #[test]
    fn a_hostname_resolving_to_a_private_address_is_rejected() {
        let resolver = FakeResolver::default()
            .with("intranet.example", &["10.20.30.40"])
            .with("localhost", &["127.0.0.1"]);
        for host in ["intranet.example", "localhost"] {
            let url = format!("https://{host}/repo.git");
            let message = rejected(&url, &resolver, &Allowlist::empty());
            assert!(message.contains("non-public"), "{url}: {message}");
        }
    }

    #[test]
    fn an_allowlist_never_bypasses_address_checks() {
        let resolver = FakeResolver::default()
            .with("intranet.example", &["10.20.30.40"])
            .with("metadata.example", &["169.254.169.254"]);
        let allowlist = Allowlist::new(["intranet.example", "metadata.example"]);
        for host in ["intranet.example", "metadata.example"] {
            let url = format!("https://{host}/repo.git");
            let message = rejected(&url, &resolver, &allowlist);
            assert!(message.contains("non-public"), "{url}: {message}");
        }
    }

    #[test]
    fn an_allowlist_narrows_public_hosts() {
        let resolver = public("example.com");
        let allowlist = Allowlist::new(["trusted.example"]);
        let message = rejected("https://example.com/repo.git", &resolver, &allowlist);
        assert!(message.contains("allowlist"), "{message}");
    }

    #[test]
    fn non_default_ports_are_rejected() {
        let resolver = public("example.com");
        let message = rejected(
            "https://example.com:8443/repo.git",
            &resolver,
            &Allowlist::empty(),
        );
        assert!(message.contains("443"), "{message}");
    }

    #[test]
    fn a_public_https_url_is_accepted() {
        let resolver = FakeResolver::default().with("example.com", &["93.184.216.34"]);
        let validated = validate_git_url(
            "https://example.com/org/repo.git",
            &resolver,
            &Allowlist::new(["example.com"]),
        )
        .expect("public URL should validate");
        assert_eq!(validated.host(), "example.com");
        assert_eq!(validated.port(), 443);
        assert_eq!(validated.address().to_string(), "93.184.216.34");
    }

    #[test]
    fn clone_command_emits_exactly_the_hardened_flags() {
        let resolver = FakeResolver::default().with("example.com", &["93.184.216.34"]);
        let validated = validate_git_url(
            "https://example.com/repo.git",
            &resolver,
            &Allowlist::empty(),
        )
        .expect("public URL should validate");

        let invocation = build_clone_invocation(&validated, Path::new("/tmp/orion-target"), true);
        let args: Vec<String> = invocation
            .args
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();

        assert_eq!(invocation.program.to_string_lossy(), "git");
        assert_eq!(
            args,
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
                "https://example.com/repo.git",
                "/tmp/orion-target",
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

    /// Real network access. Run explicitly with:
    /// `cargo nextest run -p orion-scan-core git_url --run-ignored ignored-only`
    #[test]
    #[ignore = "network: clones a tiny public repository"]
    fn real_clone_of_a_tiny_public_repository_succeeds() {
        let repo = clone_repository("https://github.com/octocat/Hello-World.git")
            .expect("tiny public repository should clone");
        assert!(repo.root().join(".git").is_dir());
        assert!(repo.root().join("README").is_file());
    }
}

//! Where an installed package came from, as a lockfile records it: the kind of source and, for a registry, a tarball
//! or a Git repository, the server it came from, normalized to its scheme and host. Paths, queries, fragments,
//! credentials and tokens, which private registry URLs can embed, are never kept. And whether its contents changed
//! at the same version: a fingerprint of its integrity hash, never the hash itself.

use serde_json::{Value, json};
use std::collections::BTreeSet;

/// How a package was fetched. A workspace member is never an installed package: dependencies on one point at its
/// member, so there is no `workspace` source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A package registry's tarball (`https://registry.npmjs.org/a/-/a-1.0.0.tgz`), or a version a registry resolved.
    Registry,
    /// A Git repository (`git+ssh://git@github.com/acme/a.git#…`, `github:acme/a#…`).
    Git,
    /// A tarball at any other URL (`https://example.com/a.tgz`).
    Tarball,
    /// A file or directory in the repository (`file:../a`).
    File,
    /// A link to a directory outside the workspace (`link:../a`, Yarn's `portal:`).
    Link,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Registry => "registry",
            Kind::Git => "git",
            Kind::Tarball => "tarball",
            Kind::File => "file",
            Kind::Link => "link",
        }
    }
}

/// An installed package's source: its kind and, where the lockfile or the package manager's configuration names one,
/// the origin it came from (`https://registry.npmjs.org`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Source {
    pub kind: Kind,
    pub host: Option<String>,
}

impl Source {
    pub fn new(kind: Kind, host: Option<String>) -> Self {
        Self { kind, host }
    }

    /// `{"kind": "registry", "host": "https://registry.npmjs.org"}`, without `host` when it isn't known.
    pub fn to_json(&self) -> Value {
        let mut value = json!({"kind": self.kind.name()});
        if let Some(host) = &self.host {
            value["host"] = json!(host);
        }
        value
    }
}

/// An integrity hash a lockfile records for one installed copy of a package: its algorithm and value. It stays in
/// memory: an extraction holds only its [`Integrity`] fingerprint.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hash {
    algorithm: String,
    value: String,
}

/// The integrity hash algorithms in Subresource Integrity strings, strongest first: when a lockfile lists several
/// (`sha512-… sha1-…`), the strongest is the one compared.
const SRI_ALGORITHMS: [&str; 4] = ["sha512", "sha384", "sha256", "sha1"];

impl Hash {
    pub fn new(algorithm: &str, value: &str) -> Self {
        Self {
            algorithm: algorithm.to_owned(),
            value: value.to_owned(),
        }
    }

    /// The SHA-1 a tarball URL's fragment holds (`…/a-1.0.0.tgz#<40 hex digits>`), as Yarn classic records one
    /// without an `integrity` field, written as Subresource Integrity writes it (base64), so it equals the same
    /// digest recorded as `sha1-…`.
    pub fn url_sha1(url: &str) -> Option<Self> {
        let (_, fragment) = url.split_once('#')?;
        let valid = fragment.len() == SHA1_HEX_DIGITS && fragment.bytes().all(|byte| byte.is_ascii_hexdigit());
        if !valid {
            return None;
        }
        let bytes: Vec<u8> = (0..fragment.len())
            .step_by(2)
            .filter_map(|at| u8::from_str_radix(&fragment[at..at + 2], 16).ok())
            .collect();
        Some(Self::new("sha1", &base64(&bytes)))
    }

    /// A Subresource Integrity string's strongest hash (`sha512-…`, of `sha512-… sha1-…`), as npm, pnpm, Yarn classic
    /// and Bun record it; `None` without a hash of a known algorithm.
    pub fn sri(text: &str) -> Option<Self> {
        SRI_ALGORITHMS.iter().find_map(|algorithm| {
            text.split_whitespace()
                .find_map(|hash| hash.strip_prefix(algorithm)?.strip_prefix('-'))
                .filter(|value| !value.is_empty())
                .map(|value| Self::new(algorithm, value))
        })
    }
}

/// Hex digits of a SHA-1 digest.
const SHA1_HEX_DIGITS: usize = 40;

/// The base64 alphabet (RFC 4648), as Subresource Integrity writes digests.
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` in padded base64.
fn base64(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let group = chunk
            .iter()
            .enumerate()
            .fold(0u32, |group, (index, byte)| group | (u32::from(*byte) << (16 - 8 * index)));
        for index in 0..4 {
            if index <= chunk.len() {
                text.push(char::from(BASE64[((group >> (18 - 6 * index)) & 0x3f) as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// An installed package's integrity: the algorithm of the hash the lockfile records and a fingerprint of it, so a
/// comparison tells when a package's contents changed at the same version without the extraction holding the hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Integrity {
    pub algorithm: String,
    pub fingerprint: String,
}

/// How many hex digits of the SHA-256 of an integrity hash its fingerprint keeps: 64 bits. A fingerprint only has to
/// tell one package's two revisions apart, and making a second package whose hash shares it takes about 2⁶⁴ tries.
const FINGERPRINT_HEX_DIGITS: usize = 16;

impl Integrity {
    /// The integrity of every copy of one package, by the distinct `hashes` they record: the first
    /// [`FINGERPRINT_HEX_DIGITS`] hex digits of the SHA-256 of the hash's text, so it can't be read back, and, for copies
    /// that record different hashes, of all of them (and their algorithms joined, `sha1+sha512`), so a change to any
    /// copy changes it. `None` without a hash.
    pub fn of(hashes: &BTreeSet<Hash>) -> Option<Self> {
        let first = hashes.first()?;
        let (algorithm, text) = if hashes.len() == 1 {
            (first.algorithm.clone(), first.value.clone())
        } else {
            let algorithms: BTreeSet<&str> = hashes.iter().map(|hash| hash.algorithm.as_str()).collect();
            let algorithms: Vec<&str> = algorithms.into_iter().collect();
            let values: Vec<String> = hashes.iter().map(|hash| format!("{}-{}", hash.algorithm, hash.value)).collect();
            (algorithms.join("+"), values.join("\n"))
        };
        let digest = projections_extractor_sdk::sha256(&text);
        let hex = digest.strip_prefix("sha256:").unwrap_or(&digest);
        Some(Self {
            algorithm,
            fingerprint: hex[..FINGERPRINT_HEX_DIGITS].to_owned(),
        })
    }

    /// `{"algorithm": "sha512", "fingerprint": "…"}`.
    pub fn to_json(&self) -> Value {
        json!({"algorithm": self.algorithm, "fingerprint": self.fingerprint})
    }
}

/// The ports a scheme uses unless a URL names another, which an origin leaves out.
const DEFAULT_PORTS: [(&str, &str); 4] = [("https", "443"), ("http", "80"), ("ssh", "22"), ("git", "9418")];

/// A URL's origin: its scheme and host, lowercased, and its port unless the scheme's default, with its credentials,
/// path, query and fragment dropped (`https://user:token@NPM.example.net:443/a/-/a.tgz?x#y` is
/// `https://npm.example.net`). A Git transport loses its `git+` (`git+ssh://git@github.com/a` is `ssh://github.com`).
/// `None` for anything that isn't an absolute URL with a host.
pub fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let scheme = scheme.strip_prefix("git+").unwrap_or(&scheme);
    let valid_scheme =
        scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    if !valid_scheme {
        return None;
    }
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    let address = authority.rsplit_once('@').map_or(authority, |(_, address)| address);
    let (host, port) = split_port(address)?;
    let host = host.to_ascii_lowercase();
    let valid_host = !host.is_empty()
        && (host.starts_with('[') && host.ends_with(']') || host.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)));
    if !valid_host {
        return None;
    }
    let default = DEFAULT_PORTS
        .iter()
        .any(|(known, default)| *known == scheme && Some(*default) == port);
    Some(match port {
        Some(port) if !default => format!("{scheme}://{host}:{port}"),
        _ => format!("{scheme}://{host}"),
    })
}

/// An address's host and port (`[::1]:8080` is `[::1]` and `8080`); `None` for a port that isn't a number.
fn split_port(address: &str) -> Option<(&str, Option<&str>)> {
    let split = if address.starts_with('[') {
        address
            .find(']')
            .map(|end| (&address[..=end], address[end + 1..].strip_prefix(':')))
    } else {
        Some(address.split_once(':').map_or((address, None), |(host, port)| (host, Some(port))))
    }?;
    match split.1 {
        Some(port) if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) => None,
        _ => Some(split),
    }
}

/// The Git hosts the npm shorthands name (`github:acme/a`).
const GIT_SHORTHANDS: [(&str, &str); 3] = [
    ("github:", "https://github.com"),
    ("gitlab:", "https://gitlab.com"),
    ("bitbucket:", "https://bitbucket.org"),
];

/// The source a lockfile's resolution names, as npm's and Yarn classic's `resolved`, a pnpm key or a Bun or Yarn
/// Berry resolution write it: a Git URL or shorthand, `file:`, `link:` or `portal:`, or an HTTP URL, which is a
/// registry's tarball when its path is a registry's (`/<name>/-/<file>.tgz`) or `registry` says its origin is a
/// registry's, else a tarball. `None` for anything else, such as a bare version.
pub fn classify(resolution: &str, registry: impl Fn(&str) -> bool) -> Option<Source> {
    if let Some((_, host)) = GIT_SHORTHANDS.iter().find(|(prefix, _)| resolution.starts_with(prefix)) {
        return Some(Source::new(Kind::Git, Some((*host).to_owned())));
    }
    if resolution.starts_with("git+") || resolution.starts_with("git://") || resolution.starts_with("ssh://") {
        return Some(Source::new(Kind::Git, origin(resolution)));
    }
    // An scp-like Git address: `git@github.com:acme/a.git`.
    if let Some((user, rest)) = resolution.split_once('@')
        && !user.contains([':', '/'])
        && let Some((host, _)) = rest.split_once(':')
        && !host.is_empty()
        && !host.contains('/')
    {
        return Some(Source::new(Kind::Git, origin(&format!("ssh://{host}"))));
    }
    if resolution.starts_with("file:") {
        return Some(Source::new(Kind::File, None));
    }
    if resolution.starts_with("link:") || resolution.starts_with("portal:") {
        return Some(Source::new(Kind::Link, None));
    }
    let scheme = resolution.split_once("://").map(|(scheme, _)| scheme.to_ascii_lowercase());
    if !matches!(scheme.as_deref(), Some("http" | "https")) {
        return None;
    }
    let host = origin(resolution)?;
    let path = resolution.split_once("://").map_or("", |(_, rest)| rest);
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let kind = if path.contains("/-/") || registry(&host) {
        Kind::Registry
    } else {
        Kind::Tarball
    };
    Some(Source::new(kind, Some(host)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_keeps_only_the_scheme_and_host_never_credentials_paths_queries_or_tokens() {
        for (url, expected) in [
            (
                "https://registry.npmjs.org/is-number/-/is-number-7.0.0.tgz",
                Some("https://registry.npmjs.org"),
            ),
            (
                "https://ci-bot:s3cr3t-T0KEN@NPM.Example.NET:443/private/@acme/a/-/a-1.0.0.tgz?token=abc123&x=1#frag",
                Some("https://npm.example.net"),
            ),
            ("https://user@npm.example.net:8443/a", Some("https://npm.example.net:8443")),
            ("http://npm.example.net:80/", Some("http://npm.example.net")),
            ("git+ssh://git@github.com/acme/a.git#0123abc", Some("ssh://github.com")),
            ("git+https://oauth2:ghp_TOKEN@github.com/acme/a.git", Some("https://github.com")),
            ("https://[::1]:4873/a", Some("https://[::1]:4873")),
            ("https://npm.example.net:abc/a", None),
            ("file:../a", None),
            ("1.0.0", None),
            ("https:///a", None),
        ] {
            assert_eq!(origin(url).as_deref(), expected, "{url}");
        }
        // Neither origin keeps any part of the credentials, path or query (the messages name only which part).
        let normalized = origin("https://ci-bot:s3cr3t-T0KEN@npm.example.net/private/a.tgz?token=abc123").unwrap();
        let git = origin("git+https://oauth2:ghp_TOKEN@github.com/acme/a.git").unwrap();
        for (index, part) in ["s3cr3t", "T0KEN", "token", "abc123", "private", "ghp_", "oauth2", "ci-bot"]
            .iter()
            .enumerate()
        {
            assert!(!normalized.contains(part) && !git.contains(part), "part {index} kept");
        }
    }

    #[test]
    fn a_resolution_names_its_kind_of_source() {
        let none = |_: &str| false;
        let source = |resolution: &str| classify(resolution, none).map(|source| (source.kind, source.host));
        let host = |host: &str| Some(host.to_owned());
        assert_eq!(
            source("https://registry.npmjs.org/@acme/a/-/a-1.0.0.tgz"),
            Some((Kind::Registry, host("https://registry.npmjs.org")))
        );
        assert_eq!(
            source("https://example.com/a.tgz"),
            Some((Kind::Tarball, host("https://example.com")))
        );
        assert_eq!(
            classify("https://npm.pkg.github.com/download/@acme/a/1.0.0/abc", |origin| origin
                == "https://npm.pkg.github.com")
            .map(|source| source.kind),
            Some(Kind::Registry)
        );
        assert_eq!(
            source("git+ssh://git@github.com/acme/a.git#abc"),
            Some((Kind::Git, host("ssh://github.com")))
        );
        assert_eq!(source("github:acme/a#abc"), Some((Kind::Git, host("https://github.com"))));
        assert_eq!(
            source("git@gitlab.example:acme/a.git"),
            Some((Kind::Git, host("ssh://gitlab.example")))
        );
        assert_eq!(source("file:../a"), Some((Kind::File, None)));
        assert_eq!(source("link:../a"), Some((Kind::Link, None)));
        assert_eq!(source("portal:../a"), Some((Kind::Link, None)));
        assert_eq!(source("1.0.0"), None);
        assert_eq!(source("npm:1.0.0"), None);
    }

    #[test]
    fn integrity_keeps_a_fingerprint_of_the_strongest_hash_never_the_hash() {
        const HASH: &str = "u8L7WJhNsuQ0/r+2iEGT9ULJ0g2WLqWvwbXqBqAqKCgFnzrAKqTW6dMEhQGNY4KNlCs9fK8TN0bVgNwqvdbABQ==";
        let of = |hashes: &[Hash]| Integrity::of(&hashes.iter().cloned().collect());
        let strongest = Hash::sri(&format!("sha1-abc= sha512-{HASH}")).unwrap();
        assert_eq!(strongest, Hash::new("sha512", HASH));
        let integrity = of(std::slice::from_ref(&strongest)).unwrap();
        assert_eq!(integrity.algorithm, "sha512");
        assert_eq!(integrity.fingerprint.len(), FINGERPRINT_HEX_DIGITS);
        assert!(!integrity.to_json().to_string().contains(&HASH[..FINGERPRINT_HEX_DIGITS]));
        assert_ne!(
            of(&[Hash::sri("sha512-other").unwrap()]).unwrap().fingerprint,
            integrity.fingerprint
        );
        assert_eq!(Hash::sri("sha1-abc=").unwrap(), Hash::new("sha1", "abc="));
        assert_eq!(Hash::sri("md5-abc"), None);
        assert_eq!(Hash::sri("sha512-"), None);
        // Yarn classic's URL fragment is the same SHA-1 as its SRI form.
        assert_eq!(
            Hash::url_sha1("https://registry.yarnpkg.com/ms/-/ms-2.1.3.tgz#d40b9d6e40bc5fb1b0e7e2c7f6aedf4b4e8a1c0f"),
            Hash::sri("sha1-1AudbkC8X7Gw5+LH9q7fS06KHA8=")
        );
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(Hash::url_sha1("https://a/b.tgz#main"), None);
        assert_eq!(Hash::url_sha1("https://a/b.tgz"), None);
        assert_eq!(of(&[]), None);
        // Copies that record different hashes have one fingerprint of them all, which a change to either changes.
        let copies = of(&[strongest.clone(), Hash::new("sha1", "abc=")]).unwrap();
        assert_eq!(copies.algorithm, "sha1+sha512");
        assert_ne!(copies.fingerprint, integrity.fingerprint);
        assert_ne!(of(&[strongest, Hash::new("sha1", "abd=")]).unwrap().fingerprint, copies.fingerprint);
    }
}

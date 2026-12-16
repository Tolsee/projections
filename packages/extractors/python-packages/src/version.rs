//! PEP 440 versions: their order, and the release line that tells copies of one package apart.

use std::cmp::Ordering;

/// The release line versions are told apart by: the major version, or `0.<minor>` before 1.0.
pub fn compatible_line(version: &str) -> String {
    let release = version.split(['+', '!']).next_back().unwrap_or(version);
    let parts: Vec<&str> = release
        .split('.')
        .map(|part| part.trim_end_matches(|c: char| !c.is_ascii_digit()))
        .collect();
    match parts.as_slice() {
        ["0", minor, ..] => format!("0.{minor}"),
        [major, ..] if !major.is_empty() => (*major).to_owned(),
        _ => version.to_owned(),
    }
}

/// What [`version_key`] orders versions by.
type Key = (u64, Vec<u64>, (u8, u8, u64), Option<u64>, (bool, u64));

/// A PEP 440 version's ordering key: epoch, release, then development releases
/// before pre-releases (`a`, `b`, `rc`) before the release before its post-releases.
fn version_key(version: &str) -> Option<Key> {
    let version = version.trim().to_ascii_lowercase();
    let version = version.split('+').next().unwrap_or_default();
    let (epoch, version) = match version.split_once('!') {
        Some((epoch, rest)) => (epoch.parse().ok()?, rest),
        None => (0, version),
    };
    let end = version.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(version.len());
    let mut release: Vec<u64> = version[..end]
        .trim_end_matches('.')
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    while release.len() > 1 && release.last() == Some(&0) {
        release.pop();
    }
    let rest = version[end..].trim_start_matches(['.', '-', '_']);
    let number = |text: &str| text.trim_start_matches(['.', '-', '_']).parse::<u64>().unwrap_or(0);
    let (mut pre, mut post, mut dev) = (None, None, None);
    let mut remaining = rest;
    while !remaining.is_empty() {
        let letters = remaining
            .find(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '_'))
            .unwrap_or(remaining.len());
        let (word, tail) = remaining.split_at(letters);
        let digits_end = tail
            .trim_start_matches(['.', '-', '_'])
            .find(|c: char| !c.is_ascii_digit())
            .map_or(tail.len(), |i| i + tail.len() - tail.trim_start_matches(['.', '-', '_']).len());
        let value = number(&tail[..digits_end]);
        match word {
            "a" | "alpha" => pre = Some((0, value)),
            "b" | "beta" => pre = Some((1, value)),
            "rc" | "c" | "pre" | "preview" => pre = Some((2, value)),
            "post" | "rev" | "r" | "" => post = Some(value),
            "dev" => dev = Some(value),
            _ => return None,
        }
        remaining = tail[digits_end..].trim_start_matches(['.', '-', '_']);
    }
    let phase = match (pre, post, dev) {
        (None, None, Some(_)) => (0, 0, 0),
        (Some((rank, n)), _, _) => (1, rank, n),
        _ => (2, 0, 0),
    };
    Some((epoch, release, phase, post, (dev.is_none(), dev.unwrap_or(0))))
}

/// Two versions in PEP 440 order; versions that aren't PEP 440, and ties, by text.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    match (version_key(a), version_key(b)) {
        (Some(left), Some(right)) => left.cmp(&right),
        _ => Ordering::Equal,
    }
    .then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_follow_pep_440() {
        for (lower, higher) in [
            ("1.0.dev1", "1.0a1"),
            ("1.0a1", "1.0b2"),
            ("1.0b2", "1.0rc1"),
            ("1.0rc1", "1.0"),
            ("1.0", "1.0.post1"),
            ("1.0", "1.0.1"),
            ("2.0", "10.0"),
            ("1.0.post1.dev0", "1.0.post1"),
            ("2024.10", "1!0.1"),
        ] {
            assert_eq!(compare_versions(lower, higher), Ordering::Less, "{lower} < {higher}");
        }
        assert_eq!(version_key("1.0"), version_key("1.0.0"));
    }

    #[test]
    fn copies_are_told_apart_by_their_line() {
        assert_eq!(compatible_line("2.1.3"), "2");
        assert_eq!(compatible_line("0.27.2"), "0.27");
        assert_eq!(compatible_line("2024.10.1"), "2024");
        assert_eq!(compatible_line("1!3.0"), "3");
    }
}

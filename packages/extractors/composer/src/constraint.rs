//! Whether a version satisfies a Composer constraint, as Composer's semver rules read one: alternatives (`||`, `|`),
//! all of a conjunction (`,` or a space), comparisons (`>=`, `>`, `<=`, `<`, `!=`, `=`), caret (`^1.2`) and tilde
//! (`~1.2`) ranges, wildcards (`1.2.*`), hyphen ranges (`1.0 - 2.0`), and stability flags (`@dev`), which don't narrow
//! the versions. Used where a requirement names a package by what another replaces or provides. Pre-releases aren't
//! ordered: a comparison that involves one can't be read, and counts as satisfied.

/// The release components a version is compared by (`1.2.3.4`); missing ones are zero.
const PARTS: usize = 4;

/// The operators a term starts with, which may be written apart from their versions.
const OPERATORS: [&str; 9] = [">=", "<=", "!=", "==", ">", "<", "=", "^", "~"];

/// What a constraint writes for a package's own version, in `replace` and `provide`.
pub(crate) const SELF_VERSION: &str = "self.version";

/// A version's release components, without a leading `v`; `None` for a branch (`dev-main`), a pre-release or build
/// (`1.0.0-beta1`, `2.x-dev`), whose ordering this doesn't model, or anything else that isn't a release, so a
/// comparison with one falls back to counting as satisfied.
fn release(version: &str) -> Option<[u64; PARTS]> {
    let core = version.trim().trim_start_matches(['v', 'V']);
    let mut parts = [0; PARTS];
    let mut written = 0;
    for (index, part) in core.split('.').enumerate() {
        *parts.get_mut(index)? = part.parse().ok()?;
        written += 1;
    }
    (written > 0).then_some(parts)
}

/// A bound's version and how many components it writes (`1.2` writes 2), for the ranges that depend on it.
fn bound(text: &str) -> Option<([u64; PARTS], usize)> {
    Some((release(text)?, text.trim_start_matches(['v', 'V']).split('.').count()))
}

/// The version after `parts` with its component at `index` raised by one and those after it zeroed: the exclusive end
/// of a caret, tilde or wildcard range.
fn next(parts: [u64; PARTS], index: usize) -> [u64; PARTS] {
    let mut end = parts;
    end[index] += 1;
    end[index + 1..].fill(0);
    end
}

/// The range `[start, end)` a caret constraint allows: up to the next release of its first non-zero component, or of
/// the last component it writes when every one is zero (`^0.0.3` is `0.0.3` only, `^0.3` is `<0.4`, `^1.2` is `<2`).
fn caret(parts: [u64; PARTS], written: usize) -> ([u64; PARTS], [u64; PARTS]) {
    let significant = parts[..written].iter().position(|part| *part != 0).unwrap_or(written - 1);
    (parts, next(parts, significant))
}

/// The range a tilde constraint allows: its last written component may rise, the one before it is fixed (`~1.2` is
/// `<2`, `~1.2.3` is `<1.3`); a single component behaves as a caret (`~1` is `<2`).
fn tilde(parts: [u64; PARTS], written: usize) -> ([u64; PARTS], [u64; PARTS]) {
    let fixed = written.saturating_sub(2);
    (parts, next(parts, fixed))
}

/// Whether `version` satisfies one term of a conjunction; `None` when the term can't be read.
fn term(version: [u64; PARTS], term: &str) -> Option<bool> {
    let term = term.split('@').next().unwrap_or(term).trim();
    if term.is_empty() || term == "*" {
        return Some(true);
    }
    const COMPARISONS: [&str; 7] = [">=", "<=", "!=", "==", ">", "<", "="];
    if let Some(operator) = COMPARISONS.iter().find(|operator| term.starts_with(**operator)) {
        let other = release(&term[operator.len()..])?;
        return Some(match *operator {
            ">=" => version >= other,
            "<=" => version <= other,
            "!=" => version != other,
            ">" => version > other,
            "<" => version < other,
            _ => version == other,
        });
    }
    let within = |(start, end): ([u64; PARTS], [u64; PARTS])| version >= start && version < end;
    if let Some(rest) = term.strip_prefix('^') {
        let (parts, written) = bound(rest)?;
        return Some(within(caret(parts, written)));
    }
    if let Some(rest) = term.strip_prefix('~') {
        let (parts, written) = bound(rest)?;
        return Some(within(tilde(parts, written)));
    }
    if let Some(prefix) = term.strip_suffix(".*").or_else(|| term.strip_suffix(".x")) {
        let (parts, written) = bound(prefix)?;
        return Some(within((parts, next(parts, written - 1))));
    }
    Some(version == release(term)?)
}

/// Whether `version` satisfies a hyphen range, `low - high`: from `low`, through `high` when it writes every
/// component, else up to the next release of its last written one (`1.0 - 2.0` is `<2.1`).
fn hyphen(version: [u64; PARTS], low: &str, high: &str) -> Option<bool> {
    let (high, written) = bound(high)?;
    let below = if written >= PARTS - 1 {
        version <= high
    } else {
        version < next(high, written - 1)
    };
    Some(version >= release(low)? && below)
}

/// Whether `version` satisfies `constraint`; `None` when either can't be read (a branch, or syntax this doesn't
/// know), which callers treat as satisfied rather than drop a link Composer may well make.
pub(crate) fn satisfies(version: &str, constraint: &str) -> Option<bool> {
    let version = release(version)?;
    // An operator may be written apart from its version (`>= 1.0`), which a conjunction's spaces would split.
    let mut constraint = constraint.to_owned();
    for operator in OPERATORS {
        constraint = constraint.replace(&format!("{operator} "), operator);
    }
    let mut any = false;
    for alternative in constraint.split("||").flat_map(|part| part.split('|')) {
        let satisfied = match alternative.split_once(" - ") {
            Some((low, high)) => hyphen(version, low.trim(), high.trim())?,
            None => {
                let mut all = true;
                for part in alternative.split([',', ' ']).filter(|part| !part.trim().is_empty()) {
                    all &= term(version, part)?;
                }
                all
            }
        };
        any |= satisfied;
    }
    Some(any)
}

/// Whether what a package replaces or provides at `offered` (a version, `self.version` for the package's own
/// `version`, or alternatives of them: `1.1|2.0`) can satisfy a requirement of `required`. An offer that isn't a list
/// of versions (`*`, a range) and anything unreadable count as satisfying it.
pub(crate) fn offers(offered: &str, own: &str, required: &str) -> bool {
    let versions: Vec<&str> = offered
        .split("||")
        .flat_map(|part| part.split('|'))
        .map(|alternative| match alternative.trim() {
            SELF_VERSION => own,
            version => version,
        })
        .collect();
    versions.iter().any(|version| satisfies(version, required).unwrap_or(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carets_tildes_wildcards_and_hyphens_read_as_composer_reads_them() {
        let cases = [
            ("1.4.0", "^1.2", true),
            ("2.0.0", "^1.2", false),
            ("0.3.9", "^0.3", true),
            ("0.4.0", "^0.3", false),
            ("0.0.4", "^0.0.3", false),
            ("1.9.0", "~1.2", true),
            ("1.3.0", "~1.2.3", false),
            ("1.2.7", "1.2.*", true),
            ("2.0.5", "1.0 - 2.0", true),
            ("2.1.0", "1.0 - 2.0", false),
            ("3.0.0", "^1.0 || ^2.0 || ^3.0", true),
            ("3.0.0", "^1.0 || ^2.0", false),
            ("1.5.0", ">=1.0 <2.0", true),
            ("1.5.0", ">=1.0, !=1.5.0", false),
            ("v7.2.0", "^7.0@dev", true),
            ("4.0", "*", true),
            ("1.5.0", ">= 1.0 < 2.0", true),
        ];
        for (version, constraint, expected) in cases {
            assert_eq!(satisfies(version, constraint), Some(expected), "{version} {constraint}");
        }
        assert_eq!(satisfies("dev-main", "^1.0"), None);
        // Pre-releases aren't ordered, so a comparison with one can't be read.
        assert_eq!(satisfies("1.0.0-beta1", "!=1.0.0-beta2"), None);
        assert_eq!(satisfies("1.0.0", ">1.0.0-beta1"), None);
    }

    #[test]
    fn offers_read_self_version_and_lists_and_keep_what_they_cant_read() {
        assert!(offers("3.0.0", "3.8.1", "^1.0 || ^2.0 || ^3.0"));
        assert!(!offers("3.0.0", "3.8.1", "^1.0"));
        assert!(offers("self.version", "2.4.0", "^2.0"));
        assert!(!offers("self.version", "2.4.0", "^3.0"));
        assert!(offers("1.1|2.0", "1.0.0", "^2.0"));
        assert!(offers("*", "1.0.0", "^9.0"));
        assert!(offers("self.version", "dev-main", "^2.0"));
        assert!(offers("1.0.0-beta1", "1.0.0", "!=1.0.0-beta2"));
    }
}

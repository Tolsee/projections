//! Python package names and PEP 508 requirement strings, read far enough to
//! know what a requirement names: its package, extras, version specifier and
//! environment marker.

/// A package name normalized as PyPI and every installer compare them (PEP 503):
/// lowercase, with each run of `-`, `_` and `.` one `-`.
pub fn normalize(name: &str) -> String {
    let mut normalized = String::with_capacity(name.len());
    let mut separator = false;
    for character in name.trim().chars() {
        if matches!(character, '-' | '_' | '.') {
            separator = true;
            continue;
        }
        if separator && !normalized.is_empty() {
            normalized.push('-');
        }
        separator = false;
        normalized.extend(character.to_lowercase());
    }
    normalized
}

/// One requirement: `name[extra,…] specifier ; marker`, or `name @ url`.
#[derive(Debug, Default, PartialEq)]
pub struct Requirement {
    /// The normalized name.
    pub name: String,
    /// The extras it requests (`httpx[http2]`).
    pub extras: Vec<String>,
    /// The version specifier as written (`>=1.2,<2`), without Poetry's parentheses.
    pub specifier: Option<String>,
    /// A direct reference's URL (`name @ https://…`).
    pub url: Option<String>,
    /// Its environment marker, as written.
    pub marker: Option<String>,
}

/// Reads a PEP 508 requirement, and the `name (specifier)` form Poetry writes
/// in lockfile extras. `None` when it doesn't start with a package name.
pub fn parse(text: &str) -> Option<Requirement> {
    let text = text.trim();
    let (body, marker) = match text.split_once(';') {
        Some((body, marker)) => (body.trim(), Some(marker.trim()).filter(|m| !m.is_empty())),
        None => (text, None),
    };
    let end = body
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .unwrap_or(body.len());
    if end == 0 || !body.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    let name = normalize(&body[..end]);
    let mut rest = body[end..].trim_start();
    let mut extras = vec![];
    if let Some(inner) = rest.strip_prefix('[') {
        let close = inner.find(']')?;
        extras = inner[..close].split(',').map(normalize).filter(|extra| !extra.is_empty()).collect();
        rest = inner[close + 1..].trim_start();
    }
    let mut requirement = Requirement {
        name,
        extras,
        marker: marker.map(str::to_owned),
        ..Requirement::default()
    };
    if let Some(url) = rest.strip_prefix('@') {
        requirement.url = Some(url.trim().to_owned()).filter(|url| !url.is_empty());
    } else {
        let specifier = rest.trim().trim_start_matches('(').trim_end_matches(')').trim();
        requirement.specifier = Some(specifier.to_owned()).filter(|s| !s.is_empty());
    }
    Some(requirement)
}

/// The extra a marker selects (`extra == 'socks'`), when it selects one.
pub fn marker_extra(marker: &str) -> Option<String> {
    let at = marker.find("extra")?;
    let rest = marker[at + "extra".len()..].trim_start().strip_prefix("==")?.trim_start();
    let quote = rest.chars().next().filter(|c| *c == '\'' || *c == '"')?;
    let value = &rest[1..];
    value.find(quote).map(|end| normalize(&value[..end]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_compare_as_installers_compare_them() {
        assert_eq!(normalize("Typing_Extensions"), "typing-extensions");
        assert_eq!(normalize("zope.interface"), "zope-interface");
        assert_eq!(normalize("a-_.b"), "a-b");
        assert_eq!(normalize("Django"), "django");
    }

    #[test]
    fn requirements_name_their_package_extras_specifier_and_marker() {
        assert_eq!(
            parse("httpx[http2, Socks]>=0.27,<1 ; python_version < \"3.11\"").unwrap(),
            Requirement {
                name: "httpx".into(),
                extras: vec!["http2".into(), "socks".into()],
                specifier: Some(">=0.27,<1".into()),
                url: None,
                marker: Some("python_version < \"3.11\"".into()),
            }
        );
        assert_eq!(
            parse("socksio (>=1.0.0,<2.0.0)").unwrap().specifier.as_deref(),
            Some(">=1.0.0,<2.0.0")
        );
        assert_eq!(
            parse("tool @ git+https://example.com/tool.git").unwrap().url.as_deref(),
            Some("git+https://example.com/tool.git")
        );
        let bare = parse("Flask").unwrap();
        assert_eq!((bare.name.as_str(), bare.specifier, bare.marker), ("flask", None, None));
        assert!(parse("-e .").is_none());
        assert!(parse("").is_none());
    }

    #[test]
    fn markers_name_the_extra_they_select() {
        assert_eq!(marker_extra("extra == 'standard'").as_deref(), Some("standard"));
        assert_eq!(
            marker_extra("python_version >= \"3.9\" and extra == \"Dev_Tools\"").as_deref(),
            Some("dev-tools")
        );
        assert_eq!(marker_extra("sys_platform == 'win32'"), None);
    }
}

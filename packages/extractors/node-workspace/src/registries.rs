//! The registries a package manager fetches from when its lockfile doesn't record a package's URL: pnpm and Yarn
//! Berry never record a registry package's URL, Bun records only a registry other than its default, and npm may
//! leave `resolved` out (`omit-lockfile-registry-resolved`), and by default fetches a public registry URL from the
//! configured registry instead (`replace-registry-host`). They come from the repository's own configuration
//! (`.npmrc`, `pnpm-workspace.yaml`, `.yarnrc.yml`, `bunfig.toml`), read for the registry settings alone: every other
//! setting, credentials and tokens included, is ignored, and each registry is kept as its origin
//! ([`crate::source::origin`]).

use crate::Manager;
use crate::source::origin;
use anyhow::Result;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// npm's, pnpm's and Bun's registry unless configured otherwise.
const NPM_REGISTRY: &str = "https://registry.npmjs.org";
/// Yarn's registry unless configured otherwise.
const YARN_REGISTRY: &str = "https://registry.yarnpkg.com";

/// A configured registry: its origin, or `None` when the setting can't be read without the environment (`${TOKEN}`).
type Registry = Option<String>;

/// Which registry URLs in npm's lockfile npm fetches from the configured registry instead
/// (`replace-registry-host`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum ReplaceHost {
    /// URLs of the public registry, `registry.npmjs.org` (npm's default).
    #[default]
    Npmjs,
    /// None: each URL is fetched as recorded.
    Never,
    /// Every registry URL.
    Always,
    /// URLs of this host name.
    Host(String),
}

impl ReplaceHost {
    fn parse(value: &str) -> Self {
        match value {
            "npmjs" => Self::Npmjs,
            "never" => Self::Never,
            "always" => Self::Always,
            host => Self::Host(host.to_ascii_lowercase()),
        }
    }
}

/// The registry each package comes from when its lockfile doesn't say: a scope's own, else the default.
#[derive(Debug)]
pub struct Registries {
    default: Registry,
    scopes: BTreeMap<String, Registry>,
    replace_host: ReplaceHost,
}

impl Registries {
    /// The registries `manager` is configured with, reading the configuration files it reads with `read` (relative
    /// to the workspace root, `None` when absent).
    pub fn read(manager: Manager, read: &dyn Fn(&str) -> Result<Option<String>>) -> Result<Self> {
        let npmrc = read(".npmrc")?.map(|text| npmrc(&text)).unwrap_or_default();
        match manager {
            Manager::Npm => Ok(Self::layered(NPM_REGISTRY, [npmrc])),
            Manager::Pnpm => {
                let workspace = read("pnpm-workspace.yaml")?
                    .map(|text| pnpm_workspace(&text).unwrap_or_else(|_| Settings::unknown()))
                    .unwrap_or_default();
                // pnpm-workspace.yaml's `registries` route scopes on top of .npmrc's.
                Ok(Self::layered(NPM_REGISTRY, [npmrc, workspace]))
            }
            Manager::Bun => {
                let bunfig = read("bunfig.toml")?
                    .map(|text| bunfig(&text).unwrap_or_else(|_| Settings::unknown()))
                    .unwrap_or_default();
                // Bun reads .npmrc, and bunfig.toml wins over it.
                Ok(Self::layered(NPM_REGISTRY, [npmrc, bunfig]))
            }
            Manager::YarnBerry => {
                let yarnrc = read(".yarnrc.yml")?
                    .map(|text| yarnrc(&text).unwrap_or_else(|_| Settings::unknown()))
                    .unwrap_or_default();
                Ok(Self::layered(YARN_REGISTRY, [yarnrc]))
            }
            // Yarn classic records every package's URL.
            Manager::YarnClassic => Ok(Self::layered(YARN_REGISTRY, [npmrc])),
        }
    }

    /// The registries of `fallback` overridden by each of `layers` in turn.
    fn layered<const N: usize>(fallback: &str, layers: [Settings; N]) -> Self {
        let mut registries = Self {
            default: Some(fallback.to_owned()),
            scopes: BTreeMap::new(),
            replace_host: ReplaceHost::default(),
        };
        for layer in layers {
            if let Some(default) = layer.default {
                registries.default = default;
            }
            registries.scopes.extend(layer.scopes);
            if let Some(replace_host) = layer.replace_host {
                registries.replace_host = replace_host;
            }
        }
        registries
    }

    /// The origin npm fetches a registry package `name` from when its lockfile records `recorded`: the configured
    /// registry's instead where `replace-registry-host` says npm replaces it (by default, `registry.npmjs.org`'s),
    /// else `recorded`.
    pub fn npm_host(&self, name: &str, recorded: &str) -> Option<String> {
        let replaced = match &self.replace_host {
            ReplaceHost::Npmjs => recorded == NPM_REGISTRY,
            ReplaceHost::Never => false,
            ReplaceHost::Always => true,
            ReplaceHost::Host(host) => hostname(recorded) == Some(host.as_str()),
        };
        if replaced { self.host(name) } else { Some(recorded.to_owned()) }
    }

    /// The origin of the registry package `name` comes from, if it can be known.
    pub fn host(&self, name: &str) -> Option<String> {
        let scope = name
            .starts_with('@')
            .then(|| name.split_once('/').map(|(scope, _)| scope))
            .flatten();
        match scope.and_then(|scope| self.scopes.get(scope)) {
            Some(registry) => registry.clone(),
            None => self.default.clone(),
        }
    }

    /// Whether `origin` is a configured registry's, so a tarball URL there is a registry's.
    pub fn is_registry(&self, origin: &str) -> bool {
        self.origins().contains(origin)
    }

    fn origins(&self) -> BTreeSet<&str> {
        self.default
            .iter()
            .chain(self.scopes.values().flatten())
            .map(String::as_str)
            .collect()
    }
}

/// An origin's host name, without its scheme or port (`npm.example.net` of `https://npm.example.net:4873`).
fn hostname(origin: &str) -> Option<&str> {
    let (_, address) = origin.split_once("://")?;
    match address.strip_prefix('[') {
        Some(_) => address.find(']').map(|end| &address[..=end]),
        None => address.split(':').next(),
    }
}

/// One configuration file's registry settings: the default and each scope's, where it sets them, and npm's
/// `replace-registry-host`.
#[derive(Default)]
struct Settings {
    default: Option<Registry>,
    scopes: BTreeMap<String, Registry>,
    replace_host: Option<ReplaceHost>,
}

impl Settings {
    /// A file that can't be parsed: its registries aren't known, which never fails the extraction (the package
    /// manager says what is wrong with it).
    fn unknown() -> Self {
        Self {
            default: Some(None),
            ..Self::default()
        }
    }
}

/// A registry setting's value as an origin; `None` when its origin names the environment (`${NPM_REGISTRY}`), which
/// this can't read. Environment references in the credentials (`https://ci:${NPM_TOKEN}@npm.example.net`) are dropped
/// with them, so the host is still known.
fn registry(value: &str) -> Registry {
    origin(value).filter(|origin| !origin.contains("${"))
}

/// `.npmrc`'s `registry` and `@scope:registry` settings (ini `key = value` lines, `#` and `;` comments).
fn npmrc(text: &str) -> Settings {
    let mut settings = Settings::default();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with(['#', ';']) {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
        match key.trim() {
            "registry" => settings.default = Some(registry(value)),
            "replace-registry-host" => settings.replace_host = Some(ReplaceHost::parse(value)),
            key => {
                if let Some(scope) = key.strip_suffix(":registry").filter(|scope| scope.starts_with('@')) {
                    settings.scopes.insert(scope.to_owned(), registry(value));
                }
            }
        }
    }
    settings
}

/// A Bun registry setting: a URL, or a table with `url`.
fn bun_registry(value: &toml::Value) -> Option<Registry> {
    match value {
        toml::Value::String(url) => Some(registry(url)),
        toml::Value::Table(table) => table.get("url").and_then(toml::Value::as_str).map(registry),
        _ => None,
    }
}

/// `bunfig.toml`'s `install.registry` and `install.scopes`.
fn bunfig(text: &str) -> Result<Settings> {
    let config: toml::Table = toml::from_str(text)?;
    let install = config.get("install").and_then(toml::Value::as_table);
    let mut settings = Settings {
        default: install.and_then(|install| install.get("registry")).and_then(bun_registry),
        ..Settings::default()
    };
    for (scope, value) in install
        .and_then(|install| install.get("scopes"))
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
    {
        if let Some(registry) = bun_registry(value) {
            let scope = if scope.starts_with('@') {
                scope.clone()
            } else {
                format!("@{scope}")
            };
            settings.scopes.insert(scope, registry);
        }
    }
    Ok(settings)
}

/// `pnpm-workspace.yaml`'s `registries`, in either shape pnpm reads: each registry keyed by its URL, with the
/// `scopes` routed to it (`"@"` for the default) and npm unless its `ecosystem` says otherwise; or, the older shape,
/// each scope's URL, with `default` the default's.
fn pnpm_workspace(text: &str) -> Result<Settings> {
    let config = projections_extractor_sdk::parse_yaml_documents(text, "pnpm-workspace.yaml")?
        .pop()
        .unwrap_or_default();
    let mut settings = Settings::default();
    for (key, entry) in config["registries"].as_object().into_iter().flatten() {
        let mut route = |scope: &str, url: &str| {
            if scope == "@" || scope == "default" {
                settings.default = Some(registry(url));
            } else {
                settings.scopes.insert(scope.to_owned(), registry(url));
            }
        };
        match entry {
            Value::String(url) => route(key, url),
            Value::Object(declaration) if declaration.get("ecosystem").is_none_or(|ecosystem| ecosystem == "npm") => {
                for scope in declaration.get("scopes").and_then(Value::as_array).into_iter().flatten() {
                    if let Some(scope) = scope.as_str() {
                        route(scope, key);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(settings)
}

/// `.yarnrc.yml`'s `npmRegistryServer` and each of `npmScopes`' own.
fn yarnrc(text: &str) -> Result<Settings> {
    let config = crate::lockfile::yaml(text, ".yarnrc.yml")?;
    let server = |value: &Value| value["npmRegistryServer"].as_str().map(registry);
    let mut settings = Settings {
        default: server(&config),
        ..Settings::default()
    };
    for (scope, value) in config["npmScopes"].as_object().into_iter().flatten() {
        if let Some(registry) = server(value) {
            settings.scopes.insert(format!("@{}", scope.trim_start_matches('@')), registry);
        }
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registries(manager: Manager, files: &[(&str, &str)]) -> Registries {
        let read = |name: &str| Ok(files.iter().find(|(file, _)| *file == name).map(|(_, text)| (*text).to_owned()));
        Registries::read(manager, &read).unwrap()
    }

    #[test]
    fn npmrc_registries_keep_only_their_origins_and_never_read_tokens() {
        let registries = registries(
            Manager::Pnpm,
            &[(
                ".npmrc",
                "# comment\nregistry = \"https://npm.example.net/private/path/\"\n@acme:registry=https://ci:secret@acme.example.com/npm/\n@env:registry=${NPM_REGISTRY}\n//npm.example.net/:_authToken=npm_SECRET_TOKEN\nalways-auth=true\n",
            )],
        );
        assert_eq!(registries.host("is-number").as_deref(), Some("https://npm.example.net"));
        assert_eq!(registries.host("@acme/a").as_deref(), Some("https://acme.example.com"));
        assert_eq!(registries.host("@env/a"), None);
        // An environment reference only in the credentials leaves the host known.
        assert_eq!(
            registry("https://ci:${NPM_TOKEN}@registry.example.com/npm/").as_deref(),
            Some("https://registry.example.com")
        );
        assert_eq!(registry("https://${NPM_HOST}/npm/"), None);
        assert!(registries.is_registry("https://acme.example.com"));
        assert!(!format!("{registries:?}").contains("SECRET"));
        assert!(!format!("{registries:?}").contains("secret"));
        assert_eq!(registries.host("@other/a").as_deref(), Some("https://npm.example.net"));
    }

    #[test]
    fn npm_fetches_a_public_registry_url_from_the_configured_registry_unless_told_not_to() {
        let npm = |npmrc: &str| registries(Manager::Npm, &[(".npmrc", npmrc)]);
        let mirror = npm("registry=https://mirror.example.net/\n");
        assert_eq!(mirror.npm_host("a", NPM_REGISTRY).as_deref(), Some("https://mirror.example.net"));
        assert_eq!(
            mirror.npm_host("a", "https://npm.example.net").as_deref(),
            Some("https://npm.example.net")
        );
        let never = npm("registry=https://mirror.example.net/\nreplace-registry-host=never\n");
        assert_eq!(never.npm_host("a", NPM_REGISTRY).as_deref(), Some(NPM_REGISTRY));
        let always = npm("registry=https://mirror.example.net/\nreplace-registry-host=always\n");
        assert_eq!(
            always.npm_host("a", "https://npm.example.net").as_deref(),
            Some("https://mirror.example.net")
        );
        let named = npm("registry=https://mirror.example.net/\nreplace-registry-host=npm.example.net\n");
        assert_eq!(
            named.npm_host("a", "https://npm.example.net").as_deref(),
            Some("https://mirror.example.net")
        );
        assert_eq!(named.npm_host("a", NPM_REGISTRY).as_deref(), Some(NPM_REGISTRY));
        // A host name names its host on any port.
        assert_eq!(
            named.npm_host("a", "https://npm.example.net:4873").as_deref(),
            Some("https://mirror.example.net")
        );
        assert_eq!(hostname("https://[::1]:4873"), Some("[::1]"));
        // Without a configured registry, the public registry is the one fetched.
        assert_eq!(npm("").npm_host("a", NPM_REGISTRY).as_deref(), Some(NPM_REGISTRY));
    }

    #[test]
    fn pnpm_workspace_registries_route_scopes_in_either_shape_over_npmrc() {
        let npmrc = (
            ".npmrc",
            "registry=https://npmrc.example.net\n@acme:registry=https://npmrc.example.net\n",
        );
        let current = registries(
            Manager::Pnpm,
            &[
                npmrc,
                (
                    "pnpm-workspace.yaml",
                    "packages: ['packages/*']\nregistries:\n  https://npm.corp.example.com/:\n    scopes: ['@acme', '@']\n  https://pypi.example.com/simple/:\n    ecosystem: pypi\n",
                ),
            ],
        );
        assert_eq!(current.host("@acme/a").as_deref(), Some("https://npm.corp.example.com"));
        assert_eq!(current.host("a").as_deref(), Some("https://npm.corp.example.com"));
        let older = registries(
            Manager::Pnpm,
            &[
                npmrc,
                (
                    "pnpm-workspace.yaml",
                    "registries:\n  default: https://registry.example.org/\n  '@acme': https://private.example.com/\n",
                ),
            ],
        );
        assert_eq!(older.host("@acme/a").as_deref(), Some("https://private.example.com"));
        assert_eq!(older.host("a").as_deref(), Some("https://registry.example.org"));
        let without = registries(Manager::Pnpm, &[npmrc, ("pnpm-workspace.yaml", "packages: ['packages/*']\n")]);
        assert_eq!(without.host("@acme/a").as_deref(), Some("https://npmrc.example.net"));
    }

    #[test]
    fn each_manager_falls_back_to_its_own_default_registry() {
        assert_eq!(registries(Manager::Npm, &[]).host("a").as_deref(), Some(NPM_REGISTRY));
        assert_eq!(registries(Manager::Bun, &[]).host("a").as_deref(), Some(NPM_REGISTRY));
        assert_eq!(registries(Manager::YarnBerry, &[]).host("a").as_deref(), Some(YARN_REGISTRY));
    }

    #[test]
    fn bunfig_and_yarnrc_registries_are_read() {
        let bun = registries(
            Manager::Bun,
            &[
                (".npmrc", "registry=https://npmrc.example.net\n"),
                (
                    "bunfig.toml",
                    "[install]\nregistry = { url = \"https://user:pass@bun.example.net/\", token = \"SECRET\" }\n[install.scopes]\nacme = \"https://acme.example.com/\"\n",
                ),
            ],
        );
        assert_eq!(bun.host("a").as_deref(), Some("https://bun.example.net"));
        assert_eq!(bun.host("@acme/a").as_deref(), Some("https://acme.example.com"));
        let berry = registries(
            Manager::YarnBerry,
            &[(
                ".yarnrc.yml",
                "npmRegistryServer: \"https://yarn.example.net/\"\nnpmScopes:\n  acme:\n    npmRegistryServer: \"https://acme.example.com\"\n    npmAuthToken: SECRET\n",
            )],
        );
        assert_eq!(berry.host("a").as_deref(), Some("https://yarn.example.net"));
        assert_eq!(berry.host("@acme/a").as_deref(), Some("https://acme.example.com"));
        assert!(!format!("{bun:?}{berry:?}").contains("SECRET"));
    }
}

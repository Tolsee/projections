use super::bun::{segments, strict_json};
use super::pnpm::{pnpm_package, pnpm_target, relative};
use super::yarn_berry::berry_descriptor;
use super::yarn_classic::descriptor_name;
use super::*;

/// The registries `manager` uses in a repository that configures none.
fn defaults(manager: Manager) -> Registries {
    Registries::read(manager, &|_| Ok(None)).unwrap()
}

fn npm(text: &str) -> Result<Lockfile> {
    super::npm(text, &defaults(Manager::Npm))
}

fn pnpm(text: &str) -> Result<Lockfile> {
    super::pnpm(text, &defaults(Manager::Pnpm))
}

fn yarn_classic(text: &str) -> Result<Lockfile> {
    super::yarn_classic(text, &defaults(Manager::YarnClassic))
}

fn yarn_berry(text: &str) -> Result<Lockfile> {
    super::yarn_berry(text, &defaults(Manager::YarnBerry))
}

fn bun(text: &str) -> Result<Lockfile> {
    super::bun::bun(text, &defaults(Manager::Bun))
}

#[test]
fn pnpm_keys_name_package_versions_without_peer_suffixes_across_lockfile_formats() {
    for (key, major, name, version) in [
        ("is-number@7.0.0", 9, "is-number", "7.0.0"),
        ("@scope/pkg@2.0.0(peer@1.0.0)", 9, "@scope/pkg", "2.0.0"),
        ("/is-number@6.0.0(react@18.2.0)", 6, "is-number", "6.0.0"),
        ("/is-number/6.0.0", 5, "is-number", "6.0.0"),
        ("/@scope/pkg/1.0.0_react@16.0.0", 5, "@scope/pkg", "1.0.0"),
    ] {
        assert_eq!(pnpm_package(key, major), Some((name.to_owned(), version.to_owned())), "{key}");
    }
}

#[test]
fn pnpm_references_name_a_version_of_the_key_or_an_aliased_package() {
    let keys: BTreeMap<String, usize> = [
        ("is-number@6.0.0", 0),
        ("react-dom@18.2.0(react@18.2.0)", 1),
        ("/is-number@6.0.0", 2),
        ("/is-number/6.0.0", 3),
    ]
    .map(|(key, index)| (key.to_owned(), index))
    .into();
    let target = |major, key, reference| pnpm_target(&keys, major, key, reference);
    assert_eq!(target(9, "is-number", "6.0.0"), Some(Target::Package(0)));
    assert_eq!(target(9, "number-check", "is-number@6.0.0"), Some(Target::Package(0)));
    assert_eq!(target(9, "react-dom", "18.2.0(react@18.2.0)"), Some(Target::Package(1)));
    assert_eq!(target(6, "is-number", "6.0.0"), Some(Target::Package(2)));
    assert_eq!(target(6, "number-check", "/is-number@6.0.0"), Some(Target::Package(2)));
    assert_eq!(target(5, "is-number", "6.0.0"), Some(Target::Package(3)));
    assert_eq!(target(9, "shared", "link:../shared"), None);
    assert_eq!(relative("packages/api", "../shared"), "packages/shared");
    assert_eq!(relative(".", "packages/api"), "packages/api");
}

#[test]
fn yarn_descriptors_name_the_real_package_of_an_alias() {
    assert_eq!(descriptor_name("is-number@^6.0.0"), Some("is-number"));
    assert_eq!(descriptor_name("@scope/pkg@^1"), Some("@scope/pkg"));
    assert_eq!(descriptor_name("number-check@npm:is-number@^6.0.0"), Some("is-number"));
    assert_eq!(berry_descriptor("a", "^1.0.0"), "a@npm:^1.0.0");
    assert_eq!(berry_descriptor("a", "workspace:*"), "a@workspace:*");
}

#[test]
fn npm_dependencies_resolve_from_the_nearest_node_modules() {
    let lock = npm(r#"{"lockfileVersion":3,"packages":{
            "":{},
            "node_modules/a":{"version":"1.0.0","dependencies":{"b":"^1"}},
            "node_modules/a/node_modules/b":{"version":"1.2.0","dependencies":{"c":"^1"}},
            "node_modules/b":{"version":"2.0.0"},
            "node_modules/c":{"version":"1.0.0"},
            "node_modules/w":{"link":true,"resolved":"packages/w"}
        }}"#)
    .unwrap();
    let names: Vec<_> = lock.packages.iter().map(|p| format!("{}@{}", p.name, p.version)).collect();
    assert_eq!(names, ["a@1.0.0", "b@1.2.0", "b@2.0.0", "c@1.0.0"]);
    assert_eq!(lock.packages[0].dependencies[0].target, Some(Target::Package(1)));
    assert_eq!(lock.packages[1].dependencies[0].target, Some(Target::Package(3)));
    assert_eq!(lock.resolve("", "b", "^2", false), Some(Target::Package(2)));
    assert_eq!(
        lock.resolve("packages/x", "w", "*", true),
        Some(Target::Workspace("packages/w".into()))
    );
}

#[test]
fn unsupported_lockfile_versions_fail() {
    assert!(npm(r#"{"lockfileVersion":1,"dependencies":{}}"#).is_err());
    assert!(pnpm("lockfileVersion: '4.0'\n").is_err());
    assert!(yarn_classic("foo@^1:\n  version \"1.0.0\"\n").is_err());
    let classic = |fields: &str| yarn_classic(&format!("# yarn lockfile v1\n\nfoo@^1:\n  version \"1.0.0\"\n{fields}"));
    assert!(classic("  resolved \"https://a/foo.tgz\"\n  integrity sha512-a\n").is_ok());
    assert!(classic("  resolved \"https://a/foo.tgz\"\n  resolved \"https://b/foo.tgz\"\n").is_err());
    assert!(classic("  integrity sha512-a\n  integrity sha512-b\n").is_err());
    assert!(yarn_berry("foo@npm:^1:\n  version: 1.0.0\n").is_err());
}

#[test]
fn bun_lockfiles_drop_trailing_commas_and_comments_but_not_strings() {
    assert_eq!(strict_json("{\"a\": [1, 2,],\n}"), "{\"a\": [1, 2]\n}");
    assert_eq!(
        strict_json("{\"a,}\": \"x\\\",]\", // note\n \"b\": 1 /* c */ ,}"),
        "{\"a,}\": \"x\\\",]\", \"b\": 1 }"
    );
    assert_eq!(segments("@types/node-fetch/@types/node"), ["@types/node-fetch", "@types/node"]);
    assert_eq!(segments("is-even/is-odd/is-number"), ["is-even", "is-odd", "is-number"]);
    assert_eq!(segments("@scope/pkg"), ["@scope/pkg"]);
}

#[test]
fn bun_dependencies_resolve_from_the_nearest_install_path_and_workspace_overrides() {
    let lock = bun(r#"{
        "lockfileVersion": 1,
        "workspaces": {"": {"name": "app"}, "packages/a": {"name": "a"}},
        "packages": {
            "a": ["a@workspace:packages/a"],
            "b": ["b@2.0.0", "", {"dependencies": {"c": "^1"}}, "sha512-x"],
            "c": ["c@1.0.0", "", {}, "sha512-x"],
            "a/b": ["b@1.0.0", "", {"dependencies": {"c": "^2"}}, "sha512-x"],
            "a/b/c": ["c@2.0.0", "", {}, "sha512-x"],
            "alias": ["c@1.0.0", "", {}, "sha512-x"],
        },
    }"#)
    .unwrap();
    let versions: Vec<String> = lock.packages.iter().map(|p| format!("{}@{}", p.name, p.version)).collect();
    assert_eq!(versions, ["b@1.0.0", "b@2.0.0", "c@1.0.0", "c@2.0.0"]);
    // A workspace's own install comes first, then the top level; the root reads the top level.
    assert_eq!(lock.resolve("packages/a", "b", "^1", false), Some(Target::Package(0)));
    assert_eq!(lock.resolve("", "b", "^2", false), Some(Target::Package(1)));
    assert_eq!(
        lock.resolve("", "a", "workspace:*", true),
        Some(Target::Workspace("packages/a".into()))
    );
    assert_eq!(lock.resolve("", "alias", "npm:c@1", false), Some(Target::Package(2)));
    assert_eq!(lock.resolve("", "missing", "1", false), None);
    // Transitive dependencies resolve from where the package is installed.
    assert_eq!(lock.packages[0].dependencies[0].target, Some(Target::Package(3)));
    assert_eq!(lock.packages[1].dependencies[0].target, Some(Target::Package(2)));
    assert!(bun(r#"{"lockfileVersion": 9, "workspaces": {}, "packages": {}}"#).is_err());
}

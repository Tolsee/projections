//! The names, kinds and prefixes the built-in writes, which an extension's own items stay apart from, and the Cargo
//! facts its resolution reads.

/// The built-in's name, which [`crate::main`] reports its failures under.
pub const EXTRACTOR: &str = "cargo-dependencies";

/// The schema of its extraction.
pub const SCHEMA: &str = "graph/v0";

/// What `metadata.source` says the extraction was read from.
pub const SOURCE: &str = "cargo metadata";

/// Imports the metadata `inputs.metadataPath` names, or runs `cargo metadata` for the revision.
pub const PASS_METADATA: &str = "metadata";
/// Reads the metadata's packages with their stable IDs, what each depends on, and the workspace's members.
pub const PASS_PACKAGES: &str = "packages";
/// Draws each package and its dependencies.
pub const PASS_GRAPH: &str = "graph";

/// The ID prefix of everything the built-in draws: a package is `cargo:<name>:<source>@<line>` (or `@<version>` when
/// two resolved versions share a line), and a local one `cargo:<name>:local` (or `@<directory>` when several share a
/// name). Each part is percent-encoded ([`projections_extractor_sdk::key`]).
pub const PREFIX: &str = "cargo";

/// The entity kind of a resolved package.
pub const PACKAGE: &str = "package";

/// The relationship kind of a package's dependency.
pub const DEPENDS_ON: &str = "depends-on";

/// The confidence of everything the built-in draws: what Cargo resolved.
pub const AUTHORITATIVE: &str = "authoritative";

/// The source of a path package, which cargo metadata leaves out.
pub const LOCAL: &str = "local";

/// The kind of a dependency cargo metadata gives no kind: a normal one, beside `dev` and `build`.
pub const NORMAL: &str = "normal";

/// The cargo metadata format read.
pub const METADATA_VERSION: u64 = 1;

/// The Cargo release that reads `resolver.lockfile-path`, stable since 1.97.
pub const LOCKFILE_PATH_SINCE: (u64, u64) = (1, 97);

/// The manifest `cargo metadata` runs for by default, and the lockfile beside a workspace's.
pub const MANIFEST: &str = "Cargo.toml";
pub const LOCKFILE: &str = "Cargo.lock";

/// The limitation of every extraction of a revision with packages.
pub const RESOLVE: &str = "Cargo resolve includes target-specific dependency conditions; it is not a single-target build graph.";
/// The limitation of an extraction of a revision without a lockfile.
pub const UNLOCKED: &str = "This revision has no Cargo.lock, so Cargo chose each version from the registry as it was at extraction time.";
/// The limitation of an extraction in place by a Cargo that read a lockfile Git ignores.
pub const APPROXIMATE: &str = "Approximate: this revision has no Cargo.lock, but Cargo older than 1.97 read the one Git ignores in the working tree, so versions follow it rather than the revision; Cargo 1.97 or later resolves without it.";

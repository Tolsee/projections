//! The names, kinds and prefixes the built-in writes, which an extension's own items stay apart from, and the NuGet and
//! .NET SDK facts its restore reads.

/// The built-in's name, which [`crate::main`] reports its failures under.
pub const EXTRACTOR: &str = "nuget-dependencies";

/// The schema of its extraction.
pub const SCHEMA: &str = "graph/v0";

/// What `metadata.source` says the extraction was read from.
pub const SOURCE: &str = "NuGet project.assets.json";

/// Imports the assets files `inputs.assetsPaths` names, or restores each project of the revision.
pub const PASS_ASSETS: &str = "assets";
/// Draws each project, its target frameworks, the packages and project references each resolves, and their links.
pub const PASS_GRAPH: &str = "graph";
/// Says how the assets were read, and which projects a restore skipped and why.
pub const PASS_LIMITATIONS: &str = "limitations";

/// The ID prefix of a project, `nuget-project:<path>`; of a target framework, `nuget-target:<path>:<target>`; and of a
/// resolved package or project reference, `nuget-library:<path>:<target>:<lowercase name>`. Each part is
/// percent-encoded ([`projections_extractor_sdk::key`]).
pub const PROJECT_PREFIX: &str = "nuget-project";
pub const TARGET_PREFIX: &str = "nuget-target";
pub const LIBRARY_PREFIX: &str = "nuget-library";

/// The entity kinds: a project, one of its target frameworks (with a runtime identifier, when it has one), a package
/// and a project reference a target resolves.
pub const PROJECT: &str = "project";
pub const TARGET_FRAMEWORK: &str = "target-framework";
pub const PACKAGE: &str = "package";
pub const PROJECT_REFERENCE: &str = "project-reference";

/// The relationship kinds: a project's target framework, a package or project reference a target resolves, the
/// project a project reference is, a resolved library's dependency, and a target's direct dependency.
pub const TARGETS: &str = "targets";
pub const RESOLVED: &str = "resolved";
pub const REFERENCES_PROJECT: &str = "references-project";
pub const DEPENDS_ON: &str = "depends-on";
pub const DIRECT_DEPENDENCY: &str = "direct-dependency";

/// The library type NuGet records for a project reference, beside `package`.
pub const PROJECT_TYPE: &str = "project";

/// The confidence of everything the built-in draws: what the restore resolved.
pub const AUTHORITATIVE: &str = "authoritative";

/// The NuGet assets file versions read: 3, and 4 (.NET SDK 10.0.300 and later), which keys targets by framework alias
/// and records each framework's normalized name.
pub const ASSETS_VERSIONS: [u64; 2] = [3, 4];
/// The version whose project frameworks record their normalized `framework`.
pub const ALIASED_VERSION: u64 = 4;

/// The project files a restore covers by default: every one in the revision.
pub const PROJECT_EXTENSIONS: [&str; 3] = [".csproj", ".fsproj", ".vbproj"];

/// The .NET SDK errors that say a project needs a workload (MAUI, Android, iOS and the like) this installation lacks:
/// NETSDK1147 names the missing workloads, NETSDK1139 a target platform no installed workload provides.
pub const MISSING_WORKLOAD: [&str; 2] = ["NETSDK1147", "NETSDK1139"];

/// Lets a Windows-only project (a `net8.0-windows` target, `UseWPF` or `UseWindowsForms`) restore on Linux and macOS,
/// where the SDK otherwise refuses it with [`WINDOWS_ONLY`]. Only such a project is restored with it: it also makes
/// every project download the Windows targeting packs, which an offline cache or a private feed may not have.
pub const WINDOWS_TARGETING: &str = "-p:EnableWindowsTargeting=true";

/// The .NET SDK error that says a project targets Windows, which this operating system can't restore without
/// [`WINDOWS_TARGETING`].
pub const WINDOWS_ONLY: &str = "NETSDK1100";

/// The NuGet errors that say a package feed couldn't be reached or refused access: NU1301 (a source's service index
/// can't be loaded) and NU1801 (the same as a warning, an error under TreatWarningsAsErrors).
pub const UNREACHABLE_FEED: [&str; 2] = ["NU1301", "NU1801"];

/// HTTP statuses a feed refuses access with, as NuGet reports them.
pub const REFUSED: [&str; 3] = ["401 (Unauthorized)", "403 (Forbidden)", "407 (Proxy Authentication Required)"];

/// The limitation of an extraction whose revisions are each restored, and of one that imports their assets.
pub const RESTORED: &str = "Each revision is restored with the repository's NuGet configuration and feeds, so floating versions resolve to what the feeds offer when it is extracted.";
pub const IMPORTED: &str = "Requires an existing successful restore; no restore is executed.";

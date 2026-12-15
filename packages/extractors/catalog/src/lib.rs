//! The registry of built-in extractors.

use anyhow::{Context as _, Result};
use projections_extractor_sdk::{Context, Descriptor};
use serde_json::{Value, json};

pub use projections_extractor_sdk::{Program, Trust};

mod phrases;
pub use phrases::{FIELD_PHRASES, FieldPhrase, field_phrases};

/// Each built-in extractor's candidacy rules, by extractor: what it accepts and how it selects its inputs, for callers
/// that propose definitions without running it (`projections explore`). They are the extractor's own rules, exposed by
/// its crate, so a caller calls them rather than restating them and can't drift from the extractor.
pub mod candidacy {
    /// Which interpreter `python-public-api` runs, never one inside the repository, so a caller asks the same one.
    pub use projections_extractor_python_public_api::interpreter as python_interpreter;
    /// How `python-public-api` finds the packages a project publishes from its `pyproject.toml`.
    pub use projections_extractor_python_public_api::layout as python_public_api;
    /// The Python a project requires, which `python-public-api`'s interpreter must be at least to parse it.
    pub use projections_extractor_python_public_api::requires as python_requires;
    /// How `typescript-public-api` reads a package's public API from `package.json`.
    pub use projections_extractor_typescript_public_api::manifest as typescript_public_api;
}

type Collect = fn(&Context) -> Result<Value>;

/// Each built-in extractor's identity version, where it is not `1`: what an
/// item's ID means. It changes, and is recorded as the extraction's
/// `provenance.extractor.version`, whenever a release changes how the
/// extractor writes IDs, so an ID recorded against one version (a structural
/// rules exception, say) is never read as naming the same item under another.
/// Raise an extractor's entry in the same change as its IDs.
const IDENTITY_VERSIONS: &[(&str, &str)] = &[
    // 0.3.4 (#440): every non-local package is `cargo:<name>:<source>@<line>`.
    ("cargo-dependencies", "2"),
    // 0.4.1 (#863): a token Nest makes up on every boot is named by what doesn't change: a `mixin()` class by its
    // declared name (`class:QueueOptionsHolder`), a random part of a string token by its module
    // (`CONFIGURABLE_MODULE_OPTIONS[QueueModule]`). Version 3 (#784): a dependency is its requested token and
    // occurrence (`dependsOn:constructor:class:Repository#2`), not its parameter position. Version 2: a package's
    // class token is `class:<name>@<package>`; only kept application classes fall back to their file.
    ("nestjs-di", "4"),
    // 0.4.1 (#784): a dependency is its requested type and occurrence (`dependsOn:constructor:com.example.Repository#2`),
    // not its parameter position.
    ("spring-di", "2"),
    // 0.4.1 (#909): a factory that is an anonymous function is named by the member that declares it and its
    // occurrence there (`…:registration:factory:App:App.Setup::AddCore:lambda#2`), not by the closure and method names
    // its compiler numbers by their place, which shifted whenever the registering library was recompiled. Version 2
    // (#728): a registration is `<service>:registration:<binding>[#n]`, its position its link's `ordinal`.
    ("dotnet-di", "3"),
    // A resource from an undecided `#if` branch is `<name> [<its branch's own test>]`, whatever its siblings.
    ("aspire-app-model", "2"),
];

/// A built-in extractor's identity version (see [`IDENTITY_VERSIONS`]).
pub fn identity_version(id: &str) -> &'static str {
    IDENTITY_VERSIONS
        .iter()
        .find(|(extractor, _)| *extractor == id)
        .map_or("1", |(_, version)| version)
}

/// How long an extractor that only reads files may run by default.
pub const STATIC_TIMEOUT_MS: u64 = 30_000;

/// How long `go-public-api` (and `go-request-flows`, which loads a module the same way) may run by default: about 1.5× the slowest cold run seen, a large root module type-checked
/// with an empty Go build cache on a 2-vCPU runner (traefik 414 s, consul 399 s, dagger 326 s; 14 to 78 s warm). A
/// first run is cold on a fresh CI runner, clone or sweep, so the default is sized for one.
pub const GO_PUBLIC_API_TIMEOUT_MS: u64 = 600_000;

/// How long `nuget-dependencies` may run by default: about 1.5× a cold restore of a large solution on a 2-vCPU runner
/// sharing it with other work (jellyfin: 179 s alone, so it timed out at 180 s beside a sweep).
pub const NUGET_DEPENDENCIES_TIMEOUT_MS: u64 = 420_000;

/// One registered built-in extractor.
pub struct Extractor {
    pub id: &'static str,
    /// How long it may run when its definition sets no `execution.timeoutMs`.
    pub timeout_ms: u64,
    pub descriptor: fn() -> Descriptor,
    pub requires_trust: fn(&Value) -> bool,
    /// Its default relevance hints, given its inputs.
    pub relevance: fn(&Value) -> Vec<String>,
    pub collect: Collect,
}

/// Declares the registry once: each extractor crate supplies its `ID`,
/// `descriptor`, `requires_trust`, `relevance` and `collect`, and the registry
/// its default timeout.
macro_rules! registry {
    ($($module:ident => $timeout:expr),+ $(,)?) => {
        /// Every built-in extractor, in published order.
        const EXTRACTORS: &[Extractor] = &[$(Extractor {
            id: $module::ID,
            timeout_ms: $timeout,
            descriptor: $module::descriptor,
            requires_trust: $module::requires_trust,
            relevance: $module::relevance,
            collect: $module::collect,
        }),+];

        /// Built-in extractor IDs, in published order.
        pub const IDS: &[&str] = &[$($module::ID),+];
    };
}

// Default timeouts: extractors that read files get `STATIC_TIMEOUT_MS`. Those that run a toolchain (a compiler, a
// build, a package manager or a cloud CLI) get three to five minutes, enough for a first run on a cold cache that
// downloads dependencies and builds, with five for the slowest: .NET, Rust, Swift and Terraform builds or plans. A
// default is sized for a cold cache on a 2-vCPU machine, the usual first run: one a trial shows timing out cold is
// raised to about 1.5× its slowest cold run, as `GO_PUBLIC_API_TIMEOUT_MS` and `NUGET_DEPENDENCIES_TIMEOUT_MS` were.
registry!(
    projections_extractor_workspace_dependencies => STATIC_TIMEOUT_MS,
    projections_extractor_repository_map => STATIC_TIMEOUT_MS,
    projections_extractor_typescript_public_api => 180_000,
    projections_extractor_rust_public_api => 300_000,
    projections_extractor_go_public_api => GO_PUBLIC_API_TIMEOUT_MS,
    projections_extractor_go_request_flows => GO_PUBLIC_API_TIMEOUT_MS,
    projections_extractor_swift_public_api => 300_000,
    projections_extractor_python_public_api => STATIC_TIMEOUT_MS,
    projections_extractor_cargo_dependencies => 180_000,
    projections_extractor_swift_package_dependencies => 180_000,
    projections_extractor_xcode_modules => STATIC_TIMEOUT_MS,
    projections_extractor_nuget_dependencies => NUGET_DEPENDENCIES_TIMEOUT_MS,
    projections_extractor_python_dependencies => STATIC_TIMEOUT_MS,
    projections_extractor_bundler_dependencies => STATIC_TIMEOUT_MS,
    projections_extractor_go_dependencies => STATIC_TIMEOUT_MS,
    projections_extractor_mix_dependencies => STATIC_TIMEOUT_MS,
    projections_extractor_composer_dependencies => STATIC_TIMEOUT_MS,
    projections_extractor_terraform_infrastructure => 300_000,
    projections_extractor_terraform_modules => STATIC_TIMEOUT_MS,
    projections_extractor_azure_what_if => 180_000,
    projections_extractor_kubernetes_resources => STATIC_TIMEOUT_MS,
    projections_extractor_aspire_app_model => STATIC_TIMEOUT_MS,
    projections_extractor_github_actions_jobs => STATIC_TIMEOUT_MS,
    projections_extractor_github_agentic_workflows => STATIC_TIMEOUT_MS,
    projections_extractor_tetragon_policies => 180_000,
    projections_extractor_dotnet_public_api => 300_000,
    projections_extractor_dotnet_di => 300_000,
    projections_extractor_effect_di => 180_000,
    projections_extractor_nestjs_di => 180_000,
    projections_extractor_spring_di => projections_extractor_spring_di::DEFAULT_TIMEOUT_MS,
    projections_extractor_openrewrite_data_tables => STATIC_TIMEOUT_MS,
    projections_extractor_efcore_schema => 300_000,
    projections_extractor_django_migrations => STATIC_TIMEOUT_MS,
    projections_extractor_django_schema => 180_000,
    projections_extractor_code_statistics => STATIC_TIMEOUT_MS,
    projections_extractor_prisma_schema => STATIC_TIMEOUT_MS,
    projections_extractor_jpa_schema => STATIC_TIMEOUT_MS,
    projections_extractor_rails_schema => STATIC_TIMEOUT_MS,
    projections_extractor_rails_routes => STATIC_TIMEOUT_MS,
    projections_extractor_ecto_schema => STATIC_TIMEOUT_MS,
    projections_extractor_phoenix_routes => STATIC_TIMEOUT_MS,
    projections_extractor_go_orm_schema => STATIC_TIMEOUT_MS,
    projections_extractor_openapi_spec => STATIC_TIMEOUT_MS,
    projections_extractor_renderer_scenarios => STATIC_TIMEOUT_MS,
    projections_extractor_scip_file_references => 180_000,
    projections_extractor_command_output => 180_000,
);

/// The data attributes that hold only versions, by built-in extractor: written into its template as
/// `presentation.versionAttributes`, so `explore --sweep` can tell a change that only moved versions (a dependency or
/// action bump, or a release's version constant) from one that changed what the projection shows. Extractors not listed are never version-only.
pub const VERSION_ATTRIBUTES: &[(&str, &[&str])] = &[
    // A package's version, and a declaration's range and the version it resolved to.
    ("workspace-dependencies", &["version", "resolved"]),
    ("cargo-dependencies", &["version"]),
    ("nuget-dependencies", &["version"]),
    // A pin's version or revision, and the requirement it was declared with.
    ("swift-package-dependencies", &["version", "revision", "requirement"]),
    // The same, and each project's pin where projects pin a package differently.
    ("xcode-modules", &["version", "revision", "requirement", "resolved"]),
    // An action's ref, a reusable workflow's `@ref`, and the tag or digest of a job's container, a service's image and
    // a Docker step's `docker://` action.
    ("github-actions-jobs", &["ref", "uses", "container", "image", "action"]),
    // A gem's version or a Git source's revision, tag or ref, a requirement, and the Ruby and Bundler versions locked.
    ("bundler-dependencies", &["version", "revision", "tag", "ref", "ruby", "bundler"]),
    // A module's version and replacement, and the `go` and `toolchain` directives.
    ("go-dependencies", &["version", "replace", "go", "toolchain"]),
    ("mix-dependencies", &["version", "revision"]),
    // A package's version and the commit it pins, a requirement and what it resolved to, and the PHP version and other
    // platform packages a project requires.
    (
        "composer-dependencies",
        &["version", "resolved", "reference", "php", "platform", "platformDev"],
    ),
    ("python-dependencies", &["version", "resolved"]),
    // A constant's value (the api/v0 `value` fact), where it's a version or an image reference (`"v0.19.3"`,
    // `"node:22@sha256:…"`): a release that only moves the version a library declares is version churn, not an API
    // change. Only its versions mask, so any other value moving still counts, though a decimal (`1.5` to `2.5`) reads as
    // a version. swift-public-api isn't listed: Swift's symbol graphs don't carry a constant's value.
    ("go-public-api", &["value"]),
    ("rust-public-api", &["value"]),
    ("dotnet-public-api", &["value"]),
    ("typescript-public-api", &["value"]),
];

/// What a built-in extractor's projection tracks, `(singular, plural)`, where the noun is plain: the default
/// `presentation.noun` of a definition that names the extractor and declares none, so a comparison without changes
/// says "No request flow changes" rather than naming the projection's title. A definition's own noun replaces it.
/// Extractors not listed have no default noun, and their definitions name their title.
pub const NOUNS: &[(&str, (&str, &str))] = &[
    ("go-request-flows", ("request flow", "request flows")),
    ("github-actions-jobs", ("workflow", "workflows")),
    // The database renderer's schemas, which its pane called "No schema changes".
    ("django-migrations", ("schema", "schemas")),
    ("django-schema", ("schema", "schemas")),
    ("ecto-schema", ("schema", "schemas")),
    ("efcore-schema", ("schema", "schemas")),
    ("go-orm-schema", ("schema", "schemas")),
    ("jpa-schema", ("schema", "schemas")),
    ("prisma-schema", ("schema", "schemas")),
    ("rails-schema", ("schema", "schemas")),
    // Dependency graphs.
    ("bundler-dependencies", ("dependency", "dependencies")),
    ("cargo-dependencies", ("dependency", "dependencies")),
    ("composer-dependencies", ("dependency", "dependencies")),
    ("go-dependencies", ("dependency", "dependencies")),
    ("mix-dependencies", ("dependency", "dependencies")),
    ("nuget-dependencies", ("dependency", "dependencies")),
    ("python-dependencies", ("dependency", "dependencies")),
    ("swift-package-dependencies", ("dependency", "dependencies")),
    ("workspace-dependencies", ("dependency", "dependencies")),
    // Public APIs and the HTTP APIs a specification or router declares.
    ("dotnet-public-api", ("API", "APIs")),
    ("go-public-api", ("API", "APIs")),
    ("python-public-api", ("API", "APIs")),
    ("rust-public-api", ("API", "APIs")),
    ("swift-public-api", ("API", "APIs")),
    ("typescript-public-api", ("API", "APIs")),
    ("openapi-spec", ("API", "APIs")),
    ("phoenix-routes", ("route", "routes")),
    ("rails-routes", ("route", "routes")),
];

/// The default noun of the built-in extractor `id`, `(singular, plural)` ([`NOUNS`]), or `None` when it has none.
pub fn noun(id: &str) -> Option<(&'static str, &'static str)> {
    NOUNS.iter().find(|(extractor, _)| *extractor == id).map(|(_, noun)| *noun)
}

/// The built-in comparator each extractor's template names, written into every definition explore proposes for it so
/// the definition shows which comparator applies. `api-compatibility` classifies public-API changes as breaking,
/// additive or compatible by the ecosystem's own rules, which the CLI ships; its classifications inform review and
/// never gate CI. Extractors not listed use the default comparator.
pub const COMPARATORS: &[(&str, &str)] = &[
    ("dotnet-public-api", "api-compatibility"),
    ("go-public-api", "api-compatibility"),
    ("rust-public-api", "api-compatibility"),
    ("typescript-public-api", "api-compatibility"),
];

fn template(descriptor: &Descriptor) -> Value {
    let mut template = json!({"id":descriptor.id,"title":descriptor.title,"extractor":descriptor.id,"renderer":descriptor.renderer});
    if let Some(inputs) = &descriptor.template_inputs {
        template["inputs"] = inputs.clone();
    }
    if let Some(execution) = &descriptor.template_execution {
        template["execution"] = execution.clone();
    }
    if let Some((_, attributes)) = VERSION_ATTRIBUTES.iter().find(|(id, _)| *id == descriptor.id) {
        template["presentation"] = json!({"versionAttributes": attributes});
    }
    if let Some((_, comparator)) = COMPARATORS.iter().find(|(id, _)| *id == descriptor.id) {
        template["comparator"] = json!(comparator);
    }
    template
}

fn find(id: &str) -> Option<&'static Extractor> {
    EXTRACTORS.iter().find(|extractor| extractor.id == id)
}

pub fn catalog() -> Value {
    let extractors: Vec<Value> = EXTRACTORS
        .iter()
        .map(|extractor| {
            let descriptor = (extractor.descriptor)();
            let template = template(&descriptor);
            let relevance = hints(extractor, &template["inputs"]);
            let configuration = configuration_of(extractor.id, &template["inputs"]);
            json!({
                "id":descriptor.id,"title":descriptor.title,"description":descriptor.description,
                "schema":descriptor.schema,"renderer":descriptor.renderer,"trust":descriptor.trust.as_str(),
                "access":descriptor.access.as_str(),"determinism":descriptor.determinism.as_str(),
                "inputs":descriptor.inputs,"template":template,"detects":descriptor.detects,
                "relevance":relevance,"configuration":configuration,"timeoutMs":extractor.timeout_ms
            })
        })
        .collect();
    json!({"extractors":extractors})
}

pub fn default_definitions() -> Vec<Value> {
    ["workspace-dependencies"]
        .iter()
        .map(|id| template(&(find(id).unwrap().descriptor)()))
        .collect()
}

/// The default relevance hints of the built-in extractor a definition names, for its inputs: globs, relative to its
/// project, naming the files whose changes may change what it shows. Empty for a custom extractor, and for a built-in
/// any file may change. Soft: they never limit what an extractor reads.
pub fn relevance(definition: &Value) -> Vec<String> {
    definition["extractor"]
        .as_str()
        .and_then(find)
        .map_or_else(Vec::new, |extractor| hints(extractor, &definition["inputs"]))
}

/// The configuration globs of the built-in extractor a definition names, for its inputs: globs, relative to its project,
/// naming repository files that shape what it produces without being what it describes, such as an OpenRewrite recipe.
/// Each extraction records their digests (with the definition's own `configuration`), so a comparison can say when they
/// differ. Empty for a custom extractor and for built-ins that read no such file.
pub fn configuration(definition: &Value) -> Vec<String> {
    definition["extractor"]
        .as_str()
        .map_or_else(Vec::new, |id| configuration_of(id, &definition["inputs"]))
}

/// The built-in extractor `id`'s own configuration globs for `inputs`, from its crate.
fn configuration_of(id: &str, inputs: &Value) -> Vec<String> {
    match id {
        projections_extractor_openrewrite_data_tables::ID => projections_extractor_openrewrite_data_tables::configuration(inputs),
        _ => Vec::new(),
    }
}

/// `extractor`'s relevance hints for `inputs`, each once, in order.
fn hints(extractor: &Extractor, inputs: &Value) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    (extractor.relevance)(inputs)
        .into_iter()
        .filter(|hint| seen.insert(hint.clone()))
        .collect()
}

/// Read-only eligibility; extractors still enforce trust immediately before executing tools.
pub fn requires_trust(definition: &Value) -> bool {
    let Some(id) = definition["extractor"].as_str() else {
        return true;
    };
    find(id).is_some_and(|extractor| (extractor.requires_trust)(&definition["inputs"]))
}

/// Whether the built-in extractor `id`, given `inputs`, only reads files
/// through the Context, so the runner may serve them from Git objects: it
/// declares `access: files`, and these inputs don't make it run a tool (as
/// `swift-package-dependencies` does for `manifest: "dump-package"`), which
/// needs the revision on disk.
pub fn reads_files_only(id: &str, inputs: &Value) -> bool {
    find(id).is_some_and(|extractor| {
        (extractor.descriptor)().access == projections_extractor_sdk::Access::Files && !(extractor.requires_trust)(inputs)
    })
}

/// Whether the built-in extractor `id` reads the project's installed Node
/// packages (its own TypeScript compiler and the types it resolves), so a
/// revision whose JavaScript lockfile differs needs its own install.
pub fn reads_node_packages(id: &str) -> bool {
    matches!(id, "typescript-public-api" | "nestjs-di" | "effect-di")
}

/// A package ecosystem, as the lockfiles pinning the packages a project installs name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ecosystem {
    JavaScript,
    Python,
    Ruby,
    Php,
    DotNet,
    Rust,
    Go,
}

/// Whose installed packages an extractor's run may read: any ecosystem's (a command it runs could read anything), or
/// only these ecosystems'. What a revision's lockfile of another ecosystem pins can't change what it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Packages {
    Any,
    Of(&'static [Ecosystem]),
}

/// The built-ins that may run a tool on a revision in a workspace (access `checkout`, and `swift-package-dependencies`
/// when it runs `swift package dump-package`), and whose packages their runs may read. Every other built-in reads only
/// files, so no installed package. A test keeps every `checkout` built-in listed.
const PACKAGES: &[(&str, Packages)] = &[
    ("azure-what-if", Packages::Of(&[])),
    ("cargo-dependencies", Packages::Of(&[Ecosystem::Rust])),
    ("command-output", Packages::Any),
    ("django-schema", Packages::Of(&[Ecosystem::Python])),
    ("dotnet-di", Packages::Of(&[Ecosystem::DotNet])),
    ("dotnet-public-api", Packages::Of(&[Ecosystem::DotNet])),
    ("efcore-schema", Packages::Of(&[Ecosystem::DotNet])),
    ("go-public-api", Packages::Of(&[Ecosystem::Go])),
    ("go-request-flows", Packages::Of(&[Ecosystem::Go])),
    ("effect-di", Packages::Of(&[Ecosystem::JavaScript])),
    ("nestjs-di", Packages::Of(&[Ecosystem::JavaScript])),
    ("nuget-dependencies", Packages::Of(&[Ecosystem::DotNet])),
    ("rust-public-api", Packages::Of(&[Ecosystem::Rust])),
    // An indexer for any language, which may read that language's installed packages.
    ("scip-file-references", Packages::Any),
    ("spring-di", Packages::Of(&[])),
    ("swift-package-dependencies", Packages::Of(&[])),
    ("swift-public-api", Packages::Of(&[])),
    ("terraform-infrastructure", Packages::Of(&[])),
    ("tetragon-policies", Packages::Of(&[])),
    ("typescript-public-api", Packages::Of(&[Ecosystem::JavaScript])),
];

/// Whose installed packages a run of the built-in extractor `id` may read: [`PACKAGES`]'s entry, none for one that
/// reads only files, and any for an ID no built-in has.
pub fn packages(id: &str) -> Packages {
    match PACKAGES.iter().find(|(listed, _)| *listed == id) {
        Some((_, packages)) => *packages,
        None if find(id).is_some() => Packages::Of(&[]),
        None => Packages::Any,
    }
}

/// The determinism class of the built-in extractor `id` given `inputs`, if it
/// exists: the one it declares, or `environmental` when a `pure` extractor's
/// inputs make it run a tool, whose output depends on the toolchain.
pub fn determinism(id: &str, inputs: &Value) -> Option<projections_extractor_sdk::Determinism> {
    use projections_extractor_sdk::Determinism;
    find(id).map(|extractor| match (extractor.descriptor)().determinism {
        Determinism::Pure if (extractor.requires_trust)(inputs) => Determinism::Environmental,
        declared => declared,
    })
}

/// The scope a built-in extractor's inputs imply: the files it reads when its
/// inputs name them (a workflow, schema files or folders, restored assets), or
/// `None` when it reads the whole revision.
pub fn scope(id: &str, inputs: &Value) -> Option<Vec<String>> {
    let paths = |value: &Value| -> Option<Vec<String>> {
        let paths: Vec<String> = match value {
            Value::String(path) => vec![path.clone()],
            Value::Array(items) => items.iter().map(|item| item.as_str().map(str::to_owned)).collect::<Option<_>>()?,
            _ => return None,
        };
        let paths: Vec<String> = paths
            .into_iter()
            .map(|path| path.trim_start_matches("./").trim_end_matches('/').to_owned())
            .collect();
        (!paths.is_empty() && paths.iter().all(|path| !path.is_empty())).then_some(paths)
    };
    match id {
        "github-actions-jobs" => paths(&inputs["workflowPath"]),
        "prisma-schema" => ["snapshot", "schemas", "schema"]
            .iter()
            .find_map(|name| inputs.get(*name).and_then(paths)),
        // Globs select files anywhere, so only named files and folders scope the sources.
        "jpa-schema" => inputs.get("snapshot").and_then(paths).or_else(|| {
            inputs
                .get("sources")
                .and_then(paths)
                .filter(|paths| !paths.iter().any(|path| path.contains(['*', '?'])))
        }),
        "nuget-dependencies" => paths(&inputs["assetsPaths"]),
        "openrewrite-data-tables" => paths(&inputs["tables"]),
        "openapi-spec" => paths(&inputs["document"]),
        _ => None,
    }
}

/// The programs the built-in extractor a `definition` names runs with its inputs, which Projections never installs:
/// none for one that runs nothing, or that isn't built in. The .NET extractors' `dotnet`, and the SDK it needs, are
/// checked by `projections doctor` itself.
pub fn programs(definition: &Value) -> Vec<projections_extractor_sdk::Program> {
    let inputs = &definition["inputs"];
    let programs: fn(&Value) -> Vec<projections_extractor_sdk::Program> = match definition["extractor"].as_str() {
        Some(projections_extractor_terraform_infrastructure::ID) => projections_extractor_terraform_infrastructure::programs,
        Some(projections_extractor_azure_what_if::ID) => projections_extractor_azure_what_if::programs,
        Some(projections_extractor_cargo_dependencies::ID) => projections_extractor_cargo_dependencies::programs,
        Some(projections_extractor_rust_public_api::ID) => projections_extractor_rust_public_api::programs,
        Some(projections_extractor_go_public_api::ID) => projections_extractor_go_public_api::programs,
        Some(projections_extractor_go_request_flows::ID) => projections_extractor_go_request_flows::programs,
        Some(projections_extractor_swift_package_dependencies::ID) => projections_extractor_swift_package_dependencies::programs,
        Some(projections_extractor_swift_public_api::ID) => projections_extractor_swift_public_api::programs,
        Some(projections_extractor_python_public_api::ID) => projections_extractor_python_public_api::programs,
        Some(projections_extractor_django_schema::ID) => projections_extractor_django_schema::programs,
        Some(projections_extractor_scip_file_references::ID) => projections_extractor_scip_file_references::programs,
        Some(projections_extractor_tetragon_policies::ID) => projections_extractor_tetragon_policies::programs,
        Some(projections_extractor_typescript_public_api::ID) => projections_extractor_typescript_public_api::programs,
        Some(projections_extractor_effect_di::ID) => projections_extractor_effect_di::programs,
        Some(projections_extractor_nestjs_di::ID) => projections_extractor_nestjs_di::programs,
        Some(projections_extractor_spring_di::ID) => projections_extractor_spring_di::programs,
        Some(projections_extractor_command_output::ID) => projections_extractor_command_output::programs,
        _ => return Vec::new(),
    };
    programs(inputs)
}

/// How long the built-in extractor `id` may run when its definition sets no
/// `execution.timeoutMs`, as it declares in the registry.
pub fn default_timeout_ms(id: &str) -> Option<u64> {
    find(id).map(|extractor| extractor.timeout_ms)
}

/// The input of the built-in extractor `id` that names one detected file, when
/// it reads one file of several the repository may hold (a workflow, a
/// committed SCIP index, an API document): explore then proposes it once per
/// file, with that input set.
pub fn per_file_input(id: &str) -> Option<&'static str> {
    match id {
        "github-actions-jobs" => Some("workflowPath"),
        "scip-file-references" => Some("index"),
        "openapi-spec" => Some("document"),
        _ => None,
    }
}

/// Why the lockfile `definition` reads can't be read because of its version (a newer `bun.lock` than
/// `workspace-dependencies` reads, say), as extracting would fail with it; `read` reads a file relative to the project.
/// `projections doctor` and `explore` say it before the extractor runs. `None` for other extractors.
pub fn unsupported_lockfile(definition: &Value, read: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    if definition["extractor"] != projections_extractor_workspace_dependencies::ID {
        return None;
    }
    projections_extractor_workspace_dependencies::unsupported_lockfile(definition, read)
}

/// Whether a Terraform file configures a root module a plan runs in (a backend,
/// HCP Terraform or a provider), read as `terraform-modules` reads it: explore
/// proposes `terraform-infrastructure` where one exists and `terraform-modules`
/// where none does.
pub fn configures_terraform_root(source: &str) -> bool {
    projections_extractor_terraform_modules::configures_root(source)
}

/// Whether a Java or Kotlin source, named by `path`, is one `jpa-schema` discovers (outside test source sets) and
/// declares a JPA `@Entity` class, read as `jpa-schema` reads it: explore proposes `jpa-schema` only where one does,
/// though its detection patterns match every Java and Kotlin file.
pub fn declares_jpa_entity(path: &str, source: &str) -> bool {
    projections_extractor_jpa_schema::discovers(path) && projections_extractor_jpa_schema::declares_entity(path, source)
}

/// The labels of the Django apps with migrations among `files` (sorted), outside test, fixture, example and vendored
/// directories, as `django-migrations` reads them: explore keeps these apps when `django-schema` reads a library's test
/// settings.
pub fn django_app_labels(files: &[String], read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    projections_extractor_django_migrations::app_labels(files, read)
}

/// Whether `jpa-schema` discovers `path` when its inputs don't select sources, so explore needn't read it otherwise.
pub fn jpa_discovers(path: &str) -> bool {
    projections_extractor_jpa_schema::discovers(path)
}

/// Whether a configuration key is a host setting, which `dotnet-di`'s `inputs.appConfiguration` refuses: explore
/// proposes no placeholder for one.
pub fn dotnet_di_host_setting(key: &str) -> bool {
    projections_extractor_dotnet_di::host_setting(key)
}

/// Whether Go source registers a model with xorm or GORM, read as `go-orm-schema` reads registrations: explore
/// proposes that extractor only where a file does.
pub fn registers_go_orm_models(source: &str) -> bool {
    projections_extractor_go_orm_schema::registers_models(source)
}

/// Whether Go source serves HTTP (it imports a router library or registers a net/http handler), read as
/// `go-request-flows` reads it: explore proposes that extractor only for a module with such a source.
pub fn serves_go_http(source: &str) -> bool {
    projections_extractor_go_request_flows::serves_http(source)
}

/// Whether C# source declares an Aspire AppHost (it calls `DistributedApplication.CreateBuilder`), read as
/// `aspire-app-model` reads it: explore proposes that extractor only for a repository with one.
pub fn declares_aspire_app_host(source: &str) -> bool {
    projections_extractor_aspire_app_model::declares_app_host(source)
}

/// Whether the YAML file `path`, one of `files`, declares a Kubernetes object, read as `kubernetes-resources`
/// reads it (a Helm chart's templates declare none): explore proposes that extractor only for a repository with one.
pub fn declares_kubernetes_object(path: &str, files: &[String], source: &str) -> bool {
    use projections_extractor_kubernetes_resources::{declares_object, in_chart_templates};
    !in_chart_templates(path, files) && source.contains("apiVersion") && declares_object(source)
}

/// What a projection of the Aspire AppHosts `app_hosts` reads, as `aspire-app-model` reads them, for the
/// `execution.scope` explore proposes: their projects and the projects they reference. `None` for the whole repository.
pub fn aspire_app_host_scope(app_hosts: &[&str], files: &[String], read: impl Fn(&str) -> Option<String>) -> Option<Vec<String>> {
    projections_extractor_aspire_app_model::scope(app_hosts, files, read)
}

/// Of `candidates`, the directory a committed SCIP index's document paths are relative to, read as
/// `scip-file-references` reads them: explore sets it as the proposal's `inputs.root`.
pub fn scip_document_root<'a>(
    bytes: &[u8],
    candidates: &[&'a str],
    files: &std::collections::BTreeSet<&str>,
    listed: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    projections_extractor_scip_file_references::document_root(bytes, candidates, files, listed)
}

/// Runs the built-in extractor `id` and returns its extraction before Engine
/// normalization. The ID comes from the invocation, not the definition, so a
/// definition may also name the built-in through its command.
pub fn collect(id: &str, cx: &Context) -> Result<Value> {
    let extractor = find(id).with_context(|| format!("No built-in extractor is registered for {id}"))?;
    (extractor.collect)(cx).with_context(|| format!("Extractor {id}"))
}

/// Whether `id` names a built-in extractor.
pub fn exists(id: &str) -> bool {
    find(id).is_some()
}

/// The renderer a built-in extractor's extraction is shown with.
pub fn renderer(id: &str) -> Option<&'static str> {
    find(id).map(|extractor| (extractor.descriptor)().renderer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptors_match_their_registered_ids_and_ids_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for (id, extractor) in IDS.iter().zip(EXTRACTORS) {
            assert_eq!((extractor.descriptor)().id, *id);
            assert_eq!(extractor.id, *id);
            assert!(seen.insert(*id), "{id} is registered twice");
            // An extractor that only reads files is a function of them.
            let descriptor = (extractor.descriptor)();
            if descriptor.access == projections_extractor_sdk::Access::Files {
                assert_eq!(descriptor.determinism, projections_extractor_sdk::Determinism::Pure, "{id}");
            }
        }
        assert_eq!(IDS.len(), EXTRACTORS.len());
    }

    #[test]
    fn every_built_in_that_may_run_a_tool_says_whose_packages_it_reads() {
        for (id, extractor) in IDS.iter().zip(EXTRACTORS) {
            let checkout = (extractor.descriptor)().access == projections_extractor_sdk::Access::Checkout;
            assert!(
                !checkout || PACKAGES.iter().any(|(listed, _)| listed == id),
                "{id} is missing from PACKAGES"
            );
        }
        for (id, _) in PACKAGES {
            assert!(IDS.contains(id), "{id} is no built-in extractor");
        }
        assert_eq!(packages("dotnet-public-api"), Packages::Of(&[Ecosystem::DotNet]));
        assert_eq!(packages("github-actions-jobs"), Packages::Of(&[]));
        assert_eq!(packages("no-such-extractor"), Packages::Any);
    }

    #[test]
    fn identity_versions_name_registered_extractors() {
        for (id, version) in IDENTITY_VERSIONS {
            assert!(IDS.contains(id), "{id} is no built-in extractor");
            assert!(version.parse::<u32>().is_ok_and(|number| number > 1), "{id}: {version}");
        }
        assert_eq!(identity_version("cargo-dependencies"), "2");
        assert_eq!(identity_version("nestjs-di"), "4");
        assert_eq!(identity_version("spring-di"), "2");
        assert_eq!(identity_version("dotnet-di"), "3");
        assert_eq!(identity_version("aspire-app-model"), "2");
        assert_eq!(identity_version("workspace-dependencies"), "1");
    }

    #[test]
    fn extractors_that_only_read_files_keep_the_static_timeout_and_toolchains_get_minutes() {
        for extractor in EXTRACTORS {
            let descriptor = (extractor.descriptor)();
            let id = extractor.id;
            assert!(extractor.timeout_ms <= 3_600_000, "{id} exceeds the longest execution.timeoutMs");
            if descriptor.access == projections_extractor_sdk::Access::Files && descriptor.trust == Trust::None {
                assert_eq!(extractor.timeout_ms, STATIC_TIMEOUT_MS, "{id}");
            } else if descriptor.trust != Trust::None {
                // Minutes: three to five, or what a cold run on a small machine was seen to need.
                assert!(
                    (180_000..=300_000).contains(&extractor.timeout_ms)
                        || [GO_PUBLIC_API_TIMEOUT_MS, NUGET_DEPENDENCIES_TIMEOUT_MS].contains(&extractor.timeout_ms),
                    "{id}"
                );
            }
            // A proposal relies on the default rather than writing a shorter timeout of its own.
            if let Some(timeout) = descriptor
                .template_execution
                .as_ref()
                .and_then(|execution| execution["timeoutMs"].as_u64())
            {
                assert!(timeout >= extractor.timeout_ms, "{id}'s template shortens its default");
            }
        }
        assert_eq!(default_timeout_ms("dotnet-di"), Some(300_000));
        assert_eq!(default_timeout_ms("github-actions-jobs"), Some(STATIC_TIMEOUT_MS));
        assert_eq!(default_timeout_ms("no-such-extractor"), None);
    }

    #[test]
    fn public_api_templates_name_the_api_compatibility_comparator() {
        let catalog = catalog();
        let comparator = |id: &str| {
            catalog["extractors"]
                .as_array()
                .unwrap()
                .iter()
                .find(|extractor| extractor["id"] == id)
                .unwrap()["template"]["comparator"]
                .clone()
        };
        for id in ["dotnet-public-api", "go-public-api", "rust-public-api", "typescript-public-api"] {
            assert_eq!(comparator(id), "api-compatibility", "{id}");
        }
        // Only the ecosystems the comparator has rules for.
        assert!(comparator("swift-public-api").is_null());
        assert!(comparator("workspace-dependencies").is_null());
    }
}

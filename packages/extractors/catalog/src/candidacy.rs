//! Each built-in extractor's candidacy rules, by extractor: what it accepts and how it selects its inputs, for callers
//! that propose definitions without running it (`projections explore`). They are the extractor's own rules, exposed by
//! its crate, so a caller calls them rather than restating them and can't drift from the extractor.

/// Whether a YAML file declares a Kubernetes object, which `kubernetes-resources` needs one to.
pub use projections_extractor_kubernetes_resources::declares_object as declares_kubernetes_object;
/// How `php-public-api` reads a Composer package's sources from `composer.json`, and tells a library from an
/// application.
pub use projections_extractor_php_public_api::composer as php_public_api;
/// The directories (`""` or ending in `/`) of the Laravel applications among `files`: each whose composer.json requires
/// laravel/framework and that has `artisan`, route files or migrations, outside vendored, test and fixture directories,
/// as `laravel-schema` and `laravel-routes` find them. Explore proposes those extractors only for files in one.
pub use projections_extractor_php_support::laravel::applications as laravel_applications;
/// Which interpreter `python-public-api` runs, never one inside the repository, so a caller asks the same one.
pub use projections_extractor_python_public_api::interpreter as python_interpreter;
/// How `python-public-api` finds the packages a project publishes from its `pyproject.toml`.
pub use projections_extractor_python_public_api::layout as python_public_api;
/// The Python a project requires, which `python-public-api`'s interpreter must be at least to parse it.
pub use projections_extractor_python_public_api::requires as python_requires;
/// How `typescript-public-api` reads a package's public API from `package.json`.
pub use projections_extractor_typescript_public_api::manifest as typescript_public_api;

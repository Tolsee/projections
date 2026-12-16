//! The names, kinds and prefixes the built-in writes, which an extension's own items stay apart from.

/// The built-in's name, which [`crate::main`] reports its failures under.
pub const EXTRACTOR: &str = "swift-package-dependencies";

/// The schema of its extraction.
pub const SCHEMA: &str = "graph/v0";

/// Reads the root package's manifest and, breadth first, every local package it depends on inside the project.
pub const PASS_PACKAGES: &str = "packages";
/// Reads the versions the root package's `Package.resolved` pins.
pub const PASS_PINS: &str = "pins";
/// Draws each package's targets and products, what each target depends on and the external packages they come from.
pub const PASS_GRAPH: &str = "graph";
/// Says which version-specific manifests a static read left out.
pub const PASS_LIMITATIONS: &str = "limitations";

/// The ID prefix of everything the built-in draws: a target is `swiftpm:<place>:target:<name>`, a product
/// `swiftpm:<place>:product:<name>` and an external package `swiftpm:package:<identity>`, where `<place>` is the
/// package's directory relative to the root package's (`.` for the root package). Each part is percent-encoded
/// ([`projections_extractor_sdk::key`]).
pub const PREFIX: &str = "swiftpm";

/// The entity kinds: a package's target and product, and a package it depends on that the project doesn't hold.
pub const TARGET: &str = "target";
pub const PRODUCT: &str = "product";
pub const EXTERNAL_PACKAGE: &str = "external-package";

/// The relationship kinds: a product's target, and a target's dependency on a target or product.
pub const INCLUDES: &str = "includes";
pub const DEPENDS_ON: &str = "depends-on";

/// The confidence of everything the built-in draws: what the manifests declare.
pub const AUTHORITATIVE: &str = "authoritative";

/// A package's manifest and pins, by name.
pub const MANIFEST: &str = "Package.swift";
pub const RESOLVED: &str = "Package.resolved";

/// The prefix and extension of a version-specific manifest, `Package@swift-6.0.swift`, which SwiftPM reads instead of
/// [`MANIFEST`] with a matching toolchain.
pub const VARIANT_PREFIX: &str = "Package@swift-";
pub const VARIANT_EXTENSION: &str = ".swift";

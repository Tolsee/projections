//! The library's limits.

/// The largest SCIP index read, in bytes.
pub const MAX_INDEX_BYTES: usize = 128 * 1024 * 1024;
/// Symbols listed per relationship; `symbolCount` reports the full number.
pub const MAX_SYMBOLS: usize = 50;
/// Reference locations kept as a relationship's evidence; `references` counts them all.
pub const MAX_EVIDENCE: usize = 25;
/// How many of a committed index's documents [`crate::document_root`] checks.
pub const DOCUMENT_SAMPLE: usize = 20;

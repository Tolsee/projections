//! The library's limits.

/// How deeply a template expression's calls, and the parameters and variables they read, may nest before
/// [`crate::Expressions::evaluate`] gives up on it: Bicep's literal names nest a few levels, and a template whose
/// variables refer to each other in a cycle would otherwise never finish.
pub const MAX_EXPRESSION_DEPTH: usize = 16;

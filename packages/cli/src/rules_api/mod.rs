//! The Inspector API's structural rules, for editors: listing and running a
//! projection's rule tests (`GET /api/rule-tests`, `POST /api/rule-tests/run`),
//! as the comparator tests' routes do for comparator files, and enforcing the
//! rules on the working tree's extraction (`POST /api/enforce`), each finding
//! located where an editor shows it.
//!
//! Rule tests run in the sandboxed rules interpreter and read nothing but the
//! rules and tests files, so neither route needs trust. Enforcing extracts the
//! working tree, which runs a repository extractor only as trust allows.

mod enforce;
mod located;
mod rule_tests;

pub use enforce::{EnforceRequest, enforce};
pub use located::unenforceable;
pub use rule_tests::{RunRequest, list, run};

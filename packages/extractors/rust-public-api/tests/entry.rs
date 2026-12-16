//! The entry's own rules: when it needs trust.

use projections_extractor_rust_public_api::requires_trust;
use serde_json::json;

#[test]
fn importing_rustdoc_json_needs_no_trust() {
    assert!(!requires_trust(&json!({"rustdocJson": "api.json"})));
    assert!(requires_trust(&json!({})));
}

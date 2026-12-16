//! `inputs.manifest: "dump-package"`: SwiftPM evaluates each package's manifest, with trust.

use projections_extractor_sdk::{Output, testing};
use projections_extractor_swift_package_dependencies::{ID, collect};
use serde_json::json;
use std::path::Path;
use std::sync::{Arc, Mutex};

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").canonicalize().unwrap()
}

#[test]
fn dump_package_runs_swiftpm_for_each_package_and_needs_trust() {
    let root = fixtures();
    let definition = json!({"id": "swift", "extractor": ID, "inputs": {"root": "harbor", "manifest": "dump-package", "swiftPath": "/opt/swift/bin/swift"}});
    let untrusted = format!("{:#}", collect(&testing::context(&root, definition.clone())).unwrap_err());
    assert!(untrusted.contains("trust"), "{untrusted}");
    let runs: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let recorded = Arc::clone(&runs);
    let cx = testing::trusted(&root, definition).with_tools(move |call| {
        recorded.lock().unwrap().push(call.argv.to_vec());
        let package = &call.argv[3];
        let dump = if package.ends_with("Telemetry") {
            "harbor-packages-telemetry.dump.json"
        } else {
            "harbor.dump.json"
        };
        Ok(Output {
            stdout: std::fs::read_to_string(fixtures().join(dump))?,
            stderr: String::new(),
        })
    });
    let extraction = collect(&cx).unwrap();
    let runs = runs.lock().unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0][..3], ["/opt/swift/bin/swift", "package", "--package-path"]);
    assert_eq!(runs[0].last().unwrap(), "dump-package");
    assert!(
        runs[1][3].replace('\\', "/").ends_with("harbor/Packages/Telemetry"),
        "{:?}",
        runs[1]
    );
    assert_eq!(extraction["metadata"]["packages"][1]["manifest"], "dump-package");
}

#[test]
fn a_relative_swift_is_from_the_root_package_for_every_package_it_dumps() {
    let root = fixtures();
    let definition =
        json!({"id": "swift", "extractor": ID, "inputs": {"root": "harbor", "manifest": "dump-package", "swiftPath": "./bin/swift"}});
    let runs: Arc<Mutex<Vec<String>>> = Arc::default();
    let recorded = Arc::clone(&runs);
    let cx = testing::trusted(&root, definition).with_tools(move |call| {
        recorded.lock().unwrap().push(call.argv[0].clone());
        let dump = if call.argv[3].ends_with("Telemetry") {
            "harbor-packages-telemetry.dump.json"
        } else {
            "harbor.dump.json"
        };
        Ok(Output {
            stdout: std::fs::read_to_string(fixtures().join(dump))?,
            stderr: String::new(),
        })
    });
    collect(&cx).unwrap();
    let runs = runs.lock().unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0], runs[1], "the same swift for every package");
    assert!(runs[0].replace('\\', "/").ends_with("/harbor/./bin/swift"), "{runs:?}");
}

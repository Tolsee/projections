//! xcode-modules' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and input,
//! byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_sdk::{repository_files, testing};
use projections_extractor_xcode_modules::collect;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

/// Compares `actual` with the file at `path`, byte for byte, or writes it there with `PROJECTIONS_UPDATE_GOLDEN=1`.
fn golden(path: &Path, actual: &str) {
    if std::env::var("PROJECTIONS_UPDATE_GOLDEN").as_deref() == Ok("1") {
        fs::write(path, actual).unwrap();
        return;
    }
    let expected =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}; set PROJECTIONS_UPDATE_GOLDEN=1 to write it", path.display()));
    assert!(
        expected == actual,
        "{} differs from the output; set PROJECTIONS_UPDATE_GOLDEN=1 to accept:\n{actual}",
        path.display()
    );
}

/// Pins what collecting `root` with `inputs` writes: the extraction as `<name>.json` (or the failure as `<name>.txt`),
/// and its diagnostics as `<name>.diagnostics.txt` when it has any.
fn check(name: &str, root: &Path, inputs: Value) {
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens");
    fs::create_dir_all(&goldens).unwrap();
    let root = root.canonicalize().unwrap();
    let files = repository_files(&root).unwrap();
    let definition = json!({"id": "xcode", "extractor": "xcode-modules", "inputs": inputs});
    let cx = testing::context(&root, definition).with_files(files);
    match testing::extract(&cx, collect) {
        Ok(extraction) => golden(
            &goldens.join(format!("{name}.json")),
            &format!("{}\n", serde_json::to_string_pretty(&extraction).unwrap()),
        ),
        Err(error) => golden(&goldens.join(format!("{name}.txt")), &format!("{error:#}\n")),
    }
    let diagnostics = cx.diagnostics();
    let file = goldens.join(format!("{name}.diagnostics.txt"));
    if !diagnostics.is_empty() || file.exists() {
        golden(&file, &diagnostics);
    }
}

fn harbor() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/harbor-app")
}

fn copy(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &destination.join(entry.file_name()));
        } else {
            fs::copy(entry.path(), destination.join(entry.file_name())).unwrap();
        }
    }
}

/// Rewrites the file at `path` with `edit`, checking that it changes it.
fn edit(path: &Path, edit: impl Fn(&str) -> String) {
    let text = fs::read_to_string(path).unwrap();
    let edited = edit(&text);
    assert_ne!(edited, text, "{} is unchanged", path.display());
    fs::write(path, edited).unwrap();
}

/// Pins the Harbor fixture with its project file edited by `change`.
fn check_edited(name: &str, change: impl Fn(&str) -> String) {
    let root = tempfile::tempdir().unwrap();
    copy(&harbor(), root.path());
    edit(&root.path().join("Harbor.xcodeproj/project.pbxproj"), change);
    check(name, root.path(), json!({}));
}

/// A local package reference Harbor's project has, and the end of the section holding it.
const TELEMETRY: &str = "relativePath = Packages/Telemetry;";
const LOCAL_END: &str = "/* End XCLocalSwiftPackageReference section */";
/// Another reachable package reference declaring Telemetry, which must not stand in for an explicit one.
const ANOTHER_TELEMETRY: &str = "000000000000000000000001 = {isa = XCLocalSwiftPackageReference; relativePath = Packages/Telemetry;};\n/* End XCLocalSwiftPackageReference section */";

#[test]
fn every_fixture_and_input_writes_its_golden_output() {
    let harbor = harbor();
    check("harbor", &harbor, json!({}));
    check("projects-one", &harbor, json!({"projects": ["Harbor.xcodeproj"]}));
    check("projects-trailing-slash", &harbor, json!({"projects": ["Harbor.xcodeproj/"]}));
    check("projects-missing", &harbor, json!({"projects": ["Other.xcodeproj"]}));
    check("projects-empty", &harbor, json!({"projects": []}));
    check("projects-not-xcodeproj", &harbor, json!({"projects": ["Harbor"]}));
    check("projects-not-a-list", &harbor, json!({"projects": "Harbor.xcodeproj"}));
    check("configuration-debug", &harbor, json!({"configuration": "Debug"}));
    check("configuration-release", &harbor, json!({"configuration": "Release"}));
    check("configuration-missing", &harbor, json!({"configuration": "Staging"}));
    check("configuration-not-text", &harbor, json!({"configuration": 7}));
    check("imports-false", &harbor, json!({"imports": false}));
    check("imports-invalid", &harbor, json!({"imports": "no"}));
    check(
        "imports-false-named-debug",
        &harbor,
        json!({"imports": false, "projects": ["Harbor.xcodeproj"], "configuration": "Debug"}),
    );

    // A revision without any project, before the app was added.
    let absent = tempfile::tempdir().unwrap();
    fs::write(absent.path().join("README.md"), "# Harbor\n").unwrap();
    check("absent", absent.path(), json!({}));

    // Two copies of the app, an iOS and a macOS one, whose Package.resolved pin swift-collections differently.
    let several = tempfile::tempdir().unwrap();
    for app in ["App", "Mac"] {
        copy(&harbor, &several.path().join(app));
    }
    edit(
        &several
            .path()
            .join("Mac/Harbor.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved"),
        |text| text.replace("\"version\" : \"1.7.6\"", "\"version\" : \"1.8.0\""),
    );
    check("conflicting-pins", several.path(), json!({}));
    check(
        "projects-several",
        several.path(),
        json!({"projects": ["App/Harbor.xcodeproj", "Mac/Harbor.xcodeproj"]}),
    );
    check(
        "projects-one-of-several",
        several.path(),
        json!({"projects": ["Mac/Harbor.xcodeproj"]}),
    );
    check(
        "projects-one-missing",
        several.path(),
        json!({"projects": ["App/Harbor.xcodeproj", "Gone.xcodeproj"]}),
    );

    // The limitation #1067 reports: a local package outside the repository isn't read.
    check_edited("local-package-outside", |text| {
        text.replace(TELEMETRY, "relativePath = ../Packages/Telemetry;")
            .replace(LOCAL_END, ANOTHER_TELEMETRY)
    });
    check_edited("local-package-absolute", |text| {
        text.replace(TELEMETRY, "relativePath = /opt/Packages/Telemetry;")
    });
    check_edited("local-package-climb", |text| {
        text.replace(TELEMETRY, "relativePath = Packages/../Packages/Telemetry;")
    });
    check_edited("package-reference-without-isa", |text| {
        text.replace("isa = XCLocalSwiftPackageReference;", "")
            .replace(LOCAL_END, ANOTHER_TELEMETRY)
    });
    let without_package = |text: &str| {
        text.replace(
            "\t\t\tpackage = 25614AEF581B3B88D6796DC1 /* XCLocalSwiftPackageReference \"Packages/Telemetry\" */;\n",
            "",
        )
    };
    check_edited("product-without-package", without_package);
    check_edited("product-without-package-unknown", |text| {
        without_package(text).replace("productName = Telemetry;", "productName = Unknown;")
    });
    // Sources the project lists that the revision lacks: generated at build time, or ignored by Git.
    check_edited("missing-source", |text| {
        text.replace("path = Berth.swift; sourceTree", "path = Generated/Berth.g.swift; sourceTree")
    });
    check_edited("missing-sources", |text| {
        text.replace("path = Berth.swift; sourceTree", "path = Generated/Berth.g.swift; sourceTree")
            .replace("path = Schedule.swift; sourceTree", "path = Generated/Schedule.g.swift; sourceTree")
    });
}

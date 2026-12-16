//! nuget-dependencies' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_nuget_dependencies::collect;
use projections_extractor_sdk::{Context, Failure, Output, canonical, repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/nuget/project.assets.json");

fn assets() -> Value {
    serde_json::from_str(&fs::read_to_string(ASSETS).unwrap()).unwrap()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn definition(inputs: Value) -> Value {
    json!({"id": "nuget", "extractor": "nuget-dependencies", "renderer": "dependencies", "inputs": inputs})
}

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

/// Pins what collecting with `cx` writes: the extraction as `<name>.json` (or the failure as `<name>.txt`), and its
/// diagnostics as `<name>.diagnostics.txt` when it has any.
fn check(name: &str, cx: &Context) {
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens");
    fs::create_dir_all(&goldens).unwrap();
    match testing::extract(cx, collect) {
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

/// An untrusted context importing `inputs` from `root`, with its files.
fn imported(root: &Path, inputs: Value) -> Context {
    testing::context(root, definition(inputs)).with_files(repository_files(root).unwrap())
}

/// A scratch directory, canonical as the context reads it.
fn scratch() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let root = canonical(directory.path()).unwrap();
    (directory, root)
}

/// A trusted context whose `dotnet restore` writes, for each project, what `restore` makes of the fixture's assets
/// (`None` for no assets), or fails as `restore` does.
fn restoring(root: &Path, inputs: Value, restore: fn(&str, Value) -> Result<Option<Value>, Failure>) -> Context {
    testing::trusted(root, definition(inputs))
        .with_files(repository_files(root).unwrap())
        .with_tools(move |call| {
            let stdout = match call.argv[1].as_str() {
                "nuget" => format!("global-packages: {}/.nuget/packages/\n", call.environment["DOTNET_CLI_HOME"]),
                "restore" => {
                    let output = call
                        .argv
                        .iter()
                        .find_map(|arg| arg.strip_prefix("-p:MSBuildProjectExtensionsPath="))
                        .unwrap();
                    let project = Path::new(&call.argv[2]).file_name().unwrap().to_str().unwrap();
                    if let Some(assets) = restore(project, assets())? {
                        fs::create_dir_all(output)?;
                        fs::write(Path::new(output).join("project.assets.json"), assets.to_string())?;
                    }
                    String::new()
                }
                other => panic!("Unexpected dotnet {other}"),
            };
            Ok(Output {
                stdout,
                stderr: String::new(),
            })
        })
}

/// How the stand-in restores each project: `App.csproj` as the fixture, the others failing as projects that need a
/// workload, a feed, or properties their build passes do.
fn restore(project: &str, mut assets: Value) -> Result<Option<Value>, Failure> {
    let failure = |said: &str| Failure {
        message: "dotnet exited with exit status: 1".into(),
        stdout: said.as_bytes().to_vec(),
        stderr: Vec::new(),
    };
    match project {
        "Mobile.csproj" => Err(failure(
            "/x/Mobile.csproj : error NETSDK1147: To build this project, the following workloads must be installed: maui-android [/x/Mobile.csproj]\n",
        )),
        "Private.csproj" => Err(failure(
            "/x/Private.csproj : error NU1301: Unable to load the service index for source https://user:token@feed.example/v3/index.json.\n",
        )),
        "Versioned.csproj" => Err(failure(
            "/x/Versioned.csproj : error NU1015: The following PackageReference item(s) do not have a version specified: Example.Client\n",
        )),
        "Conditional.csproj" => Ok(None),
        "Logged.csproj" => {
            assets["logs"] = json!([{"code": "NU1101", "level": "Error", "message": "Unable to find package Example.Missing."}]);
            Ok(Some(assets))
        }
        _ => Ok(Some(assets)),
    }
}

#[test]
fn nuget_dependencies_output_is_pinned() {
    // The fixture's assets, imported beside the project they record.
    let (_kept, root) = scratch();
    write(&root, "Web/Web.csproj", "<Project />");
    write(&root, "Domain/Domain.csproj", "<Project />");
    write(&root, "Web/obj/project.assets.json", &assets().to_string());
    check(
        "imported",
        &imported(&root, json!({"assetsPaths": ["Web/obj/project.assets.json"]})),
    );
    check(
        "imported-twice",
        &imported(
            &root,
            json!({"assetsPaths": ["./Web/obj/project.assets.json", "Web//obj/project.assets.json"]}),
        ),
    );
    check(
        "imported-absent",
        &imported(&root, json!({"assetsPaths": ["Api/obj/project.assets.json"]})),
    );
    check("imported-none", &imported(&root, json!({"assetsPaths": []})));

    // NuGet v4: framework aliases, each with its normalized framework.
    let (_kept, root) = scratch();
    let mut v4 = assets();
    v4["version"] = json!(4);
    v4["project"]["frameworks"]["net8.0"]["framework"] = json!("net8.0");
    v4["project"]["frameworks"]["net9.0"]["framework"] = json!("net9.0");
    write(&root, "Web/Web.csproj", "<Project />");
    write(&root, "Web/obj/project.assets.json", &v4.to_string());
    let mut without = v4.clone();
    without["project"]["frameworks"]["net9.0"]
        .as_object_mut()
        .unwrap()
        .remove("framework");
    write(&root, "Web/obj/without.assets.json", &without.to_string());
    let mut future = v4.clone();
    future["version"] = json!(5);
    write(&root, "Web/obj/future.assets.json", &future.to_string());
    let mut failed = assets();
    failed["logs"] = json!([{"code": "NU1101", "level": "Error", "message": "Unable to find package Example.Missing."}]);
    write(&root, "Web/obj/failed.assets.json", &failed.to_string());
    let mut unframed = assets();
    unframed["project"]["frameworks"].as_object_mut().unwrap().remove("net9.0");
    write(&root, "Web/obj/unframed.assets.json", &unframed.to_string());
    let mut unresolved = assets();
    unresolved["targets"]["net9.0"]["Example.Client/2.1.0"]["dependencies"]["Example.Missing"] = json!("1.0.0");
    write(&root, "Web/obj/unresolved.assets.json", &unresolved.to_string());
    for (name, file) in [
        ("v4", "project.assets.json"),
        ("v4-without-framework", "without.assets.json"),
        ("future-version", "future.assets.json"),
        ("restore-errors", "failed.assets.json"),
        ("no-project-framework", "unframed.assets.json"),
        ("unresolved-dependency", "unresolved.assets.json"),
    ] {
        check(name, &imported(&root, json!({"assetsPaths": [format!("Web/obj/{file}")]})));
    }

    // Projects that share a name, restored on other machines, and assets files of one project.
    let (_kept, root) = scratch();
    let mut listed = vec![];
    for (directory, name, assets_path, recorded) in [
        (
            "src/Domain",
            "Domain",
            "src/Domain/obj/project.assets.json",
            "/srv/ci/checkout/src/Domain/Domain.csproj",
        ),
        (
            "test/Domain",
            "Domain",
            "test/Domain/obj/project.assets.json",
            "C:\\agent\\_work\\1\\s\\test\\Domain\\Domain.csproj",
        ),
        (
            "src/Web",
            "Web",
            "src/Web/obj/project.assets.json",
            "/srv/ci/checkout/src/Web/Web.csproj",
        ),
        (
            "src/Web",
            "Web",
            "artifacts/Web/project.assets.json",
            "/srv/ci/checkout/src/Web/Web.csproj",
        ),
    ] {
        let mut assets = assets();
        assets["project"]["restore"]["projectName"] = json!(name);
        assets["project"]["restore"]["projectPath"] = json!(recorded);
        write(&root, &format!("{directory}/{name}.csproj"), "<Project />");
        write(&root, assets_path, &assets.to_string());
        listed.push(assets_path);
    }
    check("shared-names", &imported(&root, json!({"assetsPaths": listed})));

    // A project reference that references another in turn, and assets beside a nested project.
    let (_kept, root) = scratch();
    let mut referencing = assets();
    referencing["libraries"]["Shared/1.0.0"] =
        json!({"type": "project", "path": "../Shared/Shared.csproj", "msbuildProject": "../Shared/Shared.csproj"});
    for target in ["net8.0", "net8.0/linux-x64"] {
        referencing["targets"][target]["Domain/1.0.0"]["dependencies"]["Shared"] = json!("1.0.0");
        referencing["targets"][target]["Shared/1.0.0"] = json!({"type": "project"});
    }
    write(&root, "src/Web/Web.csproj", "<Project />");
    write(&root, "src/Shared/Shared.csproj", "<Project />");
    write(&root, "src/Web/obj/project.assets.json", &referencing.to_string());
    write(&root, "src/Shared/obj/project.assets.json", &assets().to_string());
    check(
        "project-references",
        &imported(&root, json!({"assetsPaths": ["src/Web/obj/project.assets.json"]})),
    );
    let mut request = testing::request(
        &root,
        definition(json!({"assetsPaths": ["../Shared/./obj/project.assets.json"]})),
        false,
    );
    request["repository"]["project"] = json!("src/Web");
    check(
        "nested",
        &Context::new("nuget-dependencies", request)
            .unwrap()
            .with_files(repository_files(&root).unwrap()),
    );

    // Restoring each revision: every project, the projects listed, and projects skipped with why.
    let (_kept, root) = scratch();
    for project in ["src/App/App.csproj", "src/Domain/Domain.csproj", "src/Mobile/Mobile.csproj"] {
        write(&root, project, "<Project />");
    }
    for project in ["Private", "Versioned", "Conditional", "Logged"] {
        write(&root, &format!("src/{project}/{project}.csproj"), "<Project />");
    }
    check("restored", &restoring(&root, json!({}), restore));
    check(
        "restored-listed",
        &restoring(
            &root,
            json!({"projects": ["./src/App/App.csproj", "src/Domain//Domain.csproj", "src/Gone/Gone.csproj"]}),
            restore,
        ),
    );
    check(
        "restored-none",
        &restoring(
            &root,
            json!({"projects": ["src/Mobile/Mobile.csproj", "src/Versioned/Versioned.csproj"]}),
            restore,
        ),
    );
    check("restored-empty", &restoring(&root, json!({"projects": []}), restore));
    check("untrusted", &testing::context(&root, definition(json!({}))));
    let (_kept, empty) = scratch();
    write(&empty, "README.md", "");
    check("restored-without-projects", &restoring(&empty, json!({}), restore));
}

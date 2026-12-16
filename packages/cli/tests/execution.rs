//! Where extractors run: in place, from Git objects, or in a copy, and what
//! provenance says about it.

#![cfg(unix)]

use projections_cli::runtime::{Accepted, Runner};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

#[cfg(unix)]
#[path = "../src/test_support.rs"]
mod test_support;

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "user.name=Execution",
            "-c",
            "user.email=execution@example.invalid",
        ])
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn commit(root: &Path) -> String {
    git(root, &["add", "--all"]);
    git(root, &["commit", "--quiet", "-m", "change"]);
    git(root, &["rev-parse", "HEAD"])
}

const EXTRACTION: &str =
    r#"{"protocolVersion":0,"schema":"graph/v0","entities":[{"id":"one","kind":"item","label":"one"}],"relationships":[]}"#;

/// A repository with a custom projection `probe` whose extractor saves its
/// request to `$PROBE` (and, when `script` says so, does more), and the
/// directory holding the saved requests.
struct Repository {
    root: tempfile::TempDir,
    requests: tempfile::TempDir,
}

impl Repository {
    fn new(script: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let requests = tempfile::tempdir().unwrap();
        git(root.path(), &["init", "--template=", "--quiet"]);
        fs::write(root.path().join("file.txt"), "first").unwrap();
        fs::write(root.path().join(".gitignore"), "ignored/\n").unwrap();
        fs::create_dir_all(root.path().join(".projections")).unwrap();
        fs::write(
            root.path().join(".projections/probe.json"),
            serde_json::to_vec(&json!({"id":"probe","renderer":"graph",
                "extractor":{"command":["/bin/sh","-c",format!("cat > \"$PROBE\"; {script} printf '%s' '{EXTRACTION}'")]},
                "execution":{"environment":["PROBE"]}}))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            root.path().join(".projections/files.json"),
            serde_json::to_vec(&json!({"id":"files","extractor":"repository-map","renderer":"file-packing"})).unwrap(),
        )
        .unwrap();
        commit(root.path());
        Self { root, requests }
    }

    fn path(&self) -> &Path {
        self.root.path()
    }

    fn runner(&self) -> Runner {
        let probe = self.requests.path().join("request.json");
        Runner::new(self.path().into(), true)
            .with_executable(env!("CARGO_BIN_EXE_projections"))
            .with_variables(BTreeMap::from([("PROBE".to_owned(), probe.to_string_lossy().into_owned())]))
    }

    /// The request the probe extractor last received.
    fn request(&self) -> Value {
        serde_json::from_slice(&fs::read(self.requests.path().join("request.json")).unwrap()).unwrap()
    }
}

fn canonical(path: &Path) -> Value {
    json!(projections_extractor_sdk::canonical(path).unwrap())
}

#[test]
fn the_working_tree_is_extracted_in_place_with_its_identity() {
    let repository = Repository::new("");
    fs::write(repository.path().join("untracked.txt"), "new").unwrap();
    let runner = repository.runner();
    let document = runner.show("probe", "working-tree", None).unwrap();
    let request = repository.request();
    assert_eq!(request["repository"]["mode"], "in-place");
    assert_eq!(request["repository"]["root"], canonical(repository.path()));
    assert_eq!(request["repository"]["checkout"], canonical(repository.path()));
    let execution = &document["provenance"]["execution"];
    assert_eq!(execution["source"], "local-in-place");
    assert_eq!(execution["fidelity"], "exact");
    // The identity is the tree `git add -A` would commit; the index is untouched.
    let index = git(repository.path(), &["status", "--porcelain"]);
    git(repository.path(), &["add", "-A"]);
    assert_eq!(execution["tree"], git(repository.path(), &["write-tree"]));
    git(repository.path(), &["reset", "--quiet"]);
    assert_eq!(git(repository.path(), &["status", "--porcelain"]), index);
    assert_eq!(runner.working_tree().unwrap(), execution["tree"]);
}

#[test]
fn a_change_during_an_in_place_run_is_labelled_stale() {
    let repository = Repository::new("printf x >> file.txt;");
    let document = repository.runner().show("probe", "working-tree", None).unwrap();
    assert_eq!(document["provenance"]["execution"]["fidelity"], "stale");
    assert!(
        document["provenance"]["limitations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|text| text.as_str().unwrap().contains("changed while the extractor ran"))
    );
}

#[test]
fn a_read_only_built_in_reads_a_commit_from_git_objects() {
    let repository = Repository::new("");
    let first = git(repository.path(), &["rev-parse", "HEAD"]);
    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let document = repository.runner().show("files", &first, None).unwrap();
    let execution = &document["provenance"]["execution"];
    assert_eq!(execution["source"], "local-git-objects");
    assert_eq!(
        execution["tree"],
        git(repository.path(), &["rev-parse", &format!("{first}^{{tree}}")])
    );
    let file = document["extraction"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["id"] == "file:file.txt")
        .unwrap();
    assert_eq!(file["data"]["size"], "first".len());
}

#[test]
fn a_toolchain_on_the_clean_head_runs_in_place_and_on_another_commit_in_a_copy() {
    let repository = Repository::new("");
    let first = git(repository.path(), &["rev-parse", "HEAD"]);
    let runner = repository.runner();
    let head = runner.show("probe", &first, None).unwrap();
    assert_eq!(head["provenance"]["execution"]["source"], "local-in-place");
    assert_eq!(head["provenance"]["revision"]["kind"], "commit");
    assert_eq!(repository.request()["repository"]["mode"], "in-place");

    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let older = runner.show("probe", &first, None).unwrap();
    let execution = &older["provenance"]["execution"];
    assert_eq!(execution["source"], "local-materialized");
    assert_eq!(execution["strategy"], "fresh");
    let request = repository.request();
    assert_eq!(request["repository"]["mode"], "materialized");
    assert_ne!(request["repository"]["root"], canonical(repository.path()));
    // Dependencies are borrowed from the user's checkout.
    assert_eq!(request["repository"]["checkout"], canonical(repository.path()));
}

#[test]
fn a_host_directory_in_an_extraction_is_refused_whichever_revision_defines_it() {
    let repository = Repository::new("");
    // Evidence escaping the materialized copy into the checkout borrowed for
    // dependencies, as a compiler's own declaration library would.
    let script = r#"request=$(cat); checkout=$(printf '%s' "$request" | sed -n 's/.*"checkout":"\([^"]*\)".*/\1/p'); leak=$(printf '%s/%s/%s%s' .. .. .. "$checkout"); printf '{"protocolVersion":0,"schema":"graph/v0","entities":[{"id":"one","kind":"item","label":"one","evidence":[{"kind":"probe","source":"%s/node_modules/lib.d.ts"}]}],"relationships":[]}' "$leak""#;
    fs::write(
        repository.path().join(".projections/leak.json"),
        serde_json::to_vec(&json!({"id":"leak","renderer":"graph",
            "extractor":{"command":["/bin/sh","-c",script]}}))
        .unwrap(),
    )
    .unwrap();
    let first = commit(repository.path());
    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let runner = repository.runner();
    for definition in [None, Some("working-tree")] {
        let error = runner.show("leak", &first, definition).expect_err("a host directory is refused");
        assert!(
            format!("{error:#}").contains("Extractor emitted a host directory"),
            "{definition:?}: {error:#}"
        );
        // It names the field, not the value, that held the directory.
        assert!(
            format!("{error:#}").contains(" in entities[0].evidence[0].source;"),
            "{definition:?}: {error:#}"
        );
    }
}

#[test]
fn an_extractor_asking_to_read_apart_runs_again_so_with_a_fresh_timeout() {
    let repository = Repository::new("");
    // Each run takes most of the timeout: the second finishes only with a budget of its own.
    let script = r#"cat > /dev/null; sleep 4; if [ "$PROJECTIONS_READ_APART" = 1 ]; then printf '{"protocolVersion":0,"schema":"graph/v0","entities":[{"id":"apart","kind":"item","label":"apart"}],"relationships":[]}'; else printf '{"protocolVersion":0,"failure":{"summary":"Too much to read at once","first":{"message":"Read its parts one at a time instead","code":"retry-apart"}}}'; exit 1; fi"#;
    fs::write(
        repository.path().join(".projections/apart.json"),
        serde_json::to_vec(&json!({"id":"apart","renderer":"graph",
            "extractor":{"command":["/bin/sh","-c",script]},"execution":{"timeoutMs":6000}}))
        .unwrap(),
    )
    .unwrap();
    let head = commit(repository.path());
    let document = repository.runner().show("apart", &head, None).unwrap();
    assert_eq!(document["extraction"]["entities"][0]["id"], "apart", "{document:#}");
}

#[test]
fn untracked_files_keep_head_out_of_place_unless_in_place_is_allowed() {
    let repository = Repository::new("");
    let head = git(repository.path(), &["rev-parse", "HEAD"]);
    fs::write(repository.path().join("build-output.txt"), "made by CI").unwrap();
    let document = repository.runner().show("probe", &head, None).unwrap();
    assert_eq!(document["provenance"]["execution"]["source"], "local-materialized");
    let document = repository.runner().with_in_place(true).show("probe", &head, None).unwrap();
    assert_eq!(document["provenance"]["execution"]["source"], "local-in-place");
    // A modified tracked file is never in place, even when allowed.
    fs::write(repository.path().join("file.txt"), "edited").unwrap();
    let document = repository.runner().with_in_place(true).show("probe", &head, None).unwrap();
    assert_eq!(document["provenance"]["execution"]["source"], "local-materialized");
}

impl Repository {
    fn probe_ran(&self) -> bool {
        let path = self.requests.path().join("request.json");
        let ran = path.exists();
        let _ = fs::remove_file(path);
        ran
    }
}

#[test]
fn commits_and_read_only_extractions_are_cached_by_their_git_identity() {
    let repository = Repository::new("");
    let cache = tempfile::tempdir().unwrap();
    let first = git(repository.path(), &["rev-parse", "HEAD"]);
    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let cached = || repository.runner().with_cache_in(cache.path()).unwrap();

    // A toolchain on a commit: the second run is a hit and runs nothing.
    let runner = cached();
    let extracted = runner.show("probe", &first, None).unwrap();
    assert!(repository.probe_ran());
    assert_eq!(runner.cache_hits(), 0);
    let runner = cached();
    let reused = runner.show("probe", &first, None).unwrap();
    assert!(!repository.probe_ran());
    assert_eq!(runner.cache_hits(), 1);
    assert_eq!(reused["digest"], extracted["digest"]);
    assert_eq!(reused["provenance"]["execution"], extracted["provenance"]["execution"]);
    assert_eq!(reused["provenance"]["revision"]["commit"], first);

    // A read-only built-in on the working tree is keyed by its identity:
    // unchanged, a hit; any edit (even an untracked file), a miss.
    let runner = cached();
    runner.show("files", "working-tree", None).unwrap();
    runner.show("files", "working-tree", None).unwrap();
    assert_eq!(runner.cache_hits(), 1);
    fs::write(repository.path().join("notes.txt"), "outside any scope").unwrap();
    let runner = cached();
    let edited = runner.show("files", "working-tree", None).unwrap();
    assert_eq!(runner.cache_hits(), 0);
    assert!(
        edited["extraction"]["entities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entity| entity["id"] == "file:notes.txt")
    );
    // Ignored files are not part of the identity.
    fs::create_dir(repository.path().join("ignored")).unwrap();
    fs::write(repository.path().join("ignored/build.log"), "x").unwrap();
    let runner = cached();
    runner.show("files", "working-tree", None).unwrap();
    assert_eq!(runner.cache_hits(), 1);

    // A toolchain on the working tree also depends on ignored files, so it always runs.
    let runner = cached();
    runner.show("probe", "working-tree", None).unwrap();
    assert!(repository.probe_ran());
    runner.show("probe", "working-tree", None).unwrap();
    assert!(repository.probe_ran());
    assert_eq!(runner.cache_hits(), 0);

    // A granted variable's value is part of the key, and --no-cache bypasses it.
    let runner = cached().with_variables(BTreeMap::from([(
        "PROBE".to_owned(),
        repository.requests.path().join("request.json").to_string_lossy().into_owned(),
    )]));
    runner.show("probe", &first, None).unwrap();
    assert_eq!(runner.cache_hits(), 1);
    let runner = repository
        .runner()
        .with_policy(&projections_cli::runtime::ExecutionPolicy::default());
    assert!(runner.extraction_cache().is_none());
}

#[test]
fn a_cached_extraction_made_by_another_build_or_identity_version_is_never_served() {
    let repository = Repository::new("");
    let cache = tempfile::tempdir().unwrap();
    let head = git(repository.path(), &["rev-parse", "HEAD"]);
    let cached = || repository.runner().with_cache_in(cache.path()).unwrap();
    // The one entry an environmental extraction of a commit leaves.
    let entry = || {
        let mut files = Vec::new();
        for repository in fs::read_dir(cache.path().join("extractions")).unwrap().flatten() {
            for shard in fs::read_dir(repository.path()).unwrap().flatten() {
                files.extend(fs::read_dir(shard.path()).unwrap().flatten().map(|file| file.path()));
            }
        }
        assert_eq!(files.len(), 1, "{files:?}");
        files.remove(0)
    };
    let made = cached().show("probe", &head, None).unwrap();
    assert_eq!(made["provenance"]["toolchain"]["projections"], projections_cli::VERSION);
    let path = entry();
    let original = fs::read(&path).unwrap();
    // Another Projections build (a release and the development builds after it share the crate version), or
    // another identity version of the extractor: either one's entry is extracted again, not served.
    for (pointer, other) in [
        ("/provenance/toolchain/projections", "0.0.0-another-build"),
        ("/provenance/extractor/version", "another-identity"),
    ] {
        let mut document: Value = serde_json::from_slice(&original).unwrap();
        *document.pointer_mut(pointer).unwrap() = json!(other);
        fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
        let runner = cached();
        let extracted = runner.show("probe", &head, None).unwrap();
        assert_eq!(runner.cache_hits(), 0, "{pointer}");
        assert!(repository.probe_ran(), "{pointer}");
        assert_eq!(extracted["provenance"]["toolchain"]["projections"], projections_cli::VERSION);
    }
    // This build's own entry is served.
    let runner = cached();
    runner.show("probe", &head, None).unwrap();
    assert_eq!(runner.cache_hits(), 1);
}

/// A stand-in for go-public-api's Go program, at `path`, reporting one interface named `label`.
fn go_helper(path: &Path, label: &str) {
    test_support::write_executable(
        path,
        &format!(
            "#!/bin/sh\nprintf '%s' '{{\"protocolVersion\":0,\"schema\":\"api/v0\",\"entities\":[{{\"id\":\"go:example.{label}\",\"kind\":\"interface\",\"label\":\"{label}\",\"data\":{{\"signature\":\"type {label} interface{{}}\"}}}}],\"relationships\":[],\"metadata\":{{\"ecosystem\":\"go\"}}}}'\n"
        ),
    );
}

#[test]
fn replacing_a_prebuilt_helper_at_the_same_path_misses_the_cache() {
    let repository = Repository::new("");
    let cache = tempfile::tempdir().unwrap();
    let tools = tempfile::tempdir().unwrap();
    // Outside the repository, as a helper built once for several checkouts is.
    let helper = tools.path().join("go-helper");
    go_helper(&helper, "First");
    fs::write(repository.path().join("go.mod"), "module example.com/m\n\ngo 1.24\n").unwrap();
    fs::write(
        repository.path().join(".projections/api.json"),
        serde_json::to_vec(&json!({"id": "api", "extractor": "go-public-api", "renderer": "api",
            "inputs": {"goHelperPath": helper}}))
        .unwrap(),
    )
    .unwrap();
    let head = commit(repository.path());
    let cached = || repository.runner().with_cache_in(cache.path()).unwrap();
    let label = |document: &Value| document["extraction"]["entities"][0]["label"].clone();

    let runner = cached();
    assert_eq!(label(&runner.show("api", &head, None).unwrap()), "First");
    let runner = cached();
    assert_eq!(label(&runner.show("api", &head, None).unwrap()), "First");
    assert_eq!(runner.cache_hits(), 1);

    // The same commit and definition, and a helper of the same size rewritten in place at the same path.
    go_helper(&helper, "Later");
    let runner = cached();
    assert_eq!(label(&runner.show("api", &head, None).unwrap()), "Later");
    assert_eq!(runner.cache_hits(), 0);
    let runner = cached();
    assert_eq!(label(&runner.show("api", &head, None).unwrap()), "Later");
    assert_eq!(runner.cache_hits(), 1);
}

#[test]
fn a_stale_extraction_is_never_cached() {
    let repository = Repository::new("printf x >> file.txt;");
    let cache = tempfile::tempdir().unwrap();
    let head = git(repository.path(), &["rev-parse", "HEAD"]);
    let runner = repository.runner().with_cache_in(cache.path()).unwrap();
    // HEAD is clean, so it runs in place, and the extractor dirties it.
    let document = runner.show("probe", &head, None).unwrap();
    assert_eq!(document["provenance"]["execution"]["fidelity"], "stale");
    git(repository.path(), &["checkout", "--", "file.txt"]);
    runner.show("probe", &head, None).unwrap();
    assert_eq!(runner.cache_hits(), 0);
}

/// Writes a CI artifact holding `documents` (projection ID → document), as the Action writes one.
fn artifact(directory: &Path, documents: &[(&str, &Value)]) {
    artifact_of(directory, documents, 1);
}

/// Writes a CI artifact of manifest `version` holding `documents` (projection ID → document).
fn artifact_of(directory: &Path, documents: &[(&str, &Value)], version: u64) {
    fs::create_dir_all(directory.join("projections")).unwrap();
    let mut projections = Vec::new();
    for (id, document) in documents {
        let bytes = serde_json::to_vec(document).unwrap();
        let path = format!("projections/{id}.json");
        fs::write(directory.join(&path), &bytes).unwrap();
        projections.push(json!({"id": id, "status": "extracted", "path": path,
            "sha256": projections_cli::artifact::byte_sha256(&bytes)}));
    }
    fs::write(
        directory.join("projections.artifact.json"),
        serde_json::to_vec(&json!({"format": "projections.artifact", "version": version, "protocolVersion": 0,
            "producer": {"cli": "projections 0.0.0"},
            "repository": {"provider": "github", "id": 1, "owner": "acme", "name": "demo"},
            "run": {"id": 4242, "attempt": 1},
            // The commit the run projected: its documents' own.
            "subject": {"kind": "push", "ref": "refs/heads/main", "revision": documents.first()
                .and_then(|(_, document)| document["provenance"]["revision"]["commit"].as_str())
                .unwrap_or("0000000000000000000000000000000000000000")},
            "trust": true, "projections": projections}))
        .unwrap(),
    )
    .unwrap();
}

#[test]
fn a_verified_ci_artifact_supplies_a_commit_without_running_anything() {
    let repository = Repository::new("");
    let first = git(repository.path(), &["rev-parse", "HEAD"]);
    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let extracted = repository.runner().show("probe", &first, None).unwrap();
    assert!(repository.probe_ran());
    let directory = tempfile::tempdir().unwrap();
    artifact(directory.path(), &[("probe", &extracted)]);

    let runner = repository.runner().with_artifacts(vec![directory.path().into()], false);
    let reused = runner.show("probe", &first, None).unwrap();
    assert!(!repository.probe_ran());
    assert_eq!(reused["digest"], extracted["digest"]);
    let execution = &reused["provenance"]["execution"];
    assert_eq!(execution["source"], "ci");
    // Nothing authenticates an imported directory's manifest: it names a run,
    // but the extraction is labelled imported, not official.
    assert_eq!(execution["official"], false);
    assert_eq!(execution["ci"], json!({"repository": "acme/demo", "run": 4242}));
    // Another commit, or another definition, isn't supplied by it.
    runner.show("probe", "HEAD~0", None).unwrap();
    assert!(repository.probe_ran());

    // A document whose bytes don't match the manifest is never used.
    let tampered = tempfile::tempdir().unwrap();
    artifact(tampered.path(), &[("probe", &extracted)]);
    let path = tampered.path().join("projections/probe.json");
    let mut bytes = fs::read(&path).unwrap();
    bytes.push(b' ');
    fs::write(&path, bytes).unwrap();
    let document = repository
        .runner()
        .with_artifacts(vec![tampered.path().into()], false)
        .show("probe", &first, None)
        .unwrap();
    assert!(repository.probe_ran());
    assert_eq!(document["provenance"]["execution"]["source"], "local-materialized");

    // The same definition with another environment file, not yet committed: CI's run doesn't stand for it.
    let environment = repository.path().join(".projections/environment.json");
    fs::write(
        &environment,
        r#"{"format":"projections.environment","version":0,"workspace":{"strategy":"fresh"}}"#,
    )
    .unwrap();
    let document = repository
        .runner()
        .with_artifacts(vec![directory.path().into()], false)
        .show("probe", &first, Some("working-tree"))
        .unwrap();
    assert!(repository.probe_ran());
    assert_ne!(document["provenance"]["execution"]["source"], "ci");
    fs::remove_file(&environment).unwrap();

    // A changed definition has another digest, so the artifact doesn't apply.
    let definition = repository.path().join(".projections/probe.json");
    let mut changed: Value = serde_json::from_slice(&fs::read(&definition).unwrap()).unwrap();
    changed["title"] = json!("Changed");
    changed["inputs"] = json!({"changed": true});
    fs::write(&definition, serde_json::to_vec(&changed).unwrap()).unwrap();
    let document = repository
        .runner()
        .with_artifacts(vec![directory.path().into()], false)
        .show("probe", &first, Some("working-tree"))
        .unwrap();
    assert!(repository.probe_ran());
    assert_ne!(document["provenance"]["execution"]["source"], "ci");
}

#[test]
fn ci_artifacts_of_every_version_the_contract_reads_are_reused_and_others_are_refused() {
    let repository = Repository::new("");
    let first = git(repository.path(), &["rev-parse", "HEAD"]);
    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let extracted = repository.runner().show("probe", &first, None).unwrap();
    assert!(repository.probe_ran());
    let show = |directory: &Path| {
        repository
            .runner()
            .with_artifacts(vec![directory.into()], false)
            .show("probe", &first, None)
    };

    // An artifact the Action wrote before version 1 is still reused.
    let legacy = tempfile::tempdir().unwrap();
    artifact_of(legacy.path(), &[("probe", &extracted)], 0);
    assert_eq!(show(legacy.path()).unwrap()["provenance"]["execution"]["source"], "ci");
    assert!(!repository.probe_ran());

    // A version this CLI doesn't read is refused, never guessed at.
    let future = tempfile::tempdir().unwrap();
    artifact_of(future.path(), &[("probe", &extracted)], 2);
    let error = format!("{:#}", show(future.path()).unwrap_err());
    assert!(
        error.contains("not a projections.artifact manifest of a version this CLI reads"),
        "{error}"
    );

    // An extraction must be where its version's layout puts it: here, at a verification's path.
    let misplaced = tempfile::tempdir().unwrap();
    artifact(misplaced.path(), &[("probe", &extracted)]);
    let manifest_path = misplaced.path().join("projections.artifact.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["projections"][0]["path"] = json!("verifications/probe.json");
    fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let error = format!("{:#}", show(misplaced.path()).unwrap_err());
    assert!(error.contains("Invalid document path verifications/probe.json"), "{error}");

    // An ID that isn't one can't name a path, even the one its version's layout would make of it: nothing outside
    // the artifact is read.
    let outside = tempfile::tempdir().unwrap();
    let escaping = outside.path().join("artifact");
    artifact(&escaping, &[("probe", &extracted)]);
    fs::write(outside.path().join("outside.json"), serde_json::to_vec(&extracted).unwrap()).unwrap();
    let manifest_path = escaping.join("projections.artifact.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["projections"][0]["id"] = json!("../../outside");
    manifest["projections"][0]["path"] = json!("projections/../../outside.json");
    fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let error = format!("{:#}", show(&escaping).unwrap_err());
    assert!(error.contains("Invalid projection ID ../../outside"), "{error}");
}

/// A stand-in for gh answering `responses` (a shell `case` pattern over its
/// arguments → its output), logging every call; anything else fails.
fn fake_gh(directory: &Path, responses: &[(&str, &str)]) -> std::path::PathBuf {
    let log = directory.join("calls.log");
    let mut script = format!("#!/bin/sh\necho \"$@\" >> '{}'\ncase \"$*\" in\n", log.display());
    for (pattern, output) in responses {
        script.push_str(&format!("  {pattern}) {output} ;;\n"));
    }
    script.push_str("  *) echo \"unexpected gh $*\" >&2; exit 1 ;;\nesac\n");
    let gh = directory.join("gh");
    test_support::write_executable(&gh, &script);
    gh
}

/// A workflow run from GitHub's API: `id`, its event and head repository.
fn workflow_run(id: u64, event: &str, head: &str) -> String {
    json!({"id": id, "event": event, "conclusion": "success", "path": ".github/workflows/ci.yml",
        "repository": {"full_name": "acme/demo"}, "head_repository": {"full_name": head}})
    .to_string()
}

/// A CI test repository: its first commit's extraction, published in an
/// artifact, with `origin` at github.com/acme/demo.
fn published() -> (Repository, String, Value, tempfile::TempDir) {
    let repository = Repository::new("");
    let first = git(repository.path(), &["rev-parse", "HEAD"]);
    git(repository.path(), &["remote", "add", "origin", "https://github.com/acme/demo.git"]);
    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let extracted = repository.runner().show("probe", &first, None).unwrap();
    assert!(repository.probe_ran());
    let published = tempfile::tempdir().unwrap();
    artifact(published.path(), &[("probe", &extracted)]);
    (repository, first, extracted, published)
}

fn with_gh(repository: &Repository, gh: &Path) -> Runner {
    repository.runner().with_variables(BTreeMap::from([
        (
            "PROBE".to_owned(),
            repository.requests.path().join("request.json").to_string_lossy().into_owned(),
        ),
        ("PROJECTIONS_GH".to_owned(), gh.to_string_lossy().into_owned()),
    ]))
}

const USES_ACTION: &str = "printf 'jobs:\\n  build:\\n    steps:\\n      - uses: githubnext/projections@v0\\n'";

#[test]
fn a_downloaded_ci_artifact_without_its_manifest_fails_with_why() {
    let (repository, first, _, _published) = published();
    let bin = tempfile::tempdir().unwrap();
    let runs = format!("{{\"workflow_runs\":[{}]}}", workflow_run(4242, "push", "acme/demo"));
    let gh = fake_gh(
        bin.path(),
        &[
            (&format!("*\"actions/runs?head_sha={first}\"*"), &format!("printf '%s' '{runs}'")),
            ("*\"contents/.github/workflows/ci.yml\"*", USES_ACTION),
            (
                "*\"actions/runs/4242/artifacts\"*",
                r#"printf '%s' '{"artifacts":[{"name":"projections","expired":false}]}'"#,
            ),
            // The artifact downloads, but holds no manifest.
            ("\"run download 4242\"*", "shift 8; echo '{}' > \"$1/other.json\""),
            ("*", r#"printf '%s' '{"workflow_runs":[]}'"#),
        ],
    );
    let cache = tempfile::tempdir().unwrap();
    let runner = with_gh(&repository, &gh)
        .with_cache_in(cache.path())
        .unwrap()
        .with_artifacts(Vec::new(), true);
    // A later read of the commit with the same runner fails the same way, rather than extracting locally.
    for _ in 0..2 {
        let error = runner.show("probe", &first, None).unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("Run 4242's projections artifact has no projections.artifact.json"),
            "{message}"
        );
        assert!(!repository.probe_ran());
    }
}

#[test]
fn ci_artifacts_are_downloaded_from_the_repository_runs_for_the_commit() {
    let (repository, first, _, published) = published();
    let bin = tempfile::tempdir().unwrap();
    let log = bin.path().join("calls.log");
    let runs = format!("{{\"workflow_runs\":[{}]}}", workflow_run(4242, "push", "acme/demo"));
    let gh = fake_gh(
        bin.path(),
        &[
            (&format!("*\"actions/runs?head_sha={first}\"*"), &format!("printf '%s' '{runs}'")),
            ("*\"contents/.github/workflows/ci.yml\"*", USES_ACTION),
            (
                "*\"actions/runs/4242/artifacts\"*",
                r#"printf '%s' '{"artifacts":[{"name":"projections","expired":false}]}'"#,
            ),
            (
                "\"run download 4242\"*",
                &format!("shift 8; cp -R '{}/.' \"$1\"", published.path().display()),
            ),
            ("*", r#"printf '%s' '{"workflow_runs":[]}'"#),
        ],
    );
    let cache = tempfile::tempdir().unwrap();
    let runner = with_gh(&repository, &gh)
        .with_cache_in(cache.path())
        .unwrap()
        .with_artifacts(Vec::new(), true);
    let reused = runner.show("probe", &first, None).unwrap();
    assert!(!repository.probe_ran(), "{}", fs::read_to_string(&log).unwrap());
    let execution = &reused["provenance"]["execution"];
    assert_eq!(execution["source"], "ci");
    assert_eq!(execution["official"], true);
    assert_eq!(
        execution["ci"],
        json!({"repository": "acme/demo", "run": 4242, "workflow": ".github/workflows/ci.yml", "authentication": "download"})
    );
    let calls = fs::read_to_string(&log).unwrap();
    assert!(calls.contains("run download 4242 --repo github.com/acme/demo --name projections"));
    // CI's extraction isn't kept in the extraction cache: without artifacts,
    // the commit is extracted, never served as official from the cache.
    let local = repository
        .runner()
        .with_cache_in(cache.path())
        .unwrap()
        .show("probe", &first, None)
        .unwrap();
    assert!(repository.probe_ran());
    assert_ne!(local["provenance"]["execution"]["source"], "ci");
    // The download is kept in the cache and reused without gh.
    fs::remove_file(&log).unwrap();
    let _ = fs::remove_dir_all(cache.path().join("extractions"));
    let runner = repository
        .runner()
        .with_cache_in(cache.path())
        .unwrap()
        .with_artifacts(Vec::new(), true);
    let reused = runner.show("probe", &first, None).unwrap();
    assert_eq!(reused["provenance"]["execution"]["official"], true);
    assert!(!log.exists());
    assert!(!repository.probe_ran());

    // A download counts only for the origin repository it came from.
    let none = fake_gh(bin.path(), &[("*", r#"printf '%s' '{"workflow_runs":[]}'"#)]);
    git(
        repository.path(),
        &["remote", "set-url", "origin", "https://github.com/mallory/demo.git"],
    );
    let document = with_gh(&repository, &none)
        .with_cache_base(cache.path())
        .with_artifacts(Vec::new(), true)
        .show("probe", &first, None)
        .unwrap();
    assert!(repository.probe_ran());
    assert_ne!(document["provenance"]["execution"]["source"], "ci");
    git(
        repository.path(),
        &["remote", "set-url", "origin", "https://github.com/acme/demo.git"],
    );

    // A download an earlier version kept, without the record of its run, isn't
    // used unless GitHub's API identifies its run again.
    let downloads = fs::read_dir(cache.path().join("artifacts"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::remove_file(downloads.join("4242.json")).unwrap();
    let document = with_gh(&repository, &none)
        .with_cache_in(cache.path())
        .unwrap()
        .with_artifacts(Vec::new(), true)
        .show("probe", &first, None)
        .unwrap();
    assert!(repository.probe_ran());
    assert_ne!(document["provenance"]["execution"]["source"], "ci");
}

#[test]
fn a_run_that_failed_still_publishes_its_extraction() {
    let (repository, first, _, published) = published();
    let bin = tempfile::tempdir().unwrap();
    // The run failed (a structural rule, say) after the Action uploaded its artifact.
    let mut failed = serde_json::from_str::<Value>(&workflow_run(4242, "push", "acme/demo")).unwrap();
    failed["status"] = json!("completed");
    failed["conclusion"] = json!("failure");
    let gh = fake_gh(
        bin.path(),
        &[
            (
                &format!("*\"actions/runs?head_sha={first}\"*"),
                &format!("printf '%s' '{{\"workflow_runs\":[{failed}]}}'"),
            ),
            ("*\"contents/.github/workflows/ci.yml\"*", USES_ACTION),
            (
                "*\"actions/runs/4242/artifacts\"*",
                r#"printf '%s' '{"artifacts":[{"name":"projections","expired":false}]}'"#,
            ),
            (
                "\"run download 4242\"*",
                &format!("shift 8; cp -R '{}/.' \"$1\"", published.path().display()),
            ),
            ("*", r#"printf '%s' '{"workflow_runs":[]}'"#),
        ],
    );
    let cache = tempfile::tempdir().unwrap();
    let runner = with_gh(&repository, &gh)
        .with_cache_in(cache.path())
        .unwrap()
        .with_artifacts(Vec::new(), true);
    let reused = runner.show("probe", &first, None).unwrap();
    assert!(!repository.probe_ran());
    let execution = &reused["provenance"]["execution"];
    assert_eq!(execution["source"], "ci");
    assert_eq!(execution["official"], true);
    assert_eq!(execution["ci"]["run"], 4242);
}

#[test]
fn a_commit_no_run_projected_says_ci_skipped_it_without_suggesting_ci_again() {
    let (repository, head) = with_build_outputs();
    git(repository.path(), &["remote", "add", "origin", "https://github.com/acme/demo.git"]);
    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let bin = tempfile::tempdir().unwrap();
    // A `paths` filter skipped the commit: GitHub lists no run for it.
    let gh = fake_gh(bin.path(), &[("*", r#"printf '%s' '{"workflow_runs":[]}'"#)]);
    let cache = tempfile::tempdir().unwrap();
    let runner = with_gh(&repository, &gh)
        .with_cache_in(cache.path())
        .unwrap()
        .with_artifacts(Vec::new(), true);
    let error = runner.show("outputs", &head, None).unwrap_err();
    assert_eq!(projections_cli::runtime::diagnostic_code(&error), "BUILD_OUTPUTS_UNAVAILABLE");
    let message = format!("{error:#}");
    assert!(
        message.starts_with(&format!(
            "CI hasn't projected `outputs` at `{}`: no run of the Projections workflow ran for it (its triggers, such as a `paths` filter, may have skipped it)",
            projections_cli::runtime::short(&head)
        )),
        "{message}"
    );
    assert!(message.contains("Build outputs unavailable at"), "{message}");
    assert!(!message.contains("--ci"), "{message}");
    // Without an artifact source, reusing CI's extraction is still suggested.
    let message = format!("{:#}", repository.runner().show("outputs", &head, None).unwrap_err());
    assert!(message.contains("reuse its CI extraction (--ci)"), "{message}");
}

#[test]
fn ci_artifacts_join_a_pull_requests_merge_commit_and_say_what_ci_has_not_projected() {
    let repository = Repository::new("");
    let root = repository.path();
    let base = git(root, &["rev-parse", "HEAD"]);
    git(root, &["remote", "add", "origin", "https://github.com/acme/demo.git"]);
    git(root, &["checkout", "--quiet", "-b", "feature"]);
    fs::write(root.join("file.txt"), "head").unwrap();
    let head = commit(root);
    // GitHub's merge commit of the pull request, which its run projected.
    git(root, &["checkout", "--quiet", "--detach", &base]);
    git(root, &["merge", "--quiet", "--no-ff", "--no-edit", "feature"]);
    let merge = git(root, &["rev-parse", "HEAD"]);
    let extracted = repository.runner().show("probe", &merge, None).unwrap();
    git(root, &["checkout", "--quiet", "feature"]);
    let published = tempfile::tempdir().unwrap();
    artifact(published.path(), &[("probe", &extracted)]);
    let manifest_path = published.path().join("projections.artifact.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["subject"] = json!({"kind": "pull-request", "number": 7, "base": base, "head": head, "revision": merge});
    manifest["projections"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "files", "status": "not-produced",
        "diagnostics": [{"severity": "error", "code": "BUILD_OUTPUTS_UNAVAILABLE", "path": "", "message": "no file matches out/*.csv"}]}));
    fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();

    let bin = tempfile::tempdir().unwrap();
    let pull = workflow_run(4300, "pull_request", "acme/demo");
    let mut running = serde_json::from_str::<Value>(&workflow_run(4400, "push", "acme/demo")).unwrap();
    running["status"] = json!("in_progress");
    running["conclusion"] = Value::Null;
    let gh = fake_gh(
        bin.path(),
        &[
            // The merge commit has no runs of its own: its pull request's runs are its second parent's.
            (
                &format!("*\"actions/runs?head_sha={merge}\"*"),
                r#"printf '%s' '{"workflow_runs":[]}'"#,
            ),
            (
                &format!("*\"actions/runs?head_sha={head}\"*"),
                &format!("printf '%s' '{{\"workflow_runs\":[{pull}]}}'"),
            ),
            // The base branch's push run hasn't finished.
            (
                &format!("*\"actions/runs?head_sha={base}\"*"),
                &format!("printf '%s' '{{\"workflow_runs\":[{running}]}}'"),
            ),
            ("*\"contents/.github/workflows/ci.yml\"*", USES_ACTION),
            (
                "*\"actions/runs/4300/artifacts\"*",
                r#"printf '%s' '{"artifacts":[{"name":"projections","expired":false}]}'"#,
            ),
            (
                "\"run download 4300\"*",
                &format!("shift 8; cp -R '{}/.' \"$1\"", published.path().display()),
            ),
        ],
    );
    let cache = tempfile::tempdir().unwrap();
    let runner = with_gh(&repository, &gh)
        .with_cache_in(cache.path())
        .unwrap()
        .with_artifacts(Vec::new(), true);
    let compared = runner
        .compare_with("probe", &base, &merge, projections_cli::runtime::DefinitionSource::Base)
        .unwrap();
    let after = &compared.document["after"]["provenance"]["execution"];
    assert_eq!(after["source"], "ci");
    assert_eq!(after["ci"]["run"], 4300);
    assert_eq!(after["official"], true);
    // The base side isn't produced yet, so it was extracted here, and the comparison says so.
    assert_ne!(compared.document["before"]["provenance"]["execution"]["source"], "ci");
    let short = |commit: &str| projections_cli::runtime::short(commit);
    let pending = format!(
        "CI hasn't projected `probe` at `{}`: run 4400 is in_progress, so it may not be produced yet. It was extracted here instead.",
        short(&base)
    );
    assert!(compared.notices.contains(&pending), "{:?}", compared.notices);
    // The run recorded that it didn't produce another projection at the merge commit, and why.
    runner.show("files", &merge, None).unwrap();
    let notices = runner.take_ci_notices();
    assert_eq!(
        notices,
        [format!(
            "CI hasn't projected `files` at `{}`: run 4300 didn't produce it (BUILD_OUTPUTS_UNAVAILABLE: no file matches out/*.csv). It was extracted here instead.",
            short(&merge)
        )]
    );
}

#[test]
fn a_fork_pull_request_run_is_never_the_repository_ci() {
    let (repository, first, _, published) = published();
    let bin = tempfile::tempdir().unwrap();
    let log = bin.path().join("calls.log");
    // A fork's pull request run for the commit, and a run of a workflow that
    // doesn't use the Action on the default branch, both with artifacts.
    let mut other = serde_json::from_str::<Value>(&workflow_run(4243, "push", "acme/demo")).unwrap();
    other["path"] = json!(".github/workflows/other.yml");
    let runs = format!(
        "{{\"workflow_runs\":[{},{other}]}}",
        workflow_run(666, "pull_request", "mallory/demo")
    );
    let gh = fake_gh(
        bin.path(),
        &[
            (&format!("*\"actions/runs?head_sha={first}\"*"), &format!("printf '%s' '{runs}'")),
            ("*\"contents/.github/workflows/ci.yml\"*", USES_ACTION),
            ("*\"contents/.github/workflows/other.yml\"*", "printf 'jobs: {}\\n'"),
            (
                "*\"/artifacts?name=projections\"",
                r#"printf '%s' '{"artifacts":[{"name":"projections","expired":false}]}'"#,
            ),
            (
                "\"run download \"*",
                &format!("shift 8; cp -R '{}/.' \"$1\"", published.path().display()),
            ),
        ],
    );
    let cache = tempfile::tempdir().unwrap();
    let document = with_gh(&repository, &gh)
        .with_cache_in(cache.path())
        .unwrap()
        .with_artifacts(Vec::new(), true)
        .show("probe", &first, None)
        .unwrap();
    assert!(repository.probe_ran());
    assert_ne!(document["provenance"]["execution"]["source"], "ci");
    let calls = fs::read_to_string(&log).unwrap();
    assert!(!calls.contains("run download"), "{calls}");
    // Configuring the other workflow accepts its run, never the fork's.
    let configured = tempfile::tempdir().unwrap();
    let document = with_gh(&repository, &gh)
        .with_cache_in(configured.path())
        .unwrap()
        .with_ci_artifacts(Vec::new(), true, vec!["other.yml".into()])
        .show("probe", &first, None)
        .unwrap();
    assert!(!repository.probe_ran(), "{}", fs::read_to_string(&log).unwrap());
    assert_eq!(document["provenance"]["execution"]["ci"]["run"], 4243);
    assert_eq!(document["provenance"]["execution"]["official"], true);
    assert!(!fs::read_to_string(&log).unwrap().contains("run download 666"));
    // Its download was accepted only because the configuration named it, so
    // the default policy doesn't reuse it (nor the extraction cache).
    let document = with_gh(&repository, &gh)
        .with_cache_in(configured.path())
        .unwrap()
        .with_artifacts(Vec::new(), true)
        .show("probe", &first, None)
        .unwrap();
    assert!(repository.probe_ran());
    assert_ne!(document["provenance"]["execution"]["source"], "ci");
    // Naming it again reuses the download without downloading.
    fs::remove_file(&log).unwrap();
    let document = with_gh(&repository, &gh)
        .with_cache_in(configured.path())
        .unwrap()
        .with_ci_artifacts(Vec::new(), true, vec![".github/workflows/other.yml".into()])
        .show("probe", &first, None)
        .unwrap();
    assert!(!repository.probe_ran());
    assert_eq!(document["provenance"]["execution"]["official"], true);
    assert!(!log.exists());
}

#[test]
fn a_projections_workflow_only_on_a_branch_is_named_rather_than_blamed_on_a_paths_filter() {
    let (repository, first, _, published) = published();
    // The commit's push run of a workflow file that uses the Action at that
    // commit but isn't on the default branch, and an unrelated workflow's run.
    let mut projections = serde_json::from_str::<Value>(&workflow_run(4242, "push", "acme/demo")).unwrap();
    projections["path"] = json!(".github/workflows/projections.yml");
    let unrelated = workflow_run(4241, "push", "acme/demo");
    let lookup = |runs: &str, workflows: Vec<String>| {
        let bin = tempfile::tempdir().unwrap();
        let gh = fake_gh(
            bin.path(),
            &[
                (&format!("*\"actions/runs?head_sha={first}\"*"), &format!("printf '%s' '{runs}'")),
                (
                    &format!("*\"contents/.github/workflows/projections.yml?ref={first}\"*"),
                    USES_ACTION,
                ),
                (
                    "*\"contents/.github/workflows/projections.yml\"*",
                    "echo 'gh: Not Found (HTTP 404)' >&2; exit 1",
                ),
                ("*\"contents/.github/workflows/ci.yml\"*", "printf 'jobs: {}\\n'"),
                (
                    "*\"actions/runs/4242/artifacts\"*",
                    r#"printf '%s' '{"artifacts":[{"name":"projections","expired":false}]}'"#,
                ),
                (
                    "\"run download 4242\"*",
                    &format!("shift 8; cp -R '{}/.' \"$1\"", published.path().display()),
                ),
                ("*", r#"printf '%s' '{"workflow_runs":[]}'"#),
            ],
        );
        let runner = with_gh(&repository, &gh)
            .with_cache_base(tempfile::tempdir().unwrap().path())
            .with_ci_artifacts(Vec::new(), true, workflows);
        let document = runner.show("probe", &first, None).unwrap();
        let calls = fs::read_to_string(bin.path().join("calls.log")).unwrap();
        (document, runner.take_ci_notices(), calls)
    };
    let notice = |reason: &str| {
        format!(
            "CI hasn't projected `probe` at `{}`: {reason}. It was extracted here instead.",
            projections_cli::runtime::short(&first)
        )
    };

    let (document, notices, _) = lookup(&format!("{{\"workflow_runs\":[{unrelated},{projections}]}}"), Vec::new());
    assert!(repository.probe_ran());
    assert_ne!(document["provenance"]["execution"]["source"], "ci");
    assert_eq!(
        notices,
        [notice(
            "run 4242 of `.github/workflows/projections.yml` ran for it, but that workflow file isn't on the repository's default branch, so `--ci` doesn't count it as the Projections workflow: merge it to the default branch, or name it with `--ci-workflow projections.yml`"
        )]
    );
    assert!(!notices[0].contains("paths"), "{notices:?}");

    // An unrelated workflow's run alone explains nothing.
    let (_, notices, _) = lookup(&format!("{{\"workflow_runs\":[{unrelated}]}}"), Vec::new());
    assert!(repository.probe_ran());
    assert_eq!(
        notices,
        [notice(
            "no run of the Projections workflow ran for it (its triggers, such as a `paths` filter, may have skipped it), so CI has no extraction of it"
        )]
    );

    // Naming it accepts its run, without reading any branch's copy of a workflow file.
    let (document, notices, calls) = lookup(
        &format!("{{\"workflow_runs\":[{unrelated},{projections}]}}"),
        vec!["projections.yml".into()],
    );
    assert!(!repository.probe_ran());
    assert_eq!(document["provenance"]["execution"]["ci"]["run"], 4242);
    assert_eq!(document["provenance"]["execution"]["official"], true);
    assert!(notices.is_empty(), "{notices:?}");
    assert!(!calls.contains("?ref="), "{calls}");
}

#[test]
fn a_workflow_github_cannot_read_is_an_error_not_an_ineligible_workflow() {
    let (repository, first, _, _published) = published();
    let runs = format!("{{\"workflow_runs\":[{}]}}", workflow_run(4242, "push", "acme/demo"));
    let lookup = |workflow: &str| {
        let bin = tempfile::tempdir().unwrap();
        let gh = fake_gh(
            bin.path(),
            &[
                (&format!("*\"actions/runs?head_sha={first}\"*"), &format!("printf '%s' '{runs}'")),
                ("*\"contents/.github/workflows/ci.yml\"*", workflow),
            ],
        );
        let shown = with_gh(&repository, &gh)
            .with_cache_base(tempfile::tempdir().unwrap().path())
            .with_artifacts(Vec::new(), true)
            .show("probe", &first, None);
        let calls = fs::read_to_string(bin.path().join("calls.log")).unwrap();
        assert!(!calls.contains("artifacts"), "{calls}");
        shown
    };
    // Absent on the default branch, or not running the Action: not CI's
    // output, so the commit is extracted.
    for ineligible in ["echo 'gh: Not Found (HTTP 404)' >&2; exit 1", "printf 'jobs: {}\\n'"] {
        let document = lookup(ineligible).unwrap();
        assert!(repository.probe_ran(), "{ineligible}");
        assert_ne!(document["provenance"]["execution"]["source"], "ci");
    }
    // A rate limit or failed authentication says nothing about the workflow.
    for unreadable in [
        "echo 'gh: API rate limit exceeded for user ID 1. (HTTP 403)' >&2; exit 1",
        "echo 'gh: Bad credentials (HTTP 401)' >&2; exit 1",
    ] {
        let error = format!("{:#}", lookup(unreadable).unwrap_err());
        assert!(
            error.contains("couldn't read .github/workflows/ci.yml on the default branch of acme/demo"),
            "{error}"
        );
        assert!(!repository.probe_ran(), "{unreadable}");
    }
}

#[test]
fn an_imported_artifact_is_official_only_when_its_attestation_verifies() {
    let (repository, first, _, published) = published();
    let certificate = json!([{"verificationResult": {"signature": {"certificate": {
        "sourceRepositoryURI": "https://github.com/acme/demo",
        "githubWorkflowTrigger": "push",
        "runInvocationURI": "https://github.com/acme/demo/actions/runs/4242/attempts/1",
        "buildConfigURI": "https://github.com/acme/demo/.github/workflows/ci.yml@refs/heads/main"}}}}]);
    let attested = |run: String| {
        let bin = tempfile::tempdir().unwrap();
        let gh = fake_gh(
            bin.path(),
            &[
                (
                    &format!(
                        "\"attestation verify {}/projections.artifact.json --repo acme/demo\"*",
                        published.path().display()
                    ),
                    &format!("printf '%s' '{certificate}'"),
                ),
                ("*\"actions/runs/4242\"", &format!("printf '%s' '{run}'")),
                ("*\"contents/.github/workflows/ci.yml\"*", USES_ACTION),
                ("*\"actions/runs?head_sha=\"*", r#"printf '%s' '{"workflow_runs":[]}'"#),
            ],
        );
        let document = with_gh(&repository, &gh)
            .with_cache_base(tempfile::tempdir().unwrap().path())
            .with_artifacts(vec![published.path().into()], true)
            .show("probe", &first, None)
            .unwrap();
        assert!(!repository.probe_ran());
        (document["provenance"]["execution"].clone(), bin)
    };
    let (execution, _bin) = attested(workflow_run(4242, "push", "acme/demo"));
    assert_eq!(execution["official"], true);
    assert_eq!(execution["ci"]["authentication"], "attestation");
    assert_eq!(execution["ci"]["workflow"], ".github/workflows/ci.yml");
    // A run that failed after publishing it authenticates it too; one still running doesn't yet.
    let mut run = serde_json::from_str::<Value>(&workflow_run(4242, "push", "acme/demo")).unwrap();
    run["status"] = json!("completed");
    run["conclusion"] = json!("failure");
    let (execution, _bin) = attested(run.to_string());
    assert_eq!(execution["official"], true);
    run["status"] = json!("in_progress");
    run["conclusion"] = Value::Null;
    let (execution, _bin) = attested(run.to_string());
    assert_eq!(execution["official"], false);
    // A fork's run can't authenticate an artifact, even with an attestation.
    let (execution, _bin) = attested(workflow_run(4242, "pull_request", "mallory/demo"));
    assert_eq!(execution["official"], false);
    assert!(execution["ci"].get("authentication").is_none());

    // Without an attestation it is reused, labelled imported.
    let bin = tempfile::tempdir().unwrap();
    let gh = fake_gh(
        bin.path(),
        &[
            ("\"attestation verify \"*", "echo 'no attestations found' >&2; exit 1"),
            ("*\"actions/runs?head_sha=\"*", r#"printf '%s' '{"workflow_runs":[]}'"#),
        ],
    );
    let document = with_gh(&repository, &gh)
        .with_cache_base(tempfile::tempdir().unwrap().path())
        .with_artifacts(vec![published.path().into()], true)
        .show("probe", &first, None)
        .unwrap();
    assert!(!repository.probe_ran());
    assert_eq!(document["provenance"]["execution"]["official"], false);

    // When GitHub can't be reached, the import is still used; without one,
    // the failure is reported.
    let unavailable = fake_gh(bin.path(), &[("*", "echo 'gh: not logged in' >&2; exit 4")]);
    let document = with_gh(&repository, &unavailable)
        .with_cache_base(tempfile::tempdir().unwrap().path())
        .with_artifacts(vec![published.path().into()], true)
        .show("probe", &first, None)
        .unwrap();
    assert!(!repository.probe_ran());
    assert_eq!(document["provenance"]["execution"]["official"], false);
    assert!(
        with_gh(&repository, &unavailable)
            .with_cache_base(tempfile::tempdir().unwrap().path())
            .with_artifacts(Vec::new(), true)
            .show("probe", &first, None)
            .is_err()
    );
}

#[test]
fn a_parity_check_compares_a_local_extraction_with_ci() {
    let repository = Repository::new("");
    let first = git(repository.path(), &["rev-parse", "HEAD"]);
    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let extracted = repository.runner().show("probe", &first, None).unwrap();
    let directory = tempfile::tempdir().unwrap();
    artifact(directory.path(), &[("probe", &extracted)]);
    let runner = repository.runner().with_artifacts(vec![directory.path().into()], false);
    let (local, ci) = runner.parity("probe", &first).unwrap().unwrap();
    assert_eq!(local["digest"], ci["digest"]);
    assert_eq!(local["provenance"]["execution"]["source"], "local-materialized");
    assert_eq!(ci["provenance"]["execution"]["source"], "ci");
    // A commit CI never extracted has nothing to compare with.
    assert!(runner.parity("probe", "HEAD").unwrap().is_none());
    assert!(runner.parity("probe", "working-tree").is_err());
}

/// Runs the CLI in `root`, returning its JSON output and whether it succeeded.
fn cli(root: &Path, args: &[&str]) -> (Value, bool) {
    let output = Command::new(env!("CARGO_BIN_EXE_projections"))
        .args(args)
        .current_dir(root)
        .env("PROJECTIONS_CACHE_DIR", root.join(".git/test-cache"))
        .output()
        .unwrap();
    (
        serde_json::from_slice(&output.stdout).unwrap_or_else(|_| {
            panic!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        }),
        output.status.success(),
    )
}

fn determinism_step(report: &Value) -> &Value {
    report["projections"][0]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["id"] == "determinism")
        .unwrap()
}

#[test]
fn check_reruns_an_extraction_and_warns_when_runs_differ() {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "--template=", "--quiet"]);
    fs::create_dir_all(root.path().join(".projections")).unwrap();
    // The label is the extractor's process ID, which differs on every run.
    let varying = r#"cat >/dev/null; printf '{"protocolVersion":0,"schema":"graph/v0","entities":[{"id":"one","kind":"item","label":"%s"}],"relationships":[]}' "$$""#;
    fs::write(
        root.path().join(".projections/varying.json"),
        serde_json::to_vec(&json!({"id":"varying","renderer":"graph",
            "extractor":{"command":["/bin/sh","-c",varying]}}))
        .unwrap(),
    )
    .unwrap();
    commit(root.path());
    let (report, ok) = cli(root.path(), &["check", "-p", "varying", "--no-render", "--trust", "--json"]);
    let step = determinism_step(&report);
    assert_eq!(step["status"], "warn", "{report}");
    let message = step["message"].as_str().unwrap();
    assert!(message.contains("entity one (/label)"), "{message}");
    assert!(message.contains("environmental"), "{message}");
    assert!(ok, "a determinism warning doesn't fail check: {report}");
    let (report, ok) = cli(
        root.path(),
        &["check", "-p", "varying", "--no-render", "--trust", "--json", "--strict-determinism"],
    );
    assert_eq!(determinism_step(&report)["status"], "fail");
    assert!(!ok);

    // Declared volatile, a field that varies within its tolerance is expected
    // variation: the rerun passes.
    let volatile = r#"cat >/dev/null; printf '{"protocolVersion":0,"schema":"graph/v0","entities":[{"id":"one","kind":"item","label":"one","data":{"pid":%s}}],"relationships":[],"volatile":[{"path":"/data/pid"}]}' "$$""#;
    let definition = root.path().join(".projections/varying.json");
    let mut tolerant: Value = serde_json::from_slice(&fs::read(&definition).unwrap()).unwrap();
    tolerant["extractor"]["command"][2] = json!(volatile);
    fs::write(&definition, serde_json::to_vec(&tolerant).unwrap()).unwrap();
    let (report, ok) = cli(
        root.path(),
        &["check", "-p", "varying", "--no-render", "--trust", "--json", "--strict-determinism"],
    );
    let step = determinism_step(&report);
    assert_eq!(step["status"], "pass", "{report}");
    assert!(step["message"].as_str().unwrap().contains("within the declared volatile"));
    assert!(ok, "{report}");
    // Declared pure, marking fields volatile is suspicious: a warning.
    tolerant["execution"] = json!({"determinism": "pure"});
    fs::write(&definition, serde_json::to_vec(&tolerant).unwrap()).unwrap();
    let (report, _) = cli(root.path(), &["check", "-p", "varying", "--no-render", "--trust", "--json"]);
    let step = determinism_step(&report);
    assert_eq!(step["status"], "warn", "{report}");
    assert!(step["message"].as_str().unwrap().contains("declared pure"));

    // Declared observed, it varies by design and isn't rerun.
    let mut observed: Value = serde_json::from_slice(&fs::read(&definition).unwrap()).unwrap();
    observed["execution"] = json!({"determinism": "observed"});
    fs::write(&definition, serde_json::to_vec(&observed).unwrap()).unwrap();
    let (report, _) = cli(root.path(), &["check", "-p", "varying", "--no-render", "--trust", "--json"]);
    assert_eq!(determinism_step(&report)["status"], "skip");
}

#[test]
fn determinism_classes_decide_what_the_cache_reuses() {
    let repository = Repository::new("");
    let cache = tempfile::tempdir().unwrap();
    let first = git(repository.path(), &["rev-parse", "HEAD"]);
    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let definition = repository.path().join(".projections/probe.json");
    let mut probe: Value = serde_json::from_slice(&fs::read(&definition).unwrap()).unwrap();
    // Observed: never reused.
    probe["execution"]["determinism"] = json!("observed");
    fs::write(&definition, serde_json::to_vec(&probe).unwrap()).unwrap();
    let runner = repository.runner().with_cache_in(cache.path()).unwrap();
    let document = runner.show("probe", &first, Some("working-tree")).unwrap();
    assert_eq!(document["provenance"]["execution"]["determinism"], "observed");
    assert!(document["provenance"]["execution"]["at"].as_str().unwrap().ends_with('Z'));
    runner.show("probe", &first, Some("working-tree")).unwrap();
    assert_eq!(runner.cache_hits(), 0);
    assert!(repository.probe_ran());
    // Pure: keyed by the tree alone, so a different granted environment still hits.
    probe["execution"]["determinism"] = json!("pure");
    fs::write(&definition, serde_json::to_vec(&probe).unwrap()).unwrap();
    let runner = repository.runner().with_cache_in(cache.path()).unwrap();
    runner.show("probe", &first, Some("working-tree")).unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let runner = repository
        .runner()
        .with_variables(BTreeMap::from([(
            "PROBE".to_owned(),
            elsewhere.path().join("request.json").to_string_lossy().into_owned(),
        )]))
        .with_cache_in(cache.path())
        .unwrap();
    let pure = runner.show("probe", &first, Some("working-tree")).unwrap();
    assert_eq!(runner.cache_hits(), 1);
    assert_eq!(pure["provenance"]["execution"]["determinism"], "pure");
    // Environmental (the default): another environment is a miss.
    probe["execution"].as_object_mut().unwrap().remove("determinism");
    fs::write(&definition, serde_json::to_vec(&probe).unwrap()).unwrap();
    let runner = repository.runner().with_cache_in(cache.path()).unwrap();
    runner.show("probe", &first, Some("working-tree")).unwrap();
    let runner = repository
        .runner()
        .with_variables(BTreeMap::from([(
            "PROBE".to_owned(),
            elsewhere.path().join("request.json").to_string_lossy().into_owned(),
        )]))
        .with_cache_in(cache.path())
        .unwrap();
    runner.show("probe", &first, Some("working-tree")).unwrap();
    assert_eq!(runner.cache_hits(), 0);
}

#[test]
fn pure_built_ins_give_identical_reruns() {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "--template=", "--quiet"]);
    fs::create_dir_all(root.path().join("packages/a")).unwrap();
    fs::create_dir_all(root.path().join(".github/workflows")).unwrap();
    fs::write(
        root.path().join("package.json"),
        r#"{"name":"root","private":true,"workspaces":["packages/*"]}"#,
    )
    .unwrap();
    fs::write(root.path().join("packages/a/package.json"), r#"{"name":"a","version":"1.0.0"}"#).unwrap();
    fs::write(root.path().join("packages/a/index.js"), "// a\nexport const a = 1\n").unwrap();
    fs::write(root.path().join("schema.prisma"), "model User {\n  id Int @id\n}\n").unwrap();
    fs::write(
        root.path().join(".github/workflows/ci.yml"),
        "on: push\njobs:\n  build:\n    runs-on: ubuntu-latest\n    steps: [{run: echo}]\n  test:\n    needs: build\n    runs-on: ubuntu-latest\n    steps: [{run: echo}]\n",
    )
    .unwrap();
    let definitions = [
        json!({"id":"map","extractor":"repository-map","renderer":"file-packing","inputs":{"lines":true}}),
        json!({"id":"lines","extractor":"code-statistics","renderer":"bar-chart"}),
        json!({"id":"packages","extractor":"workspace-dependencies","renderer":"dependencies"}),
        json!({"id":"schema","extractor":"prisma-schema","renderer":"entity-relationship"}),
        json!({"id":"jobs","extractor":"github-actions-jobs","renderer":"graph","inputs":{"workflowPath":".github/workflows/ci.yml"}}),
    ];
    fs::create_dir_all(root.path().join(".projections")).unwrap();
    for definition in &definitions {
        fs::write(
            root.path()
                .join(format!(".projections/{}.json", definition["id"].as_str().unwrap())),
            serde_json::to_vec(definition).unwrap(),
        )
        .unwrap();
    }
    let head = commit(root.path());
    let runner = Runner::new(root.path().into(), false).with_executable(env!("CARGO_BIN_EXE_projections"));
    for definition in &definitions {
        let id = definition["id"].as_str().unwrap();
        // From Git objects, in place, and again: always the same extraction.
        let objects = runner.show(id, &head, None).unwrap_or_else(|error| panic!("{id}: {error:#}"));
        assert_eq!(objects["provenance"]["execution"]["determinism"], "pure", "{id}");
        assert_eq!(objects["provenance"]["execution"]["source"], "local-git-objects", "{id}");
        let in_place = runner.show(id, "working-tree", None).unwrap();
        let again = runner.show(id, "working-tree", None).unwrap();
        assert_eq!(objects["digest"], in_place["digest"], "{id}");
        assert_eq!(in_place["digest"], again["digest"], "{id}");
    }
}

/// A repository whose `scoped` projection, a custom extractor, reads
/// `api/schema.txt` (and, when `outside`, also `file.txt`) through the request,
/// with `execution.scope` `["api"]`.
fn scoped_repository(outside: bool) -> (tempfile::TempDir, String) {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "--template=", "--quiet"]);
    fs::create_dir_all(root.path().join("api")).unwrap();
    fs::write(root.path().join("api/schema.txt"), "v1").unwrap();
    fs::write(root.path().join("file.txt"), "first").unwrap();
    fs::create_dir_all(root.path().join(".projections")).unwrap();
    let reads = if outside {
        "['api/schema.txt', 'file.txt']"
    } else {
        "['api/schema.txt']"
    };
    let script = format!(
        "const fs = require('fs'), path = require('path'); const request = JSON.parse(fs.readFileSync(0, 'utf8'));
         const label = {reads}.map(file => fs.existsSync(path.join(request.repository.root, file)) ? fs.readFileSync(path.join(request.repository.root, file), 'utf8') : 'missing').join('+');
         process.stdout.write(JSON.stringify({{protocolVersion: 0, schema: 'graph/v0', entities: [{{id: 'schema', kind: 'schema', label}}], relationships: []}}))"
    );
    let node = std::env::var("PROJECTIONS_TEST_NODE").unwrap_or_else(|_| "node".into());
    fs::write(
        root.path().join(".projections/scoped.json"),
        serde_json::to_vec(&json!({"id":"scoped","renderer":"graph",
            "extractor":{"command":[node,"-e",script]},"execution":{"scope":["api"]}}))
        .unwrap(),
    )
    .unwrap();
    let head = commit(root.path());
    (root, head)
}

#[test]
fn a_verified_scope_keys_the_cache_so_edits_outside_it_are_hits() {
    let (root, first) = scoped_repository(false);
    let cache = tempfile::tempdir().unwrap();
    let runner = || {
        Runner::new(root.path().into(), true)
            .with_executable(env!("CARGO_BIN_EXE_projections"))
            .with_cache_in(cache.path())
            .unwrap()
    };
    // Unverified: a commit that changes only a file outside the scope is a miss.
    runner().show("scoped", &first, None).unwrap();
    fs::write(root.path().join("file.txt"), "second").unwrap();
    let second = commit(root.path());
    let unverified = runner();
    unverified.show("scoped", &second, None).unwrap();
    assert_eq!(unverified.cache_hits(), 0);
    // check verifies it; then edits outside the scope are hits.
    let (scope, variation) = runner().verify_scope("scoped").unwrap().unwrap();
    assert_eq!(scope, ["api"]);
    assert!(variation.identical());
    assert_eq!(runner().working_identity("scoped").unwrap()["scopeVerified"], true);
    runner().show("scoped", &second, None).unwrap();
    fs::write(root.path().join("file.txt"), "third").unwrap();
    let third = commit(root.path());
    let verified = runner();
    let document = verified.show("scoped", &third, None).unwrap();
    assert_eq!(verified.cache_hits(), 1);
    assert_eq!(document["provenance"]["execution"]["scope"], json!(["api"]));
    // An edit inside it is a miss.
    fs::write(root.path().join("api/schema.txt"), "v2").unwrap();
    let fourth = commit(root.path());
    let edited = runner();
    let document = edited.show("scoped", &fourth, None).unwrap();
    assert_eq!(edited.cache_hits(), 0);
    assert_eq!(document["extraction"]["entities"][0]["label"], "v2");
}

/// A scope's globs name what they match in each revision: the extractor's request names those paths, a matching file
/// added later included, and `check` verifies the scope as declared.
#[test]
fn a_scope_with_globs_names_what_each_revision_matches() {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "--template=", "--quiet"]);
    for file in [
        "adapters/a/package.json",
        "adapters/b/package.json",
        "adapters/b/src.ts",
        "file.txt",
    ] {
        let path = root.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "{}").unwrap();
    }
    fs::create_dir_all(root.path().join(".projections")).unwrap();
    let script = "const fs = require('fs'), path = require('path'); const request = JSON.parse(fs.readFileSync(0, 'utf8'));
         const read = request.repository.scope.filter(file => fs.existsSync(path.join(request.repository.root, file)));
         process.stdout.write(JSON.stringify({protocolVersion: 0, schema: 'graph/v0', entities: [{id: 'scope', kind: 'scope', label: read.join(',')}], relationships: []}))";
    let node = std::env::var("PROJECTIONS_TEST_NODE").unwrap_or_else(|_| "node".into());
    fs::write(
        root.path().join(".projections/globbed.json"),
        serde_json::to_vec(&json!({"id":"globbed","renderer":"graph",
            "extractor":{"command":[node,"-e",script]},"execution":{"scope":["adapters/*/package.json"]}}))
        .unwrap(),
    )
    .unwrap();
    let first = commit(root.path());
    let runner = || {
        Runner::new(root.path().into(), true)
            .with_executable(env!("CARGO_BIN_EXE_projections"))
            .with_cache_base(tempfile::tempdir().unwrap().path())
    };
    let label = |revision: &str| runner().show("globbed", revision, None).unwrap()["extraction"]["entities"][0]["label"].clone();
    assert_eq!(label(&first), "adapters/a/package.json,adapters/b/package.json");
    fs::create_dir_all(root.path().join("adapters/c")).unwrap();
    fs::write(root.path().join("adapters/c/package.json"), "{}").unwrap();
    let second = commit(root.path());
    assert_eq!(
        label(&second),
        "adapters/a/package.json,adapters/b/package.json,adapters/c/package.json"
    );
    assert_eq!(label(&first), "adapters/a/package.json,adapters/b/package.json");
    let (scope, variation) = runner().verify_scope("globbed").unwrap().unwrap();
    assert_eq!(scope, ["adapters/*/package.json"]);
    assert!(variation.identical());
}

#[test]
fn a_scope_the_extractor_reads_outside_of_is_not_verified() {
    let (root, _) = scoped_repository(true);
    let runner = Runner::new(root.path().into(), true)
        .with_executable(env!("CARGO_BIN_EXE_projections"))
        .with_cache_base(tempfile::tempdir().unwrap().path());
    let (_, variation) = runner.verify_scope("scoped").unwrap().unwrap();
    assert!(!variation.identical());
    assert!(variation.describe(5).contains("entity schema (/label)"));
    assert_eq!(runner.working_identity("scoped").unwrap()["scopeVerified"], false);
    // check says so.
    let (report, ok) = cli(root.path(), &["check", "-p", "scoped", "--no-render", "--trust", "--json"]);
    let step = report["projections"][0]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["id"] == "scope")
        .unwrap()
        .clone();
    assert_eq!(step["status"], "warn", "{report}");
    assert!(step["message"].as_str().unwrap().contains("reads outside its scope"));
    assert!(ok);
}

#[test]
fn a_built_in_reading_through_the_sdk_enforces_its_scope() {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "--template=", "--quiet"]);
    fs::create_dir_all(root.path().join("src")).unwrap();
    fs::create_dir_all(root.path().join(".github/workflows")).unwrap();
    fs::write(root.path().join("src/a.txt"), "a").unwrap();
    fs::write(root.path().join("notes.txt"), "n").unwrap();
    fs::write(
        root.path().join(".github/workflows/ci.yml"),
        "on: push\njobs:\n  build:\n    runs-on: ubuntu-latest\n    steps: [{run: echo}]\n",
    )
    .unwrap();
    fs::create_dir_all(root.path().join(".projections")).unwrap();
    for definition in [
        json!({"id":"files","extractor":"repository-map","renderer":"file-packing","execution":{"scope":["src"]}}),
        json!({"id":"jobs","extractor":"github-actions-jobs","renderer":"graph",
            "inputs":{"workflowPath":".github/workflows/ci.yml"},"execution":{"scope":["src"]}}),
        json!({"id":"implied","extractor":"github-actions-jobs","renderer":"graph",
            "inputs":{"workflowPath":".github/workflows/ci.yml"}}),
    ] {
        fs::write(
            root.path()
                .join(format!(".projections/{}.json", definition["id"].as_str().unwrap())),
            serde_json::to_vec(&definition).unwrap(),
        )
        .unwrap();
    }
    let head = commit(root.path());
    let cache = tempfile::tempdir().unwrap();
    let runner = Runner::new(root.path().into(), false)
        .with_executable(env!("CARGO_BIN_EXE_projections"))
        .with_cache_in(cache.path())
        .unwrap();
    // Only the scope is listed, from Git objects and in place.
    for revision in [head.as_str(), "working-tree"] {
        let document = runner.show("files", revision, None).unwrap();
        let ids: Vec<&str> = document["extraction"]["entities"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|entity| entity["id"].as_str().filter(|id| id.starts_with("file:")))
            .collect();
        assert_eq!(ids, ["file:src/a.txt"], "{revision}");
        assert_eq!(document["provenance"]["execution"]["scope"], json!(["src"]));
    }
    // A read outside the declared scope fails loudly, naming the path.
    let error = format!("{:#}", runner.show("jobs", &head, None).unwrap_err());
    assert!(
        error.contains(".github/workflows/ci.yml") && error.contains("outside its declared scope"),
        "{error}"
    );
    // A built-in's inputs imply its scope; an edit outside it is a cache hit.
    runner.show("implied", "working-tree", None).unwrap();
    fs::write(root.path().join("notes.txt"), "edited").unwrap();
    let again = Runner::new(root.path().into(), false)
        .with_executable(env!("CARGO_BIN_EXE_projections"))
        .with_cache_in(cache.path())
        .unwrap();
    let document = again.show("implied", "working-tree", None).unwrap();
    assert_eq!(again.cache_hits(), 1);
    assert_eq!(document["provenance"]["execution"]["scope"], json!([".github/workflows/ci.yml"]));
}

/// A repository whose first commit defines a Prisma projection over a schema
/// it doesn't have yet, as acme's `database` did before its API service was
/// added, and whose second commit adds the schema: the two commits.
fn schema_added_later() -> (tempfile::TempDir, String, String) {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "--template=", "--quiet"]);
    fs::write(root.path().join("README.md"), "acme\n").unwrap();
    fs::create_dir_all(root.path().join(".projections")).unwrap();
    fs::write(
        root.path().join(".projections/database.json"),
        r#"{"id":"database","title":"API database schema","extractor":"prisma-schema","renderer":"database","inputs":{"schema":"packages/api/prisma/schema.prisma"}}"#,
    )
    .unwrap();
    let first = commit(root.path());
    fs::create_dir_all(root.path().join("packages/api/prisma")).unwrap();
    fs::write(
        root.path().join("packages/api/prisma/schema.prisma"),
        "model User {\n  id Int @id\n  email String @unique\n}\n",
    )
    .unwrap();
    let second = commit(root.path());
    (root, first, second)
}

fn run_cli(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_projections"))
        .args(args)
        .current_dir(root)
        .env("PROJECTIONS_CACHE_DIR", root.join(".git/test-cache"))
        .output()
        .unwrap()
}

#[test]
fn a_comparison_across_the_commit_that_adds_a_declared_input_shows_it_added_with_a_notice() {
    let (root, first, second) = schema_added_later();
    let short = |commit: &str| commit[..8].to_owned();
    let changes = |document: &Value| -> Vec<(String, String)> {
        document["comparison"]["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|change| {
                (
                    change["id"].as_str().unwrap().to_owned(),
                    change["status"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    // Missing on the Before side: everything is added.
    let range = format!("{first}..{second}");
    let output = run_cli(root.path(), &["compare", &range, "-p", "database", "--json"]);
    assert!(output.status.success(), "{output:?}");
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    let notice = format!(
        "`packages/api/prisma/schema.prisma` is new at `{}`: it doesn't exist at `{}`, so everything in it shows as added.",
        short(&second),
        short(&first)
    );
    assert_eq!(document["notices"], json!([notice]));
    assert!(String::from_utf8_lossy(&output.stderr).contains(&notice));
    let added = changes(&document);
    assert!(!added.is_empty());
    assert!(added.iter().all(|(_, status)| status == "added"), "{added:?}");
    assert_eq!(
        document["before"]["extraction"]["missingInputs"],
        json!(["packages/api/prisma/schema.prisma"])
    );
    assert!(document["after"]["extraction"].get("missingInputs").is_none());
    // Missing on the After side: everything is removed.
    let range = format!("{second}..{first}");
    let output = run_cli(root.path(), &["compare", &range, "-p", "database"]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains(&format!(
            "Note: `packages/api/prisma/schema.prisma` is removed at `{}`: it exists at `{}`, so everything in it shows as removed.",
            short(&first),
            short(&second)
        )),
        "{text}"
    );
    // Every item it had shows as removed: the summary says the change removed it, rather than counting each.
    assert!(text.contains("\nRemoved in this change: "), "{text}");
    assert!(!text.contains(" changes in "), "{text}");
    let output = run_cli(root.path(), &["compare", &range, "-p", "database", "--json"]);
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    let removed = changes(&document);
    assert!(!removed.is_empty() && removed.iter().all(|(_, status)| status == "removed"));
    // The saved comparison, with its notice, validates.
    projections_cli::artifact::validate_comparison(&document).unwrap();
    // One revision alone: nothing to show there, said plainly.
    let output = run_cli(root.path(), &["show", &first, "-p", "database"]);
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains(&format!(
            "Note: Projection `database` has nothing to show at `{}`: `packages/api/prisma/schema.prisma` doesn't exist there.",
            short(&first)
        )),
        "{output:?}"
    );
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains("The extraction is empty."),
        "{output:?}"
    );
}

#[test]
fn check_still_fails_when_a_declared_input_is_missing_where_it_checks() {
    let (root, _, _) = schema_added_later();
    fs::remove_file(root.path().join("packages/api/prisma/schema.prisma")).unwrap();
    let (report, ok) = cli(root.path(), &["check", "-p", "database", "--no-render", "--json"]);
    assert!(!ok, "{report}");
    let step = report["projections"][0]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["id"] == "extract")
        .unwrap();
    assert_eq!(step["status"], "fail", "{report}");
    assert!(
        step["message"].as_str().unwrap().contains("`packages/api/prisma/schema.prisma`"),
        "{report}"
    );
}

#[test]
fn a_schema_that_exists_but_does_not_parse_fails_without_the_executables_path() {
    let (root, _, _) = schema_added_later();
    fs::write(root.path().join("packages/api/prisma/schema.prisma"), "model User {\n").unwrap();
    let broken = commit(root.path());
    let runner = Runner::new(root.path().into(), false)
        .with_executable(env!("CARGO_BIN_EXE_projections"))
        .with_cache_base(tempfile::tempdir().unwrap().path());
    let error = runner.show("database", &broken, None).unwrap_err();
    let message = projections_cli::runtime::diagnostic(&error)["message"].as_str().unwrap().to_owned();
    assert!(message.starts_with("Extractor prisma-schema"), "{message}");
    assert!(message.contains("schema.prisma"), "{message}");
    assert!(!message.contains(env!("CARGO_BIN_EXE_projections")), "{message}");
    assert!(!message.contains("exited with"), "{message}");
    // Once: the message isn't followed by the stderr it came from.
    assert_eq!(message.matches("schema.prisma").count(), 1, "{message}");
    let report = projections_cli::diagnostics::report(&error);
    assert!(
        !report["message"].as_str().unwrap().contains(env!("CARGO_BIN_EXE_projections")),
        "{report}"
    );
}

#[test]
fn an_extractor_out_of_time_is_told_about_execution_timeout_ms() {
    let repository = Repository::new("");
    fs::write(
        repository.path().join(".projections/slow.json"),
        serde_json::to_vec(&json!({"id":"slow","renderer":"graph",
            "extractor":{"command":["/bin/sh","-c","/bin/sleep 5"]},"execution":{"timeoutMs":100}}))
        .unwrap(),
    )
    .unwrap();
    let error = repository.runner().show("slow", "working-tree", None).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("timed out after 100 ms"), "{message}");
    assert!(message.contains("execution.timeoutMs"), "{message}");
    let report = projections_cli::diagnostics::report(&error);
    assert!(report["hint"].as_str().unwrap().contains("execution.timeoutMs"), "{report}");
}

#[test]
fn an_extractor_stopped_on_timeout_leaves_no_temporary_files() {
    let repository = Repository::new("");
    let marker = tempfile::tempdir().unwrap();
    let said = marker.path().join("tmpdir");
    // What a killed `go run` leaves: a build directory in the temporary directory.
    let script = format!(
        "mkdir \"$TMPDIR/go-build1\" && touch \"$TMPDIR/go-build1/main\" && printf %s \"$TMPDIR\" > '{}' && /bin/sleep 5",
        said.display()
    );
    fs::write(
        repository.path().join(".projections/slow.json"),
        serde_json::to_vec(&json!({"id":"slow","renderer":"graph",
            "extractor":{"command":["/bin/sh","-c",script]},"execution":{"timeoutMs":2000}}))
        .unwrap(),
    )
    .unwrap();
    let error = repository.runner().show("slow", "working-tree", None).unwrap_err();
    assert!(format!("{error:#}").contains("timed out"), "{error:#}");
    let temporary = fs::read_to_string(&said).unwrap();
    assert!(
        Path::new(&temporary).starts_with(std::env::temp_dir()) && temporary.contains("projections-extraction-"),
        "{temporary}"
    );
    assert!(!Path::new(&temporary).exists(), "{temporary} is left behind");
}

#[test]
fn an_extractor_out_of_disk_space_says_the_disk_is_full() {
    let repository = Repository::new("");
    fs::write(
        repository.path().join(".projections/full.json"),
        serde_json::to_vec(&json!({"id":"full","renderer":"graph",
            "extractor":{"command":["/bin/sh","-c","echo 'write /tmp/go-build1/a: no space left on device' >&2; exit 1"]}}))
        .unwrap(),
    )
    .unwrap();
    let error = repository.runner().show("full", "working-tree", None).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("The disk is full: "), "{message}");
    assert!(message.contains("where the extractor's temporary files go"), "{message}");
    // What the terminal and --json show.
    let report = projections_cli::diagnostics::report(&error);
    assert!(report["message"].as_str().unwrap().contains("The disk is full: "), "{report}");
}

#[test]
fn built_in_defaults_stay_addressable_by_id_beside_authored_definitions() {
    let repository = Repository::new("");
    fs::write(repository.path().join("package.json"), r#"{"name":"fixture"}"#).unwrap();
    let runner = repository.runner();
    let listed = runner.discover("working-tree").unwrap();
    assert!(listed.iter().all(|definition| definition["id"] != "workspace-dependencies"));
    let document = runner.show("workspace-dependencies", "working-tree", None).unwrap();
    assert_eq!(document["projection"]["id"], "workspace-dependencies");
    // A definition of the repository's own with that ID shadows the default.
    fs::write(
        repository.path().join(".projections/workspace-dependencies.json"),
        serde_json::to_vec(
            &json!({"id":"workspace-dependencies","title":"Mine","extractor":"workspace-dependencies","renderer":"dependencies"}),
        )
        .unwrap(),
    )
    .unwrap();
    let document = runner.show("workspace-dependencies", "working-tree", None).unwrap();
    assert_eq!(document["projection"]["title"], "Mine");
    // The repository map is no default: only a definition makes it addressable.
    assert!(runner.show("repository-map", "working-tree", None).is_err());
    assert!(runner.show("nothing", "working-tree", None).is_err());
}

#[test]
fn a_definition_revision_too_large_to_copy_copies_only_the_projections_files() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    git(root, &["init", "--template=", "--quiet"]);
    fs::create_dir_all(root.join(".projections/probe")).unwrap();
    fs::write(
        root.join(".projections/probe/extract.sh"),
        format!("cat > /dev/null; printf '%s' '{EXTRACTION}'\n"),
    )
    .unwrap();
    fs::write(
        root.join(".projections/probe.json"),
        serde_json::to_vec(&json!({"id":"probe","renderer":"graph",
            "extractor":{"command":["/bin/sh",".projections/probe/extract.sh"]},"execution":{"scope":["data"]}}))
        .unwrap(),
    )
    .unwrap();
    fs::create_dir_all(root.join("data")).unwrap();
    fs::write(root.join("data/a.txt"), "a").unwrap();
    fs::write(root.join("large.bin"), vec![b'x'; 64 * 1024]).unwrap();
    let definition = commit(root);
    fs::write(root.join("data/a.txt"), "b").unwrap();
    commit(root);
    let output = Command::new(env!("CARGO_BIN_EXE_projections"))
        .args([
            "show",
            "-p",
            "probe",
            "--trust",
            "--json",
            "HEAD",
            "--definition-revision",
            &definition,
        ])
        .current_dir(root)
        .env("PROJECTIONS_CACHE_DIR", root.join(".git/test-cache"))
        .env("PROJECTIONS_MAX_COPY_BYTES", "16384")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", String::from_utf8_lossy(&output.stderr));
    let document: Value = serde_json::from_str(&stdout).unwrap();
    let limitations = document["provenance"]["limitations"].to_string();
    assert!(limitations.contains("too large to copy whole (16384 bytes)"), "{limitations}");
}

/// A repository whose `items` projection runs `tools/extract.mjs` (its declared
/// source), which lists `data/items.json`: through `request.repository.root`,
/// or, when `beside`, relative to its working directory. Two commits list `a`,
/// then `a` and `b`; the working tree adds `c`.
fn items_repository(beside: bool, execution: Value) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "--template=", "--quiet"]);
    fs::create_dir_all(root.path().join("tools")).unwrap();
    fs::create_dir_all(root.path().join("data")).unwrap();
    fs::create_dir_all(root.path().join(".projections")).unwrap();
    let file = if beside {
        "'data/items.json'"
    } else {
        "join(request.repository.root, request.repository.project, 'data/items.json')"
    };
    fs::write(
        root.path().join("tools/extract.mjs"),
        format!(
            "import {{readFileSync}} from 'node:fs'
import {{join}} from 'node:path'
const request = JSON.parse(readFileSync(0, 'utf8'))
const items = JSON.parse(readFileSync({file}, 'utf8'))
process.stdout.write(JSON.stringify({{protocolVersion: 0, schema: 'graph/v0', entities: items.map(id => ({{id: `item:${{id}}`, kind: 'item', label: id}})), relationships: []}}))
"
        ),
    )
    .unwrap();
    let node = std::env::var("PROJECTIONS_TEST_NODE").unwrap_or_else(|_| "node".into());
    let mut definition = json!({"id":"items","renderer":"graph",
        "extractor":{"command":[node,"tools/extract.mjs"],"sources":["tools/extract.mjs"]}});
    if !execution.is_null() {
        definition["execution"] = execution;
    }
    fs::write(
        root.path().join(".projections/items.json"),
        serde_json::to_vec(&definition).unwrap(),
    )
    .unwrap();
    fs::write(root.path().join("data/items.json"), r#"["a"]"#).unwrap();
    commit(root.path());
    fs::write(root.path().join("data/items.json"), r#"["a","b"]"#).unwrap();
    commit(root.path());
    fs::write(root.path().join("data/items.json"), r#"["a","b","c"]"#).unwrap();
    root
}

/// What a comparison of `items` changes, by ID and status.
fn compared_items(root: &Path, range: &str) -> Vec<(String, String)> {
    let output = run_cli(root, &["compare", range, "-p", "items", "--trust", "--json"]);
    assert!(output.status.success(), "{output:?}");
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    document["comparison"]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| {
            (
                change["id"].as_str().unwrap().to_owned(),
                change["status"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn each_side_of_a_comparison_reads_its_own_revision_through_the_root() {
    for execution in [Value::Null, json!({"determinism": "pure"}), json!({"scope": ["data"]})] {
        let root = items_repository(false, execution.clone());
        // Twice: the second comparison reuses cached extractions, each of its own revision.
        for _ in 0..2 {
            assert_eq!(
                compared_items(root.path(), "HEAD~1..HEAD"),
                [("item:b".to_owned(), "added".to_owned())],
                "{execution}"
            );
            assert_eq!(
                compared_items(root.path(), "HEAD"),
                [("item:c".to_owned(), "added".to_owned())],
                "{execution}"
            );
        }
    }
}

#[test]
fn a_declared_rename_applies_only_to_pairs_with_both_ids() {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "--template=", "--quiet"]);
    fs::create_dir_all(root.path().join("tools")).unwrap();
    fs::create_dir_all(root.path().join("data")).unwrap();
    fs::create_dir_all(root.path().join(".projections")).unwrap();
    fs::write(
        root.path().join("tools/extract.mjs"),
        "import {readFileSync} from 'node:fs'
import {join} from 'node:path'
const request = JSON.parse(readFileSync(0, 'utf8'))
const items = JSON.parse(readFileSync(join(request.repository.root, request.repository.project, 'data/items.json'), 'utf8'))
process.stdout.write(JSON.stringify({protocolVersion: 0, schema: 'graph/v0', entities: items.map(id => ({id: `item:${id}`, kind: 'item', label: id})), relationships: []}))
",
    )
    .unwrap();
    let node = std::env::var("PROJECTIONS_TEST_NODE").unwrap_or_else(|_| "node".into());
    let definition = json!({"id":"items","renderer":"graph",
        "extractor":{"command":[node,"tools/extract.mjs"],"sources":["tools/extract.mjs"]},
        "correspondence":{"item:new":["item:old"]}});
    fs::write(
        root.path().join(".projections/items.json"),
        serde_json::to_vec(&definition).unwrap(),
    )
    .unwrap();
    // Neither ID, the previous one only, both, the current one only.
    for items in [r#"["x"]"#, r#"["x","old"]"#, r#"["x","old","new"]"#, r#"["x","new"]"#, r#"["new"]"#] {
        fs::write(root.path().join("data/items.json"), items).unwrap();
        commit(root.path());
    }
    let changes = |range: &str| -> Vec<(String, String, String)> {
        let output = run_cli(root.path(), &["compare", range, "-p", "items", "--trust", "--json"]);
        assert!(output.status.success(), "{range}: {output:?}");
        let document: Value = serde_json::from_slice(&output.stdout).unwrap();
        document["comparison"]["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|change| {
                let text = |key: &str| change[key].as_str().unwrap().to_owned();
                (text("id"), text("status"), text("correspondence"))
            })
            .collect()
    };
    let change = |id: &str, status: &str, correspondence: &str| (id.to_owned(), status.to_owned(), correspondence.to_owned());
    assert_eq!(changes("HEAD~4..HEAD~3"), [change("item:old", "added", "none")]);
    assert_eq!(changes("HEAD~3..HEAD~2"), [change("item:new", "added", "none")]);
    assert_eq!(changes("HEAD~2..HEAD~1"), [change("item:old", "removed", "none")]);
    assert_eq!(changes("HEAD~3..HEAD~1"), [change("item:new", "modified", "declared")]);
    assert_eq!(changes("HEAD~1..HEAD"), [change("item:x", "removed", "none")]);
}

fn own_files_step(report: &Value) -> Value {
    report["projections"][0]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["id"] == "own-files")
        .cloned()
        .unwrap_or_else(|| panic!("no own-files step: {report}"))
}

#[test]
fn check_warns_when_an_extractor_reads_files_beside_it_rather_than_through_the_root() {
    // Read beside it, the file comes from the definition's revision on both
    // sides of a comparison, which then shows no change.
    let root = items_repository(true, Value::Null);
    assert_eq!(compared_items(root.path(), "HEAD~1..HEAD"), []);
    let (report, ok) = cli(root.path(), &["check", "-p", "items", "--no-render", "--trust", "--json"]);
    let step = own_files_step(&report);
    assert_eq!(step["status"], "warn", "{report}");
    let message = step["message"].as_str().unwrap();
    assert!(message.contains("tools/extract.mjs"), "{message}");
    assert!(message.contains("request.repository.root"), "{message}");
    assert!(ok, "the warning doesn't fail check: {report}");

    // Read through the root, it passes.
    let root = items_repository(false, Value::Null);
    let (report, ok) = cli(root.path(), &["check", "-p", "items", "--no-render", "--trust", "--json"]);
    assert_eq!(own_files_step(&report)["status"], "pass", "{report}");
    assert!(ok, "{report}");
}

/// A relative command Git ignores, such as a virtual environment's
/// interpreter, runs in the working tree but not from the definition's
/// revision: check says it couldn't start rather than blaming what it reads,
/// and a comparison's failure says where relative commands run from.
#[test]
fn an_ignored_relative_command_is_reported_as_not_starting() {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "--template=", "--quiet"]);
    fs::write(root.path().join(".gitignore"), ".venv/\n").unwrap();
    fs::create_dir_all(root.path().join(".venv/bin")).unwrap();
    let interpreter = root.path().join(".venv/bin/python");
    fs::write(&interpreter, format!("#!/bin/sh\ncat >/dev/null\nprintf '%s' '{EXTRACTION}'\n")).unwrap();
    fs::set_permissions(&interpreter, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    fs::create_dir_all(root.path().join(".projections")).unwrap();
    fs::write(
        root.path().join(".projections/venv.json"),
        serde_json::to_vec(&json!({"id":"venv","renderer":"graph","extractor":{"command":[".venv/bin/python","extract.py"]}})).unwrap(),
    )
    .unwrap();
    commit(root.path());
    let (report, _) = cli(root.path(), &["check", "-p", "venv", "--no-render", "--trust", "--json"]);
    let step = own_files_step(&report);
    let message = step["message"].as_str().unwrap();
    assert!(message.contains("the extractor's command could not start"), "{message}");
    assert!(!message.contains("reads other files"), "{message}");
    fs::write(root.path().join("file.txt"), "second").unwrap();
    commit(root.path());
    let output = run_cli(root.path(), &["compare", "HEAD~1..HEAD", "-p", "venv", "--trust"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(
        stderr.contains(".venv/bin/python runs from the definition's project in the revision that supplied the definition"),
        "{stderr}"
    );
    assert!(stderr.contains("Could not start"), "{stderr}");
}

/// The repository with projection `outputs` (repository-map) and `built` (the
/// probe) declaring `ignored/report.txt`, which Git ignores, as build output.
fn with_build_outputs() -> (Repository, String) {
    let repository = Repository::new("");
    let execution = json!({"buildOutputs": ["ignored/*.txt"], "environment": ["PROBE"]});
    fs::write(
        repository.path().join(".projections/outputs.json"),
        serde_json::to_vec(&json!({"id":"outputs","extractor":"repository-map","renderer":"file-packing",
            "execution":{"buildOutputs":["ignored/*.txt"]}}))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        repository.path().join(".projections/built.json"),
        serde_json::to_vec(&json!({"id":"built","renderer":"graph",
            "extractor":{"command":["/bin/sh","-c",format!("cat > \"$PROBE\"; printf '%s' '{EXTRACTION}'")]},
            "execution":execution}))
        .unwrap(),
    )
    .unwrap();
    let head = commit(repository.path());
    fs::create_dir_all(repository.path().join("ignored")).unwrap();
    fs::write(repository.path().join("ignored/report.txt"), "built").unwrap();
    (repository, head)
}

fn listed(document: &Value) -> Vec<&str> {
    document["extraction"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entity| entity["id"].as_str()?.strip_prefix("file:"))
        .collect()
}

#[test]
fn build_outputs_are_read_in_place_though_git_ignores_them() {
    let (repository, head) = with_build_outputs();
    let runner = repository.runner();
    // A built-in that only reads files reads the clean HEAD in place, not from Git objects.
    for revision in ["working-tree", head.as_str()] {
        let document = runner.show("outputs", revision, None).unwrap();
        assert!(
            listed(&document).contains(&"ignored/report.txt"),
            "{revision}: {:?}",
            listed(&document)
        );
        let execution = &document["provenance"]["execution"];
        assert_eq!(execution["source"], "local-in-place", "{revision}");
        assert_eq!(
            execution["buildOutputs"],
            json!([{"path": "ignored/report.txt", "sha256": sha256("built")}])
        );
    }
    // Without them, a commit of a files-only extractor still reads Git objects.
    let document = runner.show("files", &head, None).unwrap();
    assert_eq!(document["provenance"]["execution"]["source"], "local-git-objects");
    assert!(!listed(&document).contains(&"ignored/report.txt"));
    // A command extractor is told which files they are.
    let document = runner.show("built", "working-tree", None).unwrap();
    assert_eq!(repository.request()["repository"]["buildOutputs"], json!(["ignored/report.txt"]));
    assert!(
        document["provenance"]["limitations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|text| text.as_str().unwrap().contains("execution.buildOutputs (ignored/*.txt)")),
        "{}",
        document["provenance"]["limitations"]
    );
}

#[test]
fn build_outputs_written_before_the_checkout_moved_are_not_read_as_its_own() {
    let (repository, _) = with_build_outputs();
    let root = repository.path();
    let report = root.join("ignored/report.txt");
    // Written `seconds` ago, so a later write is told apart at the reflog's whole seconds.
    let written_ago = |path: &Path, seconds: u64| {
        let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(seconds);
        fs::File::open(path).unwrap().set_modified(earlier).unwrap();
    };
    // Every tracked file and the directories holding them, whose times change when an entry is added or removed.
    let tracked_written_ago = |seconds: u64| {
        for file in git(root, &["ls-files"]).lines() {
            for path in Path::new(file).ancestors().filter(|path| !path.as_os_str().is_empty()) {
                written_ago(&root.join(path), seconds);
            }
        }
        written_ago(root, seconds);
    };
    let current = || repository.runner().show("outputs", "working-tree", None).unwrap();
    let stale = |revision: &str| {
        let message = format!("{:#}", repository.runner().show("outputs", revision, None).unwrap_err());
        assert!(
            message.contains("may be another revision's: the newest, ignored/report.txt, was written before HEAD moved to other files"),
            "{message}"
        );
        assert!(message.contains("Run the step that produces them again"), "{message}");
        message
    };
    written_ago(&report, 60);
    // Edited and committed since, which records the working tree: still current.
    fs::write(root.join("file.txt"), "second").unwrap();
    commit(root);
    tracked_written_ago(30);
    current();
    // Moves that write no file leave them current: a new branch where HEAD is, and soft resets, even when a
    // file the build left at the root (which changes the root directory's time) was just created.
    fs::write(root.join("build.log"), "log").unwrap();
    git(root, &["checkout", "--quiet", "-b", "feature"]);
    current();
    fs::remove_file(root.join("build.log")).unwrap();
    git(root, &["reset", "--quiet", "--soft", "HEAD~1"]);
    current();
    git(root, &["reset", "--quiet", "--soft", "HEAD@{1}"]);
    current();
    // A hard reset that discards a change rewrites the file, though HEAD stays on its commit.
    fs::write(root.join("file.txt"), "edited").unwrap();
    tracked_written_ago(30);
    git(root, &["reset", "--quiet", "--hard"]);
    assert!(stale("working-tree").contains("(reset: moving to HEAD)"));
    // Produced again, they're the checkout's own.
    fs::write(&report, "rebuilt").unwrap();
    current();
    // Checking out a commit without a file its successor added only removes that file, though the module's own
    // ignored build output keeps its directory.
    git(root, &["checkout", "--quiet", "-b", "addition"]);
    fs::create_dir_all(root.join("probe/ignored")).unwrap();
    fs::write(root.join("probe/Probe.java"), "class Probe {}").unwrap();
    fs::write(root.join("probe/ignored/report.txt"), "module output").unwrap();
    commit(root);
    tracked_written_ago(30);
    written_ago(&report, 20);
    current();
    git(root, &["checkout", "--quiet", "feature"]);
    assert!(stale("working-tree").contains("(checkout: moving from addition to feature)"));
    // Checking out another commit replaces the tracked files but leaves the ignored output.
    fs::write(&report, "rebuilt").unwrap();
    written_ago(&report, 60);
    git(root, &["checkout", "--quiet", "--detach", "HEAD~1"]);
    for revision in ["working-tree", "HEAD"] {
        assert!(stale(revision).contains("(checkout: moving from feature to "));
    }
    // Within one second: built, then checked out, they're another revision's; checked out, then built, its own.
    fs::write(&report, "built at the detached commit").unwrap();
    git(root, &["checkout", "--quiet", "feature"]);
    stale("working-tree");
    fs::write(&report, "built at feature").unwrap();
    current();
}

fn sha256(text: &str) -> String {
    use sha2::Digest;
    format!("{:x}", sha2::Sha256::digest(text.as_bytes()))
}

#[test]
fn build_outputs_are_unavailable_where_nothing_produced_them() {
    let (repository, head) = with_build_outputs();
    fs::write(repository.path().join("file.txt"), "second").unwrap();
    commit(repository.path());
    let runner = repository.runner();
    // An older commit is read from Git objects, or run in a copy, which hold only what Git tracks.
    for id in ["outputs", "built"] {
        let error = runner.show(id, &head, None).unwrap_err();
        assert_eq!(
            projections_cli::runtime::diagnostic_code(&error),
            "BUILD_OUTPUTS_UNAVAILABLE",
            "{id}"
        );
        let message = format!("{error:#}");
        assert!(
            message.contains("Build outputs unavailable at") && message.contains("ignored/*.txt"),
            "{message}"
        );
    }
    assert!(!repository.probe_ran(), "the extractor doesn't run without them");
    // In place, a glob that matches nothing is unavailable too, not an empty projection.
    fs::remove_file(repository.path().join("ignored/report.txt")).unwrap();
    let error = runner.show("outputs", "working-tree", None).unwrap_err();
    assert_eq!(projections_cli::runtime::diagnostic_code(&error), "BUILD_OUTPUTS_UNAVAILABLE");
    assert!(format!("{error:#}").contains("no file matches ignored/*.txt"), "{error:#}");
}

#[test]
fn a_build_output_added_while_the_extractor_runs_makes_the_extraction_stale() {
    let (repository, _) = with_build_outputs();
    let added = repository.path().join("ignored/added.txt");
    fs::write(
        repository.path().join(".projections/adds.json"),
        serde_json::to_vec(&json!({"id":"adds","renderer":"graph",
            "extractor":{"command":["/bin/sh","-c",format!("printf more > '{}'; printf '%s' '{EXTRACTION}'", added.display())]},
            "execution":{"buildOutputs":["ignored/*.txt"]}}))
        .unwrap(),
    )
    .unwrap();
    let runner = repository.runner();
    // The glob matched one file when it started, and two when it finished.
    let document = runner.show("adds", "working-tree", None).unwrap();
    let execution = &document["provenance"]["execution"];
    assert_eq!(execution["fidelity"], "stale");
    assert_eq!(execution["buildOutputs"].as_array().unwrap().len(), 1);
    // Run again, it rewrites the same bytes: nothing changed.
    let document = runner.show("adds", "working-tree", None).unwrap();
    let execution = &document["provenance"]["execution"];
    assert_eq!(execution["fidelity"], "exact");
    assert_eq!(execution["buildOutputs"].as_array().unwrap().len(), 2);
}

#[test]
fn rebuilt_build_outputs_change_the_working_identity_and_the_watched_state() {
    let (repository, _) = with_build_outputs();
    // A built-in needs no trust to say whether its result is current.
    let runner = Runner::new(repository.path().into(), false);
    let default_branch = projections_cli::workspace::DefaultBranch::default();
    let observe = || {
        (
            runner.working_identity("outputs").unwrap(),
            projections_cli::workspace::state(&runner, repository.path(), &default_branch)["working-tree"].clone(),
        )
    };
    let (identity, mut state) = observe();
    assert_eq!(
        identity["buildOutputs"],
        json!([{"path": "ignored/report.txt", "sha256": sha256("built")}])
    );
    assert!(runner.working_identity("files").unwrap().get("buildOutputs").is_none());
    let mut identities = vec![identity["buildOutputs"].clone()];
    let ignored = repository.path().join("ignored");
    for change in ["rebuilt", "added", "removed"] {
        match change {
            "rebuilt" => fs::write(ignored.join("report.txt"), "rebuilt"),
            "added" => fs::write(ignored.join("other.txt"), "other"),
            _ => fs::remove_file(ignored.join("report.txt")),
        }
        .unwrap();
        let (now, now_state) = observe();
        // Git ignores them, so the tree is the same.
        assert_eq!(now["tree"], identity["tree"], "{change}");
        assert!(!identities.contains(&now["buildOutputs"]), "{change}: {}", now["buildOutputs"]);
        assert_ne!(now_state, state, "{change}");
        identities.push(now["buildOutputs"].clone());
        state = now_state;
    }
}

/// A graph extraction of `count` entities, each with `label` bytes of label.
fn graph_of(count: usize, label: usize) -> String {
    let entities: Vec<Value> = (0..count)
        .map(|index| json!({"id": format!("e{index}"), "kind": "item", "label": format!("{index:0>label$}")}))
        .collect();
    json!({"protocolVersion": 0, "schema": "graph/v0", "entities": entities, "relationships": []}).to_string()
}

/// Defines `id` in `repository`, extracting by printing the file `name` in the examined revision.
fn printing(repository: &Repository, id: &str, name: &str, execution: Value) {
    let script = format!("root=$(grep -o '\"root\":\"[^\"]*\"' | head -n 1 | cut -d '\"' -f 4); cat \"$root/{name}\"");
    fs::write(
        repository.path().join(format!(".projections/{id}.json")),
        serde_json::to_vec(&json!({"id": id, "renderer": "graph", "execution": execution,
            "extractor": {"command": ["/bin/sh", "-c", script]}}))
        .unwrap(),
    )
    .unwrap();
}

#[test]
fn an_extraction_over_its_limits_says_which_setting_to_raise_and_to_what() {
    let repository = Repository::new("");
    let small = graph_of(3, 1);
    fs::write(repository.path().join("small.json"), &small).unwrap();
    printing(&repository, "bytes", "small.json", json!({"maxOutputBytes": 100}));
    let message = format!("{:#}", repository.runner().show("bytes", "working-tree", None).unwrap_err());
    assert!(
        message.contains(&format!("wrote {} bytes", small.len()))
            && message.contains("limit of 100 bytes (100 bytes, execution.maxOutputBytes is 100)")
            && message.contains(&format!("set execution.maxOutputBytes to at least {}", small.len())),
        "{message}"
    );
    printing(&repository, "entities", "small.json", json!({"maxEntities": 2}));
    let message = format!("{:#}", repository.runner().show("entities", "working-tree", None).unwrap_err());
    assert!(
        message.contains("The extraction has 3 entities, more than its limit of 2 (execution.maxEntities is 2)")
            && message.contains("set execution.maxEntities to at least 3"),
        "{message}"
    );
    // Extractor output from a file is held to the same limits.
    let supplied = |id: &str| {
        format!(
            "{:#}",
            repository
                .runner()
                .extraction_input(&repository.path().join("small.json"), Some(id), Accepted::JUDGED)
                .unwrap_err()
        )
    };
    let message = supplied("bytes");
    assert!(message.contains("set execution.maxOutputBytes to at least"), "{message}");
    let message = supplied("entities");
    assert!(message.contains("set execution.maxEntities to at least 3"), "{message}");
    // Doctor says which came near a limit in its latest extraction.
    printing(&repository, "near", "small.json", json!({"maxEntities": 3}));
    let cache = tempfile::tempdir().unwrap();
    let runner = repository.runner().with_cache_base(cache.path());
    runner.show("near", "working-tree", None).unwrap();
    let report = projections_cli::doctor::doctor(&runner, &["near".to_owned()]);
    let item = report["projections"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["title"] == "Extraction size")
        .cloned()
        .unwrap_or_else(|| panic!("{report}"));
    assert_eq!(item["status"], "warn");
    assert!(
        item["message"]
            .as_str()
            .unwrap()
            .starts_with("its latest extraction held 3 entities, 100% of its limit of 3 (execution.maxEntities raises it"),
        "{item}"
    );
    // Over the ceiling, no setting helps.
    printing(&repository, "ceiling", "small.json", json!({"maxEntities": 250_001}));
    let message = format!("{:#}", repository.runner().show("ceiling", "working-tree", None).unwrap_err());
    assert!(
        message.contains("execution.maxEntities must be a positive safe integer <= 250000"),
        "{message}"
    );
}

#[test]
fn more_than_ten_thousand_entities_extract_by_default() {
    let repository = Repository::new("");
    fs::write(repository.path().join("many.json"), graph_of(12_000, 1)).unwrap();
    printing(&repository, "many", "many.json", json!({}));
    let document = repository.runner().show("many", "working-tree", None).unwrap();
    assert_eq!(document["extraction"]["entities"].as_array().unwrap().len(), 12_000);
}

#[test]
fn a_long_stderr_never_fails_an_extraction_and_all_of_it_is_logged() {
    let repository = Repository::new("");
    let cache = tempfile::tempdir().unwrap();
    fs::write(repository.path().join("small.json"), graph_of(1, 1)).unwrap();
    // 2.4 MB of tool chatter, over the 1 MiB kept, then the extraction.
    let chatter = "i=0; while [ $i -lt 40000 ]; do echo \"line $i of a chatty tool's build output, which goes on\" >&2; i=$((i+1)); done";
    fs::write(
        repository.path().join(".projections/chatty.json"),
        serde_json::to_vec(&json!({"id": "chatty", "renderer": "graph",
            "extractor": {"command": ["/bin/sh", "-c", format!("{chatter}; cat small.json")]}}))
        .unwrap(),
    )
    .unwrap();
    let runner = repository.runner().with_cache_base(cache.path());
    runner.show("chatty", "working-tree", None).unwrap();
    // One that fails says why at the end, and where the rest is.
    fs::write(
        repository.path().join(".projections/failing.json"),
        serde_json::to_vec(&json!({"id": "failing", "renderer": "graph",
            "extractor": {"command": ["/bin/sh", "-c", format!("{chatter}; echo 'error: the real problem' >&2; exit 3")]}}))
        .unwrap(),
    )
    .unwrap();
    let error = runner.show("failing", "working-tree", None).unwrap_err();
    // What the terminal shows: where all of it is, and how it ended.
    let shown = format!("{error:#}");
    assert!(
        shown.contains("[earlier output omitted; all of it is in ") && shown.ends_with("error: the real problem\n"),
        "{shown}"
    );
    assert!(shown.len() < 8 * 1024, "{}", shown.len());
    let failure = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<projections_cli::runtime::ProcessFailure>())
        .unwrap();
    let stderr = failure.stderr();
    assert!(stderr.len() <= 1024 * 1024 + 1024, "{}", stderr.len());
    assert!(stderr.ends_with("error: the real problem\n"), "{}", &stderr[stderr.len() - 200..]);
    let first = stderr.lines().next().unwrap();
    let log = first
        .strip_prefix("[earlier output omitted; all of it is in ")
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or_else(|| panic!("{first}"));
    let logged = fs::read_to_string(log).unwrap();
    assert!(logged.starts_with("line 0 of a chatty tool's build output"), "{}", &logged[..100]);
    assert!(logged.ends_with("line 39999 of a chatty tool's build output, which goes on\nerror: the real problem\n"));
    assert!(Path::new(log).starts_with(cache.path().join("logs")));
}

/// The most memory any child process of this one has used, in bytes.
fn children_peak_memory() -> u64 {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_CHILDREN, &mut usage) }, 0);
    // Kilobytes on Linux, bytes on macOS.
    let peak = usage.ru_maxrss as u64;
    if cfg!(target_os = "macos") { peak } else { peak * 1024 }
}

#[test]
fn a_large_extraction_within_the_default_limits_compares_in_bounded_memory() {
    let repository = Repository::new("");
    let root = repository.path();
    // 50,000 entities, the default limit, in about 9 MiB: over the old limits on both counts.
    printing(&repository, "large", "large.json", json!({}));
    fs::write(root.join("large.json"), graph_of(50_000, 150)).unwrap();
    assert!(fs::metadata(root.join("large.json")).unwrap().len() > 8 * 1024 * 1024);
    let before = commit(root);
    fs::write(root.join("large.json"), graph_of(49_500, 150)).unwrap();
    let after = commit(root);
    let output = Command::new(env!("CARGO_BIN_EXE_projections"))
        .args(["compare", &format!("{before}..{after}"), "-p", "large", "--trust", "--json"])
        .current_dir(root)
        .env("PROJECTIONS_CACHE_DIR", root.join(".git/test-cache"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let comparison: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(comparison["before"]["extraction"]["entities"].as_array().unwrap().len(), 50_000);
    assert_eq!(comparison["comparison"]["changes"].as_array().unwrap().len(), 500);
    // A few times the documents' size, not gigabytes.
    let peak = children_peak_memory();
    assert!(peak < 1536 * 1024 * 1024, "the CLI peaked at {} MiB", peak / (1024 * 1024));
}

#[test]
fn a_sweep_builds_into_projections_go_cache_and_keeps_it_within_its_budget() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    git(root, &["init", "--template=", "--quiet"]);
    let user = tempfile::tempdir().unwrap();
    let user_cache = user.path().join("go-build");
    let log = user.path().join("seen.log");
    // Like `go build`: before adding a 400-byte entry, it notes how many entries the cache has.
    let script = format!(
        "mkdir -p \"$GOCACHE/ab\" && find \"$GOCACHE\" -mindepth 2 -type f | wc -l >> '{}' && head -c 400 /dev/zero > \"$GOCACHE/ab/$(date +%s)-$$-d\" && printf '%s' '{EXTRACTION}'",
        log.display()
    );
    fs::create_dir_all(root.join(".projections")).unwrap();
    fs::write(
        root.join(".projections/go.json"),
        serde_json::to_vec(&json!({"id":"go","renderer":"graph","execution":{"environment":["GOCACHE"]},
            "extractor":{"command":["/bin/sh","-c",script]}}))
        .unwrap(),
    )
    .unwrap();
    for number in 0..6 {
        fs::write(root.join("file.txt"), number.to_string()).unwrap();
        commit(root);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_projections"))
        .args([
            "explore",
            "--sweep",
            "--json",
            "--trust",
            "--last",
            "5",
            "--concurrency",
            "1",
            "-p",
            "go",
        ])
        .current_dir(root)
        .env("PROJECTIONS_CACHE_DIR", root.join(".git/test-cache"))
        .env("PROJECTIONS_GO_CACHE_BYTES", "1000")
        .env("GOCACHE", &user_cache)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let seen: Vec<usize> = fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|line| line.trim().parse().unwrap())
        .collect();
    assert_eq!(seen.len(), 6, "every revision is extracted: {seen:?}");
    // Over its 1000-byte budget (three entries) it's trimmed to 750 (one entry) before the next revision.
    assert_eq!(seen, [0, 1, 2, 1, 2, 1]);
    assert!(!user_cache.exists(), "the user's own cache is never touched");
    let cache = root.join(".git/test-cache/toolchains/go-build/ab");
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 2);

    // Pruning trims it to its budget too.
    let prune = |budget: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_projections"))
            .args(["cache", "prune", "--json"])
            .current_dir(root)
            .env("PROJECTIONS_CACHE_DIR", root.join(".git/test-cache"))
            .env("PROJECTIONS_GO_CACHE_BYTES", budget)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let pruned = prune("1000");
    assert_eq!(pruned["format"], "projections.cache-prune");
    assert_eq!(pruned["caches"][0]["id"], "go");
    assert_eq!(
        (pruned["caches"][0]["before"].as_u64(), pruned["caches"][0]["removed"].as_u64()),
        (Some(800), Some(0))
    );
    let pruned = prune("500");
    assert_eq!(pruned["caches"][0]["after"], 0);
    assert_eq!(pruned["caches"][0]["removed"], 2);
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
}

/// A sweep over `revisions` revisions of a repository whose extractor acts as `go` does with a module cache: each
/// revision (the commit its request names) downloads its own version of a module into `$GOMODCACHE`, read-only, and
/// builds in its temporary directory. Returns, per revision, the module cache, the temporary directory, the toolchain
/// caches the runner listed and how many module versions the cache held before it downloaded.
fn module_sweep(root: &Path, revisions: usize, environment: &[(&str, &Path)], grants: &[&str]) -> Vec<Vec<String>> {
    git(root, &["init", "--template=", "--quiet"]);
    let log = root.join(".git/seen.log");
    let script = format!(
        "v=$(tr -d '\\n' | sed -n 's/.*\"commit\":\"\\([0-9a-f]*\\)\".*/\\1/p') && n=$(find \"$GOMODCACHE\" -mindepth 2 -maxdepth 2 -name '*@*' | wc -l | tr -d ' ') && \
         echo \"$GOMODCACHE $TMPDIR ${{PROJECTIONS_TOOLCHAIN_CACHES:-none}} $n\" >> '{}' && \
         d=\"$GOMODCACHE/example.test/heavy@v0.0.0-$v\" && {{ [ -d \"$d\" ] || {{ mkdir -p \"$d\" && head -c 400 /dev/zero > \"$d/heavy.go\" && chmod -R a-w \"$d\"; }}; }} && \
         head -c 4096 /dev/zero > \"$TMPDIR/go-build-work\" && printf '%s' '{EXTRACTION}'",
        log.display()
    );
    fs::create_dir_all(root.join(".projections")).unwrap();
    fs::write(
        root.join(".projections/go.json"),
        serde_json::to_vec(&json!({"id":"go","renderer":"graph","execution":{"environment":grants},
            "extractor":{"command":["/bin/sh","-c",script]}}))
        .unwrap(),
    )
    .unwrap();
    for number in 0..revisions {
        fs::write(root.join("file.txt"), number.to_string()).unwrap();
        commit(root);
    }
    let last = (revisions - 1).to_string();
    let mut command = Command::new(env!("CARGO_BIN_EXE_projections"));
    command
        .args([
            "explore",
            "--sweep",
            "--json",
            "--trust",
            "--last",
            &last,
            "--concurrency",
            "1",
            "-p",
            "go",
        ])
        .current_dir(root)
        .env("PROJECTIONS_CACHE_DIR", root.join(".git/test-cache"))
        .env("PROJECTIONS_GO_MODULES_BYTES", "1000")
        .env_remove("GOMODCACHE");
    for (name, value) in environment {
        command.env(name, value);
    }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|line| line.split(' ').map(str::to_owned).collect())
        .collect()
}

/// Makes the read-only module versions a test left writable, so its temporary directory can be removed.
fn writable(path: &Path) {
    Command::new("chmod").arg("-R").arg("u+w").arg(path).status().unwrap();
}

#[test]
fn a_sweep_shares_one_module_cache_across_its_cells_and_keeps_it_within_its_budget() {
    let root = tempfile::tempdir().unwrap();
    let seen = module_sweep(root.path(), 6, &[], &["GOMODCACHE"]);
    assert_eq!(seen.len(), 6, "every revision is extracted: {seen:?}");
    let cache = root.path().join(".git/test-cache/toolchains/go-modules");
    // One module cache for every cell, Projections' own, which the runner lists.
    assert!(
        seen.iter()
            .all(|cell| cell[0] == cache.to_string_lossy() && cell[2] == "GOCACHE,GOMODCACHE"),
        "{seen:?}"
    );
    // Each cell builds in its own temporary directory, removed as it ends.
    let scratch: std::collections::BTreeSet<&String> = seen.iter().map(|cell| &cell[1]).collect();
    assert_eq!(scratch.len(), 6);
    assert!(scratch.iter().all(|directory| !Path::new(directory).exists()), "{scratch:?}");
    // Over its 1000-byte budget (three versions) it's trimmed to 750 (one version) before the next revision,
    // read-only as Go leaves them.
    let counts: Vec<&str> = seen.iter().map(|cell| cell[3].as_str()).collect();
    assert_eq!(counts, ["0", "1", "2", "1", "2", "1"]);
    assert_eq!(fs::read_dir(cache.join("example.test")).unwrap().count(), 2);
    writable(root.path());
}

#[test]
fn a_module_cache_the_user_set_and_granted_is_used_as_it_is_and_never_trimmed() {
    let root = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let modules = user.path().join("mod");
    let seen = module_sweep(root.path(), 4, &[("GOMODCACHE", &modules)], &["GOMODCACHE"]);
    assert!(
        seen.iter().all(|cell| cell[0] == modules.to_string_lossy() && cell[2] == "GOCACHE"),
        "{seen:?}"
    );
    assert_eq!(
        fs::read_dir(modules.join("example.test")).unwrap().count(),
        4,
        "over its budget, but the user's"
    );
    assert!(!root.path().join(".git/test-cache/toolchains/go-modules/example.test").exists());
    writable(user.path());
    writable(root.path());
}

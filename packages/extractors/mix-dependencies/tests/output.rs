//! mix-dependencies' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged. Regenerate with
//! `PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-mix-dependencies --test output`.

use projections_extractor_mix_dependencies::collect;
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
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

/// Pins what collecting `root` with `inputs` writes: the extraction as `<name>.json` (or the failure as `<name>.txt`),
/// and its diagnostics as `<name>.diagnostics.txt` when it has any.
fn check(name: &str, root: &Path, inputs: Value) {
    let goldens = fixtures().join("goldens");
    fs::create_dir_all(&goldens).unwrap();
    let files: Vec<String> = repository_files(root)
        .unwrap()
        .into_iter()
        .filter(|file| !file.starts_with("goldens/"))
        .collect();
    let definition = json!({"id": "mix", "extractor": "mix-dependencies", "inputs": inputs});
    let cx = testing::context(root, definition).with_files(files);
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

/// A project's `mix.exs` whose `deps` function returns `deps`.
fn manifest(app: &str, deps: &str) -> String {
    format!(
        "defmodule App.MixProject do\n  use Mix.Project\n\n  @version \"1.2.0\"\n\n  def project do\n    [app: :{app}, version: \"0.1.0\", deps: deps()]\n  end\n\n  defp deps do\n    {deps}\n  end\nend\n"
    )
}

const LOCKFILE: &str = "%{\n  \"bcrypt_elixir\": {:hex, :bcrypt_elixir, \"3.3.0\", \"a\", [:mix], [{:comeonin, \"~> 5.3\", [hex: :comeonin, repo: \"hexpm\", optional: false]}, {:elixir_make, \"~> 0.6\", [hex: :elixir_make, repo: \"hexpm\", optional: false]}], \"hexpm\", \"b\"},\n  \"comeonin\": {:hex, :comeonin, \"5.5.0\", \"c\", [:mix], [], \"hexpm\", \"d\"},\n  \"elixir_make\": {:hex, :elixir_make, \"0.9.0\", \"e\", [:mix], [{:castore, \"~> 1.0\", [hex: :castore, repo: \"hexpm\", optional: true]}], \"hexpm\", \"f\"},\n  \"acme_auth\": {:hex, :auth, \"2.1.0\", \"g\", [:mix, :rebar3], [{:jose, \"~> 1.11\", [hex: :jose, repo: \"hexpm\", optional: false]}], \"hexpm:acme\", \"h\"},\n  \"icons\": {:git, \"https://github.com/acme/icons.git\", \"0435d4ca\", [tag: \"v2.1.0\", sparse: \"optimized\"]},\n  \"vendored\": {:hg, \"https://example.com/vendored\", \"abc\", []},\n  \"stale\": {:hex, :stale, \"0.1.0\", \"i\", [:make], [], \"hexpm\", \"j\"},\n}\n";

#[test]
fn the_phoenix_application_s_revisions_and_the_umbrella() {
    let root = fixtures();
    check("phoenix-v1", &root, json!({"root": "phoenix-app/v1"}));
    check("phoenix-v2", &root, json!({"root": "phoenix-app/v2"}));
    check("umbrella", &root, json!({"root": "umbrella"}));
    check("absent", &root, json!({"root": "phoenix-app/v3"}));
}

#[test]
fn every_kind_of_locked_package() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "mix.exs",
        &manifest(
            "app",
            "[\n      {:bcrypt_elixir, \"~> 3.0\"},\n      {:acme_auth, \"~> 2.0\", hex: :auth, organization: \"acme\"},\n      {:icons, github: \"acme/icons\", tag: \"v2.1.0\", only: [:dev, :test]},\n      {:vendored, hg: \"https://example.com/vendored\", optional: true},\n      {:missing, \"~> 1.0\", only: :test},\n      {:phoenix, @version}\n    ]",
        ),
    );
    write(root, "mix.lock", LOCKFILE);
    check("locked", root, json!({}));
}

#[test]
fn stale_and_unreferenced_entries() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "mix.exs",
        &manifest("app", "[{:bcrypt_elixir, \"~> 3.0\"}, {:shared, path: \"../shared\"}]"),
    );
    write(root, "mix.lock", LOCKFILE);
    check("path-outside", root, json!({}));
    write(
        root,
        "mix.exs",
        &manifest("app", "[{:bcrypt_elixir, \"~> 3.0\"}, {:stale, path: \"vendor/stale\"}]"),
    );
    write(root, "vendor/stale/mix.exs", &manifest("stale", "[]"));
    check("path-wins", root, json!({}));
    let lock_only = tempfile::tempdir().unwrap();
    write(lock_only.path(), "deps/mix.lock", LOCKFILE);
    check("lockfile-alone", lock_only.path(), json!({"root": "deps"}));
}

#[test]
fn deps_reading_can_t_follow() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "mix.exs", &manifest("app", "base() ++ [{:jason, \"~> 1.4\"}]"));
    write(root, "mix.lock", LOCKFILE);
    check("computed-deps", root, json!({}));
    write(root, "mix.exs", "defmodule App.MixProject do\n  use Mix.Project\nend\n");
    check("no-project", root, json!({}));
}

#[test]
fn umbrellas() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "services/mix.exs",
        "defmodule Services.MixProject do\n  def project do\n    [apps_path: \"apps/\", version: \"1.0.0\", deps: deps()]\n  end\n\n  defp deps, do: [{:credo, \"~> 1.7\", only: [:dev], runtime: false}]\nend\n",
    );
    write(root, "services/mix.lock", LOCKFILE);
    write(
        root,
        "services/apps/core/mix.exs",
        &manifest("core", "[{:bcrypt_elixir, \"~> 3.0\"}]"),
    );
    write(
        root,
        "services/apps/web/mix.exs",
        &manifest("web", "[{:core, in_umbrella: true}, {:icons, github: \"acme/icons\"}]"),
    );
    write(root, "services/apps/jobs/mix.exs", &manifest("jobs", "extra() ++ []"));
    write(root, "services/apps/nested/deeper/mix.exs", &manifest("deeper", "[]"));
    write(root, "services/apps/unnamed/mix.exs", "defmodule Unnamed do\nend\n");
    check("umbrella-apps", root, json!({"root": "services"}));
    write(
        root,
        "services/mix.exs",
        "defmodule Services.MixProject do\n  def project do\n    [apps_path: \"apps\", deps: []]\n  end\nend\n",
    );
    check("umbrella-root-empty", root, json!({"root": "services"}));
}

#[test]
fn lockfiles_mix_can_t_have_written() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "mix.exs", &manifest("app", "[]"));
    for (name, lockfile) in [
        ("not-a-map", "[]\n"),
        ("unclosed", "%{\n  \"jason\": {:hex, :jason, \"1.4.4\"\n"),
        ("not-a-tuple", "%{\n  \"jason\": [:hex]\n}\n"),
        ("no-scm", "%{\n  \"jason\": {\"hex\"}\n}\n"),
        ("no-version", "%{\n  \"jason\": {:hex, :jason}\n}\n"),
    ] {
        write(root, "mix.lock", lockfile);
        check(name, root, json!({}));
    }
}

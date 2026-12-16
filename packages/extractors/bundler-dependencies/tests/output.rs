//! bundler-dependencies' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged. Regenerate with
//! `PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-bundler-dependencies --test output`.

use projections_extractor_bundler_dependencies::collect;
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Copies `from` to `to`, each `*.fixture` file under its real name.
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &to.join(&name));
        } else {
            fs::copy(entry.path(), to.join(name.strip_suffix(".fixture").unwrap_or(&name))).unwrap();
        }
    }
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
    let files = repository_files(root).unwrap();
    let definition = json!({"id": "gems", "extractor": "bundler-dependencies", "inputs": inputs});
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

/// A gem library's `gems.locked`: its own gemspec as a `PATH` gem, and a gem nothing declared reaches.
const LIBRARY: &str = "PATH\n  remote: .\n  specs:\n    ledger (2.0.0)\n      bigdecimal (~> 3.1)\n\nGEM\n  remote: https://rubygems.org/\n  specs:\n    bigdecimal (3.1.8)\n    minitest (5.24.0)\n    stray (1.0.0)\n\nPLATFORMS\n  ruby\n\nDEPENDENCIES\n  ledger!\n  minitest (~> 5.0)\n\nBUNDLED WITH\n   2.5.18\n";

/// Every kind of source and option: Git with a tag, a ref and a glob, a plugin source, `PATH` gems inside and outside
/// the repository, a gem locked for two platforms with different dependencies, two versions of one name, checksums, and
/// a dependency on Bundler itself.
const SOURCES: &str = r"GIT
  remote: https://github.com/acme/widgets.git
  revision: 1111111111111111111111111111111111111111
  tag: v2.0.0
  glob: gems/*/*.gemspec
  specs:
    widgets (2.0.0)
      bundler (>= 2)

GIT
  remote: https://github.com/acme/gadgets.git
  revision: 2222222222222222222222222222222222222222
  ref: 2222222
  submodules: true
  specs:
    gadgets (0.3.0)

PLUGIN SOURCE
  remote: https://packages.example.com/
  type: artifactory
  specs:
    vault (1.2.0)

PATH
  remote: ../../engines/billing
  specs:
    billing (0.1.0)
      money (~> 6.19)

PATH
  remote: ../../../outside
  specs:
    outside (0.0.1)

GEM
  remote: https://rubygems.org/
  remote: https://gems.example.com/
  specs:
    ffi (1.17.0)
    ffi (1.17.0-arm64-darwin)
    money (6.19.0)
    nokogiri (1.16.7-arm64-darwin)
      racc (~> 1.4)
    nokogiri (1.16.7-x86_64-linux)
      mini_portile2 (~> 2.8.2)
      racc (~> 1.4)
    racc (1.8.1)
    racc (1.7.3)
    mini_portile2 (2.8.7)

PLATFORMS
  arm64-darwin
  x86_64-linux

DEPENDENCIES
  billing!
  ffi
  gadgets!
  nokogiri (>= 1.16, < 2)
  outside!
  vault!
  widgets!
  windows-only (~> 1.0)

CHECKSUMS
  ffi (1.17.0) sha256=abc

RUBY VERSION
   ruby 3.3.4p94

BUNDLED WITH
   2.5.18
";

#[test]
fn the_rails_application_s_two_revisions() {
    let directory = tempfile::tempdir().unwrap();
    copy(&fixtures().join("rails-app"), &directory.path().join("rails-app"));
    check("rails-v1", directory.path(), json!({"lockfile": "rails-app/v1/Gemfile.lock"}));
    check("rails-v2", directory.path(), json!({"lockfile": "rails-app/v2/Gemfile.lock"}));
}

#[test]
fn a_gem_library_s_gems_locked() {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "gems.locked", LIBRARY);
    check("gems-locked", directory.path(), json!({}));
}

#[test]
fn every_source_and_option() {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "apps/web/Gemfile.lock", SOURCES);
    check("sources", directory.path(), json!({"lockfile": "apps/web/Gemfile.lock"}));
}

#[test]
fn an_appraisal_gemfile_s_lockfile() {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "gemfiles/rails_7.gemfile.lock", LIBRARY);
    check("appraisal", directory.path(), json!({"lockfile": "gemfiles/rails_7.gemfile.lock"}));
}

#[test]
fn revisions_without_a_lockfile() {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "Gemfile", "source \"https://rubygems.org\"\n");
    check("absent", directory.path(), json!({}));
    check("absent-named", directory.path(), json!({"lockfile": "apps/web/Gemfile.lock"}));
}

#[test]
fn lockfiles_bundler_can_t_have_written() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "conflict/Gemfile.lock",
        "GEM\n  remote: https://rubygems.org/\n  specs:\n<<<<<<< HEAD\n    rack (3.1.7)\n",
    );
    write(
        root,
        "indent/Gemfile.lock",
        "GEM\n  remote: https://rubygems.org/\n  specs:\n     rack (3.1.7)\n",
    );
    write(
        root,
        "unversioned/Gemfile.lock",
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    rack\n",
    );
    write(root, "orphan/Gemfile.lock", "  rack (3.1.7)\n");
    for name in ["conflict", "indent", "unversioned", "orphan"] {
        check(name, root, json!({"lockfile": format!("{name}/Gemfile.lock")}));
    }
}

#[test]
fn gemspecs_without_a_lockfile() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "ledger.gemspec",
        "require_relative \"lib/ledger/version\"\n\nGem::Specification.new do |s|\n  s.name = \"ledger\"\n  s.version = Ledger::VERSION\n  s.required_ruby_version = Gem::Requirement.new(\">= 3.2.0\", \"< 4\")\n  s.add_dependency \"bigdecimal\", \"~> 3.1\"\n  s.add_dependency \"logger\"\n  s.add_runtime_dependency(\"rack\",\n    \">= 3\")\n  s.add_development_dependency \"minitest\", \">= 5.0\", \"< 6\"\n  s.add_dependency \"json\", JSON_REQUIREMENT\n  s.add_dependency %q<bigdecimal>, ['>= 3']\n  s.license = LICENSE\nend\n",
    );
    write(root, "Gemfile", "source \"https://rubygems.org\"\ngemspec\n");
    check("gemspec", root, json!({}));
    write(
        root,
        "examples/ext/ext.gemspec",
        "Gem::Specification.new do |s|\n  s.name = 'ext'\n  s.version = \"0.2.0\".freeze\n  s.add_dependency %q<rack>, [\">= 3\"]\nend\n",
    );
    check("gemspec-named", root, json!({"gemspec": "examples/ext/ext.gemspec"}));
    write(root, "other.gemspec", "Gem::Specification.new do |s|\nend\n");
    check("gemspecs-several", root, json!({}));
    // Once the gem tracks its lockfile, the lockfile is read.
    write(root, "examples/ext/Gemfile.lock", LIBRARY);
    check("gemspec-locked", root, json!({"gemspec": "examples/ext/ext.gemspec"}));
}

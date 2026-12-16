//! The typed facts of a project's NuGet assets (`project.assets.json`): its name, and each target framework with the
//! packages and project references it resolves, as the restore resolved them.

use crate::constants::{ALIASED_VERSION, ASSETS_VERSIONS, PROJECT_TYPE};
use anyhow::{Context as _, Result, ensure};
use projections_extractor_sdk::{array, object, text};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// One project's assets.
pub struct Project {
    /// The project file's path, relative to the project Projections examines: what identifies it, since several
    /// projects can share a name (the same `AssemblyName` or file name in different directories).
    pub path: String,
    /// The project file its project references are relative to: its path, unless several imported assets files
    /// are that project's, which are then identified by theirs.
    pub file: String,
    /// Where the assets came from, for errors: the assets file read, or the project restored.
    pub source: String,
    /// The assets file, as NuGet wrote it.
    pub assets: Value,
}

/// A target framework (with a runtime identifier, when it has one) of a project, and what it resolves.
pub struct Target {
    /// The target's key: `net8.0`, or `net8.0/linux-x64` for a runtime identifier.
    pub name: String,
    /// The project framework it is of: its key before the runtime identifier, an alias in assets version 4.
    pub alias: String,
    /// The framework's normalized name: `framework` in assets version 4, else the alias.
    pub framework: String,
    /// The packages and project references it resolves, in the assets' order.
    pub libraries: Vec<Library>,
    /// The names of the packages the project framework references directly, as written.
    pub direct: Vec<String>,
    /// The names its dependency group lists (`Domain` for `Domain >= 1.0.0`), as written: its direct package and
    /// project references.
    pub declared: Vec<String>,
}

/// A package or project reference a target resolves.
pub struct Library {
    /// Its NuGet ID as written; IDs are case-insensitive.
    pub name: String,
    /// The version the restore resolved.
    pub version: String,
    /// Its type: `package` or `project`.
    pub kind: String,
    /// The names of the libraries it depends on in the target, as written.
    pub dependencies: Vec<String>,
    /// The file a project reference names, relative to the referencing project: its `msbuildProject`, else its
    /// `path`.
    pub reference: Option<String>,
}

impl Library {
    /// Whether it is a project reference.
    pub fn is_project(&self) -> bool {
        self.kind == PROJECT_TYPE
    }
}

impl Target {
    /// The library it resolves named `name`, compared as NuGet does, case-insensitively.
    pub fn library(&self, name: &str) -> Option<&Library> {
        self.libraries.iter().find(|library| library.name.eq_ignore_ascii_case(name))
    }
}

impl Project {
    /// Checks its assets are a successful restore's in a version this reads, and returns its name
    /// (`project.restore.projectName`).
    pub fn name(&self) -> Result<&str> {
        let assets = &self.assets;
        ensure!(
            ASSETS_VERSIONS.iter().any(|version| assets["version"] == *version),
            "Unsupported NuGet assets version {}; expected version 3 or 4",
            assets["version"]
        );
        for log in array(assets.get("logs").unwrap_or(&json!([])), "assets.logs")? {
            ensure!(
                object(log, "restore log")?.get("level") != Some(&json!("Error")),
                "NuGet assets contain restore errors: {}",
                self.source
            );
        }
        object(&assets["project"], "assets.project")?;
        object(&assets["project"]["restore"], "assets.project.restore")?;
        text(&assets["project"]["restore"]["projectName"], "restore.projectName")
    }

    /// Its targets, in the assets' order, each with what it resolves. Every dependency a target's libraries or its
    /// project framework name must be one it resolves.
    pub fn targets(&self) -> Result<Vec<Target>> {
        let model = &self.assets;
        let frameworks = object(&model["project"]["frameworks"], "project.frameworks")?;
        let libraries = object(&model["libraries"], "assets.libraries")?;
        let mut targets = vec![];
        for (target, resolved) in object(&model["targets"], "assets.targets")? {
            let tfm = target.split('/').next().unwrap_or_default();
            let framework = frameworks
                .get(tfm)
                .or_else(|| frameworks.values().find(|f| f["targetAlias"] == tfm))
                .with_context(|| format!("NuGet target {target} has no project framework"))?;
            object(framework, "framework")?;
            let framework_name = if model["version"] == ALIASED_VERSION {
                text(&framework["framework"], "NuGet v4 framework.framework")?
            } else {
                tfm
            };
            let resolved = object(resolved, &format!("target {target}"))?;
            let mut names = BTreeSet::new();
            let mut resolutions = vec![];
            for (identity, info) in resolved {
                let (name, version) = identity
                    .rsplit_once('/')
                    .filter(|(n, _)| !n.is_empty())
                    .with_context(|| format!("Invalid NuGet resolved identity {identity}"))?;
                let lib = libraries.get(identity).with_context(|| format!("Missing libraries.{identity}"))?;
                object(info, "target library")?;
                object(lib, "library")?;
                let kind = text(info.get("type").unwrap_or(&lib["type"]), "library.type")?;
                ensure!(names.insert(name.to_lowercase()), "Ambiguous NuGet resolution for {name}");
                let reference = lib["msbuildProject"].as_str().or_else(|| lib["path"].as_str());
                resolutions.push((
                    info,
                    Library {
                        name: name.to_owned(),
                        version: version.to_owned(),
                        kind: kind.to_owned(),
                        dependencies: vec![],
                        reference: reference.map(str::to_owned),
                    },
                ));
            }
            for (info, library) in &mut resolutions {
                for dependency in object(info.get("dependencies").unwrap_or(&json!({})), "library.dependencies")?.keys() {
                    ensure!(
                        names.contains(&dependency.to_lowercase()),
                        "Unresolved NuGet dependency {dependency} in {target}"
                    );
                    library.dependencies.push(dependency.clone());
                }
            }
            let mut direct = vec![];
            for dependency in object(framework.get("dependencies").unwrap_or(&json!({})), "framework.dependencies")?.keys() {
                ensure!(
                    names.contains(&dependency.to_lowercase()),
                    "Unresolved direct NuGet dependency {dependency}"
                );
                direct.push(dependency.clone());
            }
            let empty = json!([]);
            let group = model["projectFileDependencyGroups"].get(tfm).unwrap_or(&empty);
            let declared = array(group, "projectFileDependencyGroups")?
                .iter()
                .filter_map(|entry| Some(entry.as_str()?.split_whitespace().next()?.to_owned()))
                .collect();
            targets.push(Target {
                name: target.clone(),
                alias: tfm.to_owned(),
                framework: framework_name.to_owned(),
                libraries: resolutions.into_iter().map(|(_, library)| library).collect(),
                direct,
                declared,
            });
        }
        Ok(targets)
    }
}

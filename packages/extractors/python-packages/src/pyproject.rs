//! Projects and what they declare, read from `pyproject.toml`: PEP 621
//! `[project]`, PEP 735 `[dependency-groups]`, Poetry's `[tool.poetry]`, PDM's
//! and uv's development dependencies, and uv workspace members.

use crate::model::{DEPENDENCIES, DEV, Declaration, Dependency, OPTIONAL};
use crate::requirement::{self, normalize};
use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// A parsed `pyproject.toml`.
pub struct Manifest {
    /// Its repository path.
    pub path: String,
    /// The whole document, for what a team records beyond the standard tables (`[tool.<team>]`, say).
    pub document: Value,
}

impl Manifest {
    /// The name as written: `[project] name`, else `[tool.poetry] name`.
    pub fn name(&self) -> Option<&str> {
        self.document["project"]["name"]
            .as_str()
            .or_else(|| self.document["tool"]["poetry"]["name"].as_str())
    }

    pub fn version(&self) -> Option<&str> {
        self.document["project"]["version"]
            .as_str()
            .or_else(|| self.document["tool"]["poetry"]["version"].as_str())
    }

    /// The Python versions the project supports: `[project] requires-python`, else the `python` constraint of Poetry's
    /// `[tool.poetry.dependencies]`.
    pub fn requires_python(&self) -> Result<Option<String>> {
        if let Some(value) = self.document["project"].get("requires-python") {
            let text = value
                .as_str()
                .with_context(|| format!("{}: project.requires-python must be a string", self.path))?;
            return Ok(Some(text.to_owned()));
        }
        let Some(value) = self.document["tool"]["poetry"]["dependencies"].get("python") else {
            return Ok(None);
        };
        // Poetry's schema allows only a constraint string here, not a dependency table.
        let text = value
            .as_str()
            .filter(|text| !text.is_empty())
            .with_context(|| format!("{}: tool.poetry.dependencies.python must be a version constraint", self.path))?;
        Ok(Some(text.to_owned()))
    }

    /// The `[build-system]` table (PEP 518), when the manifest has one.
    fn build_system(&self) -> Result<Option<&serde_json::Map<String, Value>>> {
        match self.document.get("build-system") {
            Some(value) => Ok(Some(self.table(value, "build-system")?)),
            None => Ok(None),
        }
    }

    /// The PEP 517 build backend, `[build-system] build-backend`.
    pub fn build_backend(&self) -> Result<Option<String>> {
        let Some(value) = self.build_system()?.and_then(|table| table.get("build-backend")) else {
            return Ok(None);
        };
        let text = value
            .as_str()
            .with_context(|| format!("{}: build-system.build-backend must be a string", self.path))?;
        Ok(Some(text.to_owned()))
    }

    /// What building the project needs installed, `[build-system] requires` (PEP 518), which the table must have: each
    /// requirement as written, sorted, since their order means nothing; `None` without a `[build-system]` table.
    pub fn build_requires(&self) -> Result<Option<Vec<String>>> {
        let Some(table) = self.build_system()? else {
            return Ok(None);
        };
        let label = "build-system.requires";
        let mut requires = table
            .get("requires")
            .with_context(|| format!("{}: {label} is required in a build-system table", self.path))?
            .as_array()
            .with_context(|| format!("{}: {label} must be an array", self.path))?
            .iter()
            .map(|item| {
                item.as_str()
                    .map(|text| text.trim().to_owned())
                    .with_context(|| format!("{}: {label} items must be strings", self.path))
            })
            .collect::<Result<Vec<_>>>()?;
        requires.sort();
        requires.dedup();
        Ok(Some(requires))
    }

    /// uv workspace `members` and `exclude` globs, when the manifest is a uv workspace root.
    pub fn workspace(&self) -> Option<(Vec<String>, Vec<String>)> {
        let workspace = self.document["tool"]["uv"].get("workspace")?;
        let strings = |key: &str| -> Vec<String> {
            workspace[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        Some((strings("members"), strings("exclude")))
    }

    fn evidence(&self) -> Value {
        json!([{"kind":"manifest","source":self.path}])
    }

    /// Every dependency the manifest declares: the project's dependencies and
    /// extras (PEP 621, else Poetry's), and its dependency groups (PEP 735,
    /// Poetry's groups, PDM's and uv's development dependencies).
    pub fn declarations(&self) -> Result<Vec<Declaration>> {
        let mut declarations = vec![];
        let project = &self.document["project"];
        let poetry = &self.document["tool"]["poetry"];
        let declare = |declarations: &mut Vec<Declaration>, kind, group: Option<&str>, dependency| {
            declarations.push(Declaration {
                kind,
                group: group.map(str::to_owned),
                file: None,
                dependency,
                pinned: None,
                evidence: self.evidence(),
            })
        };
        // Poetry 2 reads PEP 621 dependencies when they're declared, and its own table otherwise.
        if project.get("dependencies").is_some() {
            for dependency in self.requirements(&project["dependencies"], "project.dependencies")? {
                declare(&mut declarations, DEPENDENCIES, None, dependency);
            }
        } else if let Some(table) = poetry.get("dependencies") {
            let extras = poetry_extras(poetry);
            for (name, value) in self.table(table, "tool.poetry.dependencies")? {
                // Poetry's `python` constraint is the interpreter, not a package.
                if name == "python" {
                    continue;
                }
                let (dependency, optional) = poetry_dependency(name, value);
                match extras.get(&dependency.name) {
                    Some(groups) if optional => {
                        for extra in groups {
                            declare(&mut declarations, OPTIONAL, Some(extra), dependency.clone());
                        }
                    }
                    _ => declare(&mut declarations, DEPENDENCIES, None, dependency),
                }
            }
        }
        if let Some(extras) = project.get("optional-dependencies") {
            for (extra, list) in self.table(extras, "project.optional-dependencies")? {
                for dependency in self.requirements(list, &format!("project.optional-dependencies.{extra}"))? {
                    declare(&mut declarations, OPTIONAL, Some(&normalize(extra)), dependency);
                }
            }
        }
        for (group, dependencies) in self.groups()? {
            for dependency in dependencies {
                declare(&mut declarations, DEV, Some(&group), dependency);
            }
        }
        Ok(declarations)
    }

    /// Each dependency group and what it declares, groups of every source merged by name.
    fn groups(&self) -> Result<BTreeMap<String, Vec<Dependency>>> {
        let mut groups: BTreeMap<String, Vec<Dependency>> = BTreeMap::new();
        if let Some(table) = self.document.get("dependency-groups") {
            let table = self.table(table, "dependency-groups")?;
            for group in table.keys() {
                let mut seen = BTreeSet::new();
                let dependencies = self.group(table, group, &mut seen)?;
                groups.entry(normalize(group)).or_default().extend(dependencies);
            }
        }
        let tool = &self.document["tool"];
        if let Some(list) = tool["uv"].get("dev-dependencies") {
            groups
                .entry("dev".into())
                .or_default()
                .extend(self.requirements(list, "tool.uv.dev-dependencies")?);
        }
        if let Some(table) = tool["pdm"].get("dev-dependencies") {
            for (group, list) in self.table(table, "tool.pdm.dev-dependencies")? {
                let dependencies = self.requirements(list, &format!("tool.pdm.dev-dependencies.{group}"))?;
                groups.entry(normalize(group)).or_default().extend(dependencies);
            }
        }
        let poetry = &tool["poetry"];
        if let Some(table) = poetry.get("dev-dependencies") {
            let dependencies = self.poetry_table(table, "tool.poetry.dev-dependencies")?;
            groups.entry("dev".into()).or_default().extend(dependencies);
        }
        if let Some(table) = poetry.get("group") {
            for (group, value) in self.table(table, "tool.poetry.group")? {
                let Some(dependencies) = value.get("dependencies") else {
                    continue;
                };
                let dependencies = self.poetry_table(dependencies, &format!("tool.poetry.group.{group}.dependencies"))?;
                groups.entry(normalize(group)).or_default().extend(dependencies);
            }
        }
        Ok(groups)
    }

    /// A PEP 735 group's requirements, with the groups it includes.
    fn group(&self, table: &serde_json::Map<String, Value>, group: &str, seen: &mut BTreeSet<String>) -> Result<Vec<Dependency>> {
        // Group names compare normalized, as package names do (PEP 735): `Test.Tools` includes `test_tools`.
        if !seen.insert(normalize(group)) {
            bail!("{}: dependency group {group} includes itself", self.path);
        }
        let mut dependencies = vec![];
        let (group, list) = table
            .get_key_value(group)
            .or_else(|| table.iter().find(|(name, _)| normalize(name) == normalize(group)))
            .with_context(|| format!("{}: no dependency group is named {group}", self.path))?;
        for item in list
            .as_array()
            .with_context(|| format!("{}: dependency-groups.{group} must be an array", self.path))?
        {
            match item {
                Value::String(text) => dependencies.extend(dependency(text)),
                Value::Object(include) => {
                    let name = include
                        .get("include-group")
                        .and_then(Value::as_str)
                        .with_context(|| format!("{}: dependency-groups.{group} has a table without include-group", self.path))?;
                    dependencies.extend(self.group(table, name, seen)?);
                }
                _ => bail!("{}: dependency-groups.{group} items must be strings or tables", self.path),
            }
        }
        seen.remove(&normalize(group));
        Ok(dependencies)
    }

    fn table<'a>(&self, value: &'a Value, label: &str) -> Result<&'a serde_json::Map<String, Value>> {
        value.as_object().with_context(|| format!("{}: {label} must be a table", self.path))
    }

    /// An array of PEP 508 requirement strings. Entries that don't name a
    /// package (PDM's `-e file:///…` editable installs) are left out.
    fn requirements(&self, value: &Value, label: &str) -> Result<Vec<Dependency>> {
        let list = value
            .as_array()
            .with_context(|| format!("{}: {label} must be an array", self.path))?;
        let mut dependencies = vec![];
        for item in list {
            let text = item
                .as_str()
                .with_context(|| format!("{}: {label} items must be strings", self.path))?;
            dependencies.extend(dependency(text));
        }
        Ok(dependencies)
    }

    /// A Poetry dependency table, its `python` constraint left out.
    fn poetry_table(&self, value: &Value, label: &str) -> Result<Vec<Dependency>> {
        Ok(self
            .table(value, label)?
            .iter()
            .filter(|(name, _)| *name != "python")
            .map(|(name, value)| poetry_dependency(name, value).0)
            .collect())
    }
}

/// One requirement string's dependency.
fn dependency(text: &str) -> Option<Dependency> {
    let requirement = requirement::parse(text).filter(|_| !text.trim_start().starts_with('-'))?;
    Some(Dependency {
        name: requirement.name,
        version: None,
        specifier: requirement.specifier.or(requirement.url),
        extras: requirement.extras,
        marker: requirement.marker,
        source: None,
    })
}

/// Poetry's extras: each optional dependency's normalized name, and the extras listing it.
fn poetry_extras(poetry: &Value) -> BTreeMap<String, Vec<String>> {
    let mut extras: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (extra, names) in poetry["extras"].as_object().into_iter().flatten() {
        for name in names.as_array().into_iter().flatten().filter_map(Value::as_str) {
            if let Some(requirement) = requirement::parse(name) {
                extras.entry(requirement.name).or_default().push(normalize(extra));
            }
        }
    }
    extras
}

/// A Poetry dependency: a constraint string, a table (`version`, `extras`,
/// `markers`, `optional`, or a `path`, `git` or `url` source) or an array of
/// tables for several environments, whose constraints are joined with `||` and
/// markers with `or`. Also whether it is optional, installed only for an extra.
pub fn poetry_dependency(name: &str, value: &Value) -> (Dependency, bool) {
    let entries: Vec<&Value> = match value {
        Value::Array(entries) => entries.iter().collect(),
        other => vec![other],
    };
    let mut specifiers = vec![];
    let mut markers = vec![];
    let mut unconditional = false;
    let mut extras = BTreeSet::new();
    let mut optional = !entries.is_empty();
    for entry in &entries {
        match entry {
            Value::String(constraint) => {
                specifiers.push(constraint.clone());
                unconditional = true;
                optional = false;
            }
            Value::Object(table) => {
                let constraint = ["version", "path", "git", "url", "file"]
                    .into_iter()
                    .find_map(|key| table.get(key).and_then(Value::as_str));
                specifiers.extend(constraint.map(str::to_owned));
                match table.get("markers").and_then(Value::as_str) {
                    Some(marker) => markers.push(marker.to_owned()),
                    None => unconditional = true,
                }
                extras.extend(
                    table
                        .get("extras")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(normalize),
                );
                optional &= table.get("optional").and_then(Value::as_bool) == Some(true);
            }
            _ => optional = false,
        }
    }
    specifiers.dedup();
    let marker = match markers.as_slice() {
        _ if unconditional => None,
        [] => None,
        [one] => Some(one.clone()),
        several => Some(several.iter().map(|m| format!("({m})")).collect::<Vec<_>>().join(" or ")),
    };
    let dependency = Dependency {
        name: normalize(name),
        version: None,
        specifier: Some(specifiers.join(" || ")).filter(|s| !s.is_empty()),
        extras: extras.into_iter().collect(),
        marker,
        source: None,
    };
    (dependency, optional)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(text: &str) -> Manifest {
        Manifest {
            path: "pyproject.toml".into(),
            document: toml::from_str(text).unwrap(),
        }
    }

    fn summary(declarations: &[Declaration]) -> Vec<String> {
        declarations
            .iter()
            .map(|d| {
                format!(
                    "{} {} {} {} [{}]",
                    d.kind,
                    d.group.as_deref().unwrap_or("-"),
                    d.dependency.name,
                    d.dependency.specifier.as_deref().unwrap_or("-"),
                    d.dependency.extras.join(",")
                )
            })
            .collect()
    }

    #[test]
    fn pep_621_projects_declare_dependencies_extras_and_groups() {
        let m = manifest(
            r#"
[project]
name = "Acme_API"
dependencies = ["httpx[http2]>=0.27", "Pydantic>=2"]
[project.optional-dependencies]
Postgres = ["psycopg>=3"]
[dependency-groups]
test = ["pytest>=8"]
dev = [{include-group = "test"}, "ruff"]
[tool.uv]
dev-dependencies = ["mypy"]
"#,
        );
        assert_eq!(m.name(), Some("Acme_API"));
        assert_eq!(
            summary(&m.declarations().unwrap()),
            [
                "dependencies - httpx >=0.27 [http2]",
                "dependencies - pydantic >=2 []",
                "optionalDependencies postgres psycopg >=3 []",
                "devDependencies dev pytest >=8 []",
                "devDependencies dev ruff - []",
                "devDependencies dev mypy - []",
                "devDependencies test pytest >=8 []",
            ]
        );
    }

    #[test]
    fn poetry_projects_declare_dependencies_extras_and_groups() {
        let m = manifest(
            r#"
[tool.poetry]
name = "service"
version = "1.0.0"
[tool.poetry.dependencies]
python = "^3.11"
fastapi = "^0.115"
uvicorn = {version = "^0.30", extras = ["standard"]}
psycopg = {version = "^3.2", optional = true}
tomli = [{version = "^2", markers = "python_version < '3.11'"}, {version = "^1", markers = "python_version < '3.8'"}]
[tool.poetry.extras]
postgres = ["psycopg"]
[tool.poetry.group.test.dependencies]
pytest = "^8"
[tool.poetry.dev-dependencies]
black = "*"
"#,
        );
        assert_eq!((m.name(), m.version()), (Some("service"), Some("1.0.0")));
        let declarations = m.declarations().unwrap();
        assert_eq!(
            summary(&declarations),
            [
                "dependencies - fastapi ^0.115 []",
                "optionalDependencies postgres psycopg ^3.2 []",
                "dependencies - tomli ^2 || ^1 []",
                "dependencies - uvicorn ^0.30 [standard]",
                "devDependencies dev black * []",
                "devDependencies test pytest ^8 []",
            ]
        );
        assert_eq!(
            declarations[2].dependency.marker.as_deref(),
            Some("(python_version < '3.11') or (python_version < '3.8')")
        );
    }

    #[test]
    fn groups_are_included_by_normalized_name() {
        let m = manifest("[dependency-groups]\ntest_tools = [\"pytest\"]\ndev = [{include-group = \"Test.Tools\"}]\n");
        let declarations = m.declarations().unwrap();
        let dev: Vec<&str> = declarations
            .iter()
            .filter(|d| d.group.as_deref() == Some("dev"))
            .map(|d| d.dependency.name.as_str())
            .collect();
        assert_eq!(dev, ["pytest"]);
    }

    #[test]
    fn a_group_that_includes_itself_is_an_error() {
        let m = manifest("[dependency-groups]\na = [{include-group = \"b\"}]\nb = [{include-group = \"a\"}]\n");
        assert!(format!("{:#}", m.declarations().unwrap_err()).contains("includes itself"));
    }
}

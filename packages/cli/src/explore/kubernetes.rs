//! `kubernetes-resources` proposals need Kubernetes objects: its detection patterns match every YAML file, so a
//! candidate keeps only those that declare one, as the extractor reads them. A Helm chart's templates don't.

use super::policies::Policy;
use std::path::Path;

const EXTRACTOR: &str = "kubernetes-resources";

/// The largest manifest read, as the extractor's own limit: one is parsed whole, so its start isn't enough.
const MAX_MANIFEST: u64 = 32 * 1024 * 1024;

/// Proposed only for the YAML files that declare a Kubernetes object.
pub(super) const POLICIES: &[Policy] =
    &[Policy::template(EXTRACTOR).detect(|scan, matched| manifests(scan.root, scan.listing.files, matched))];

/// The files of `matched`, among the project's `files`, that declare a Kubernetes object.
fn manifests<'a>(root: &Path, files: &[String], matched: Vec<(&'a str, &'a String)>) -> Vec<(&'a str, &'a String)> {
    let project = crate::project::directory(root);
    matched
        .into_iter()
        .filter(|(_, file)| {
            super::files::whole(&project, file, MAX_MANIFEST)
                .is_some_and(|text| projections_extractor_catalog::candidacy::declares_kubernetes_object(file, files, &text))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::manifests;
    use std::fs;

    #[test]
    fn only_files_that_declare_an_object_are_manifests() {
        let root = tempfile::tempdir().unwrap();
        let object = "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: app\n";
        // Longer than the start discovery reads of other files.
        let long = format!("{object}data:\n  text: \"{}\"\n", "x".repeat(300 * 1024));
        let mut files = vec![];
        for (file, text) in [
            (
                "catalog-info.yaml",
                "apiVersion: backstage.io/v1alpha1\nkind: Component\nmetadata:\n  name: app\n",
            ),
            ("chart/Chart.yaml", "apiVersion: v2\nname: app\nversion: 1.0.0\n"),
            ("chart/templates/config.yaml", object),
            ("chart/values.yaml", "replicas: 1\n"),
            ("deploy/config.yaml", object),
            ("deploy/long.yaml", &long),
        ] {
            let path = root.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
            files.push(file.to_owned());
        }
        let matched = files.iter().map(|file| ("**/*.yaml", file)).collect();
        assert_eq!(
            manifests(root.path(), &files, matched),
            [("**/*.yaml", &files[4]), ("**/*.yaml", &files[5])]
        );
    }
}

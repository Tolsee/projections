//! `laravel-schema` and `laravel-routes` proposals need Laravel itself: their detection patterns match any
//! `routes/*.php` or `database/migrations/*.php`, so a candidate keeps only the files of a Laravel application, a
//! directory whose composer.json requires laravel/framework and that has `artisan`, route files or migrations. The
//! framework's own repository and its packages require `illuminate/*` components instead, and aren't proposed.

use super::policies::Policy;
use std::path::Path;

/// Each proposed only for a Laravel application's own route files and migrations.
pub(super) const POLICIES: &[Policy] = &[
    Policy::template("laravel-routes").detect(|scan, matched| sources(scan.id, scan.root, scan.listing.files, matched)),
    Policy::template("laravel-schema").detect(|scan, matched| sources(scan.id, scan.root, scan.listing.files, matched)),
];

/// The files of `matched` in a Laravel application, when `extractor` is `laravel-schema` or `laravel-routes`; else
/// `matched` unchanged.
pub(super) fn sources<'a>(
    extractor: &str,
    root: &Path,
    files: &[String],
    matched: Vec<(&'a str, &'a String)>,
) -> Vec<(&'a str, &'a String)> {
    if !matches!(extractor, "laravel-schema" | "laravel-routes") || matched.is_empty() {
        return matched;
    }
    let project = crate::project::directory(root);
    let applications =
        projections_extractor_catalog::candidacy::laravel_applications(files, &|file| super::files::read(&project.join(file)));
    matched
        .into_iter()
        .filter(|(_, file)| {
            applications.iter().any(|application| {
                file.strip_prefix(application.as_str())
                    .is_some_and(|rest| rest.starts_with("routes/") || rest.starts_with("database/"))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::sources;
    use std::fs;

    #[test]
    fn proposals_keep_only_a_laravel_application_s_files() {
        let root = tempfile::tempdir().unwrap();
        let write = |path: &str, text: &str| {
            let full = root.path().join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, text).unwrap();
        };
        write("app/composer.json", r#"{"require": {"laravel/framework": "^11.0"}}"#);
        write("app/routes/web.php", "<?php\n");
        write("framework/composer.json", r#"{"require": {"illuminate/routing": "^11.0"}}"#);
        write("framework/routes/web.php", "<?php\n");
        let files: Vec<String> = [
            "app/composer.json",
            "app/routes/web.php",
            "framework/composer.json",
            "framework/routes/web.php",
        ]
        .map(str::to_owned)
        .to_vec();
        let matched = vec![("**/routes/*.php", &files[1]), ("**/routes/*.php", &files[3])];
        let kept: Vec<&String> = sources("laravel-routes", root.path(), &files, matched.clone())
            .into_iter()
            .map(|(_, file)| file)
            .collect();
        assert_eq!(kept, [&files[1]]);
        assert_eq!(sources("rails-routes", root.path(), &files, matched).len(), 2);
    }
}

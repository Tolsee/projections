//! Laravel applications in a repository: each directory whose `composer.json` requires `laravel/framework` and that
//! holds what an application has (`artisan`, `routes/*.php` or `database/migrations/*.php`). The Laravel framework's
//! own repository and its packages require `illuminate/*` components instead, so they aren't applications.

use serde_json::Value;

/// The package an application requires.
pub const FRAMEWORK: &str = "laravel/framework";

/// Directories whose applications describe other systems: dependencies, tests' and packages' fixtures, build output.
const IGNORED: [&str; 9] = [
    "vendor",
    "node_modules",
    "tests",
    "test",
    "fixtures",
    "examples",
    "stubs",
    "storage",
    "tmp",
];

/// Whether a path lies in an ignored directory.
pub fn ignored(path: &str) -> bool {
    path.split('/').rev().skip(1).any(|segment| IGNORED.contains(&segment))
}

/// Whether a `composer.json`'s `require` names `laravel/framework`.
pub fn requires_framework(manifest: &str) -> bool {
    serde_json::from_str::<Value>(manifest)
        .ok()
        .and_then(|manifest| {
            manifest
                .get("require")
                .and_then(Value::as_object)
                .map(|r| r.contains_key(FRAMEWORK))
        })
        .unwrap_or(false)
}

/// The directory of an application file, `""` or ending in `/`, if `path` is one: `artisan`, a route file or a
/// migration directly in `database/migrations`.
fn application_file(path: &str) -> Option<&str> {
    let parts: Vec<&str> = path.split('/').collect();
    let root = |segments: usize| {
        let length: usize = parts[..parts.len() - segments].iter().map(|p| p.len() + 1).sum();
        &path[..length]
    };
    match parts.as_slice() {
        [.., "artisan"] => Some(root(1)),
        [.., "routes", file] if file.ends_with(".php") => Some(root(2)),
        [.., "database", "migrations", file] if file.ends_with(".php") => Some(root(3)),
        _ => None,
    }
}

/// The roots (`""` or a directory ending in `/`) of the Laravel applications among `files`, outside ignored
/// directories, sorted; `read` reads a repository-relative file.
pub fn applications(files: &[String], read: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let mut roots: Vec<&str> = files
        .iter()
        .filter(|file| !ignored(file))
        .filter_map(|file| application_file(file))
        .collect();
    roots.sort();
    roots.dedup();
    roots
        .into_iter()
        .filter(|root| {
            let manifest = format!("{root}composer.json");
            files.contains(&manifest) && read(&manifest).is_some_and(|text| requires_framework(&text))
        })
        .map(str::to_owned)
        .collect()
}

/// English inflections, as Laravel's `Str::plural` and `Str::singular` apply them (Doctrine Inflector's rules, which
/// agree with ActiveSupport's for the words tables and resources are named with).
fn inflections() -> &'static projections_extractor_ruby_support::inflect::Inflections {
    static INFLECTIONS: std::sync::OnceLock<projections_extractor_ruby_support::inflect::Inflections> = std::sync::OnceLock::new();
    INFLECTIONS.get_or_init(Default::default)
}

/// `Str::plural($word)`: `user` is `users`, `category` `categories`.
pub fn plural(word: &str) -> String {
    inflections().pluralize(word)
}

/// `Str::singular($word)`: `photos` is `photo`.
pub fn singular(word: &str) -> String {
    inflections().singularize(word)
}

/// `Str::snake($value)`: `BlogPost` is `blog_post`; a capital after any character starts a word.
pub fn snake(value: &str) -> String {
    let chars: Vec<char> = value.chars().filter(|c| !c.is_whitespace()).collect();
    let mut snake = String::new();
    for (index, c) in chars.iter().enumerate() {
        snake.extend(c.to_lowercase());
        if chars.get(index + 1).is_some_and(|next| next.is_uppercase()) {
            snake.push('_');
        }
    }
    snake
}

/// The table an Eloquent model's class uses by default (`Model::getTable()`): its short name's last word pluralized,
/// in snake case, so `App\Models\BlogPost` is `blog_posts`.
pub fn model_table(class: &str) -> String {
    let short = crate::last_segment(class);
    let start = short
        .char_indices()
        .filter(|(_, c)| c.is_uppercase())
        .map(|(index, _)| index)
        .next_back()
        .unwrap_or(0);
    snake(&format!("{}{}", &short[..start], plural(&short[start..])))
}

/// The foreign key column an Eloquent model is referenced by (`Model::getForeignKey()`): `App\Models\BlogPost` is
/// `blog_post_id`.
pub fn model_foreign_key(class: &str) -> String {
    format!("{}_id", snake(crate::last_segment(class)))
}

#[cfg(test)]
mod tests {
    use super::{applications, model_foreign_key, model_table, plural, requires_framework, singular, snake};

    #[test]
    fn inflects_as_laravel_s_str_helpers() {
        assert_eq!(plural("category"), "categories");
        assert_eq!(plural("person"), "people");
        assert_eq!(singular("photos"), "photo");
        assert_eq!(snake("BlogPost"), "blog_post");
        assert_eq!(model_table("App\\Models\\BlogPost"), "blog_posts");
        assert_eq!(model_table("User"), "users");
        assert_eq!(model_foreign_key("App\\Models\\BlogPost"), "blog_post_id");
    }

    #[test]
    fn finds_applications_that_require_the_framework() {
        let files: Vec<String> = [
            "composer.json",
            "artisan",
            "routes/web.php",
            "api/composer.json",
            "api/database/migrations/2024_01_01_000000_create_users_table.php",
            "packages/tool/composer.json",
            "packages/tool/routes/tool.php",
            "vendor/acme/app/composer.json",
            "vendor/acme/app/artisan",
        ]
        .map(str::to_owned)
        .to_vec();
        let read = |path: &str| -> Option<String> {
            Some(match path {
                "composer.json" | "api/composer.json" | "vendor/acme/app/composer.json" => {
                    r#"{"require": {"php": "^8.2", "laravel/framework": "^11.0"}}"#.to_owned()
                }
                _ => r#"{"require": {"illuminate/support": "^11.0"}}"#.to_owned(),
            })
        };
        assert_eq!(applications(&files, &read), ["", "api/"]);
        assert!(!requires_framework(r#"{"require-dev": {"laravel/framework": "^11"}}"#));
        assert!(!requires_framework("not json"));
    }
}

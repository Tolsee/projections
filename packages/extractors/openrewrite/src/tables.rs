//! The OpenRewrite data tables this extractor reads, with the columns each must
//! have. Column names are OpenRewrite's own: a table's `Row` field names, which
//! the Maven and Gradle plugins write as the header, or the fields'
//! `@Column(displayName)`, which some exports write instead.

use crate::csv;
use anyhow::{Context as _, Result, bail};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Table {
    TypeUses,
    MethodCalls,
    DependenciesInUse,
}

/// One column: its field name and its display name.
type Column = (&'static str, &'static str);

impl Table {
    pub const ALL: [Table; 3] = [Table::TypeUses, Table::MethodCalls, Table::DependenciesInUse];

    /// The data table's class, which names its file in a plugin's export.
    pub fn name(self) -> &'static str {
        match self {
            Table::TypeUses => "org.openrewrite.java.table.TypeUses",
            Table::MethodCalls => "org.openrewrite.java.table.MethodCalls",
            Table::DependenciesInUse => "org.openrewrite.maven.table.DependenciesInUse",
        }
    }

    pub fn simple_name(self) -> &'static str {
        self.name().rsplit('.').next().unwrap_or_default()
    }

    /// The table a data table's name (its class, or the class's simple name) means.
    pub fn named(name: &str) -> Option<Table> {
        Table::ALL
            .into_iter()
            .find(|table| name == table.name() || name == table.simple_name())
    }

    /// The columns this extractor reads; a table may have others.
    pub fn columns(self) -> &'static [Column] {
        match self {
            Table::TypeUses => &[("sourceFile", "Source file"), ("concreteType", "Concrete type")],
            Table::MethodCalls => &[
                ("sourceFile", "Source file"),
                ("className", "Class name"),
                ("methodName", "Method name"),
            ],
            Table::DependenciesInUse => &[
                ("projectName", "Project name"),
                ("sourceSet", "Source set"),
                ("groupId", "Group"),
                ("artifactId", "Artifact"),
                ("version", "Version"),
                ("scope", "Scope"),
            ],
        }
    }
}

/// A data table read from one file: its rows as the values of [`Table::columns`], in order.
pub struct Read {
    pub table: Table,
    pub path: String,
    pub rows: Vec<Vec<String>>,
}

/// The table a CSV file holds: the one its `# @name` comment names, else the
/// one its file name (without `.csv`) names. `None` for any other table.
pub fn identify(path: &str, comments: &[String]) -> Option<Table> {
    let declared = comments.iter().find_map(|comment| comment.strip_prefix("@name").map(str::trim));
    match declared {
        Some(name) => Table::named(name),
        None => Table::named(crate::basename(path).strip_suffix(".csv").unwrap_or_default()),
    }
}

/// Reads the CSV at `path` (its contents `text`): `None` when it isn't one of the
/// tables this extractor reads, and an error naming the file when it is but
/// lacks a column.
pub fn read(path: &str, text: &str) -> Result<Option<Read>> {
    // Identify the table before parsing it: another table's file, even an empty
    // or malformed one, is ignored rather than failing the extraction.
    let Some(table) = identify(path, &csv::comments(text).0) else {
        return Ok(None);
    };
    let csv = csv::parse(text).with_context(|| format!("Cannot read the OpenRewrite data table {path}"))?;
    let mut indexes = Vec::new();
    for (field, display) in table.columns() {
        let Some(index) = csv.header.iter().position(|name| name == field || name == display) else {
            bail!(
                "{path} is OpenRewrite's {} data table but has no `{field}` (or `{display}`) column. Its columns are: {}. Export the table from OpenRewrite unchanged: Projections reads its `Row` field names or their display names",
                table.name(),
                if csv.header.is_empty() {
                    "none".to_owned()
                } else {
                    csv.header.join(", ")
                }
            );
        };
        indexes.push(index);
    }
    let mut rows = Vec::with_capacity(csv.rows.len());
    for (number, row) in csv.rows.into_iter().enumerate() {
        if row.len() != csv.header.len() {
            bail!(
                "{path}: data row {} has {} fields, but its header has {} columns",
                number + 1,
                row.len(),
                csv.header.len()
            );
        }
        rows.push(indexes.iter().map(|&index| row[index].trim().to_owned()).collect());
    }
    Ok(Some(Read {
        table,
        path: path.to_owned(),
        rows,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_tables_by_their_name_comment_then_their_file_name() {
        let named = |comment: &str| vec![comment.to_owned()];
        assert_eq!(
            identify("x.csv", &named("@name org.openrewrite.java.table.TypeUses")),
            Some(Table::TypeUses)
        );
        // ExplainDependenciesInUse is another table, not DependenciesInUse.
        assert_eq!(
            identify("x.csv", &named("@name org.openrewrite.maven.table.ExplainDependenciesInUse")),
            None
        );
        assert_eq!(
            identify("out/org.openrewrite.java.table.MethodCalls.csv", &[]),
            Some(Table::MethodCalls)
        );
        assert_eq!(identify("DependenciesInUse.csv", &[]), Some(Table::DependenciesInUse));
        assert_eq!(identify("org.openrewrite.table.SearchResults.csv", &[]), None);
    }

    #[test]
    fn reads_field_or_display_name_headers_and_names_a_missing_column() {
        let read = read("TypeUses.csv", "Source file,Source,Concrete type\na.java,Test,org.junit.Test\n")
            .unwrap()
            .unwrap();
        assert_eq!(read.rows, [vec!["a.java", "org.junit.Test"]]);
        let error = super::read("TypeUses.csv", "sourceFile,code,type\na.java,Test,org.junit.Test\n")
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("no `concreteType` (or `Concrete type`) column"), "{error}");
        assert!(error.contains("Its columns are: sourceFile, code, type"), "{error}");
        assert!(read_row_mismatch().contains("data row 1 has 2 fields"));
    }

    #[test]
    fn ignores_another_table_even_when_it_is_empty_or_malformed() {
        assert!(read("org.openrewrite.table.SearchResults.csv", "").unwrap().is_none());
        assert!(
            read("notes.csv", "# @name org.openrewrite.table.SourcesFileResults\n")
                .unwrap()
                .is_none()
        );
        assert!(read("TypeUses.csv", "").is_err());
    }

    fn read_row_mismatch() -> String {
        read("TypeUses.csv", "sourceFile,code,concreteType\na.java,Test\n")
            .err()
            .unwrap()
            .to_string()
    }
}

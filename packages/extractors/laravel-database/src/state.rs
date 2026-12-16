//! The tables a Laravel application's database has after its migrations: each change a migration makes, applied in
//! order as Laravel's schema builder makes it.

use serde_json::{Map, Value};

/// Where something was declared.
#[derive(Clone, Debug)]
pub struct Origin {
    pub source: String,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct Column {
    pub name: String,
    /// The Blueprint type, as Laravel's column definition names it: `string`, `bigInteger`, `decimal`, `enum`.
    pub kind: String,
    /// The type's arguments, as Laravel would write them in the column's SQL: `255`, `8, 2`, `'draft', 'published'`.
    pub arguments: Vec<String>,
    pub unsigned: bool,
    pub auto_increment: bool,
    pub nullable: bool,
    /// The default: a literal value, or the expression as written (`CURRENT_TIMESTAMP`, `DB::raw('now()')`).
    pub default: Option<Value>,
    /// Modifiers that don't change the type or nullability: `comment`, `charset`, `collation`, `virtualAs`,
    /// `storedAs`, `onUpdate`, `invisible`.
    pub options: Map<String, Value>,
    pub origin: Origin,
}

/// An index or key: `primary`, `unique`, `index`, `fulltext` or `spatial`.
#[derive(Clone, Debug)]
pub struct Index {
    pub kind: &'static str,
    pub name: String,
    pub columns: Vec<String>,
    /// `algorithm`, `language` or a raw index's `expression`.
    pub options: Map<String, Value>,
    pub origin: Origin,
}

#[derive(Clone, Debug)]
pub struct ForeignKey {
    pub name: String,
    pub columns: Vec<String>,
    /// The referenced table, or `None` when the migration doesn't say (`foreign()` without `on()`).
    pub on: Option<String>,
    pub references: Vec<String>,
    pub on_delete: Option<String>,
    pub on_update: Option<String>,
    pub origin: Origin,
}

#[derive(Clone, Debug)]
pub struct Table {
    pub name: String,
    /// The database connection a migration names (`Schema::connection('analytics')`, a migration's `$connection`), or
    /// `""` for the default one.
    pub connection: String,
    pub columns: Vec<Column>,
    pub indexes: Vec<Index>,
    pub foreign_keys: Vec<ForeignKey>,
    /// `comment`, `engine`, `charset`, `collation` and `temporary`.
    pub options: Map<String, Value>,
    /// Whether no migration read created it: a package's migration or one outside the paths read did, and only the
    /// changes migrations read make to it are known.
    pub external: bool,
    pub origin: Origin,
}

impl Table {
    pub fn new(name: &str, connection: &str, origin: Origin) -> Self {
        Table {
            name: name.to_owned(),
            connection: connection.to_owned(),
            columns: Vec::new(),
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            options: Map::new(),
            external: false,
            origin,
        }
    }

    pub fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.name.eq_ignore_ascii_case(name))
    }

    pub fn column_mut(&mut self, name: &str) -> Option<&mut Column> {
        self.columns.iter_mut().find(|c| c.name.eq_ignore_ascii_case(name))
    }

    /// Adds `column`, after the column `after` names or first, as `->after()` and `->first()` place it.
    pub fn add_column(&mut self, column: Column, after: Option<&str>, first: bool) {
        let at = match (first, after) {
            (true, _) => Some(0),
            (_, Some(after)) => self
                .columns
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(after))
                .map(|index| index + 1),
            _ => None,
        };
        match at {
            Some(at) => self.columns.insert(at, column),
            None => self.columns.push(column),
        }
    }

    /// Drops a column and its place in indexes and keys: an index left with no columns goes, as the database drops it.
    pub fn drop_column(&mut self, name: &str) -> bool {
        let before = self.columns.len();
        self.columns.retain(|c| !c.name.eq_ignore_ascii_case(name));
        for index in &mut self.indexes {
            index.columns.retain(|c| !c.eq_ignore_ascii_case(name));
        }
        self.indexes
            .retain(|index| !index.columns.is_empty() || index.options.contains_key("expression"));
        self.foreign_keys
            .retain(|key| !key.columns.iter().any(|c| c.eq_ignore_ascii_case(name)));
        self.columns.len() != before
    }

    pub fn rename_column(&mut self, from: &str, to: &str) -> bool {
        let Some(column) = self.column_mut(from) else {
            return false;
        };
        column.name = to.to_owned();
        let rename = |columns: &mut Vec<String>| {
            for column in columns.iter_mut().filter(|c| c.eq_ignore_ascii_case(from)) {
                *column = to.to_owned();
            }
        };
        for index in &mut self.indexes {
            rename(&mut index.columns);
        }
        for key in &mut self.foreign_keys {
            rename(&mut key.columns);
        }
        true
    }

    /// Renames the column `from` of the table `on` to `to` in this table's keys that reference it, as the database
    /// keeps them pointing at the column.
    pub fn rename_reference(&mut self, on: &str, from: &str, to: &str) {
        let keys = self.foreign_keys.iter_mut();
        for key in keys.filter(|key| key.on.as_deref().is_some_and(|table| table.eq_ignore_ascii_case(on))) {
            for reference in key.references.iter_mut().filter(|r| r.eq_ignore_ascii_case(from)) {
                *reference = to.to_owned();
            }
        }
    }

    /// Adds an index, replacing one of the same name.
    pub fn add_index(&mut self, index: Index) {
        self.indexes.retain(|i| !i.name.eq_ignore_ascii_case(&index.name));
        self.indexes.push(index);
    }

    pub fn drop_index(&mut self, name: &str) -> bool {
        let before = self.indexes.len();
        self.indexes.retain(|i| !i.name.eq_ignore_ascii_case(name));
        self.indexes.len() != before
    }

    /// Drops the table's primary key, whatever it is named.
    pub fn drop_primary(&mut self) -> bool {
        let before = self.indexes.len();
        self.indexes.retain(|i| i.kind != "primary");
        let mut dropped = self.indexes.len() != before;
        for column in &mut self.columns {
            if column.auto_increment {
                column.auto_increment = false;
                dropped = true;
            }
        }
        dropped
    }

    pub fn add_foreign_key(&mut self, key: ForeignKey) {
        self.foreign_keys.retain(|k| !k.name.eq_ignore_ascii_case(&key.name));
        self.foreign_keys.push(key);
    }

    pub fn drop_foreign_key(&mut self, name: &str) -> bool {
        let before = self.foreign_keys.len();
        self.foreign_keys.retain(|k| !k.name.eq_ignore_ascii_case(name));
        self.foreign_keys.len() != before
    }

    /// The columns of its primary key: an explicit one's, else its auto-incrementing column, which Laravel makes the
    /// primary key.
    pub fn primary_key(&self) -> Vec<String> {
        if let Some(index) = self.indexes.iter().find(|i| i.kind == "primary") {
            return index.columns.clone();
        }
        self.columns
            .iter()
            .filter(|c| c.auto_increment)
            .map(|c| c.name.clone())
            .take(1)
            .collect()
    }
}

/// A statement the reader didn't apply, with why: it may change the schema in a way a static reading can't follow.
#[derive(Clone, Debug)]
pub struct Unresolved {
    pub text: String,
    pub reason: String,
    pub origin: Origin,
}

#[derive(Debug, Default)]
pub struct State {
    pub tables: Vec<Table>,
    /// Statements that may change the schema but weren't applied.
    pub unresolved: Vec<Unresolved>,
    /// Statements that change rows, not the schema (`DB::table(...)->insert(...)`, seeding), listed so none goes unseen.
    pub skipped: Vec<Unresolved>,
    /// What applying left in doubt: a table created twice, a column dropped that doesn't exist.
    pub notes: Vec<String>,
    /// `Schema::defaultStringLength()`, when a migration sets it.
    pub string_length: Option<u32>,
}

impl State {
    pub fn find(&self, connection: &str, name: &str) -> Option<usize> {
        self.tables
            .iter()
            .position(|t| t.connection == connection && t.name.eq_ignore_ascii_case(name))
    }

    pub fn table(&self, connection: &str, name: &str) -> Option<&Table> {
        self.find(connection, name).map(|index| &self.tables[index])
    }

    /// The table a change is made to, or a new external one when no migration read created it.
    pub fn table_for_change(&mut self, connection: &str, name: &str, origin: &Origin) -> &mut Table {
        let index = match self.find(connection, name) {
            Some(index) => index,
            None => {
                self.notes.push(format!(
                    "{}:{} changes table {name}, which no migration read creates; it is shown with only the changes read",
                    origin.source, origin.line
                ));
                let mut table = Table::new(name, connection, origin.clone());
                table.external = true;
                self.tables.push(table);
                self.tables.len() - 1
            }
        };
        &mut self.tables[index]
    }

    pub fn create(&mut self, table: Table) {
        if let Some(index) = self.find(&table.connection, &table.name) {
            self.notes.push(format!(
                "{}:{} creates table {}, which already exists; the new definition replaces it",
                table.origin.source, table.origin.line, table.name
            ));
            self.tables.remove(index);
        }
        self.tables.push(table);
    }

    pub fn drop(&mut self, connection: &str, name: &str, if_exists: bool, origin: &Origin) {
        match self.find(connection, name) {
            Some(index) => {
                self.tables.remove(index);
            }
            None if !if_exists => self.notes.push(format!(
                "{}:{} drops table {name}, which no migration read creates",
                origin.source, origin.line
            )),
            None => {}
        }
    }

    /// Renames the column `from` of `table`, which a Blueprint callback is changing, to `to` in the keys that
    /// reference it: its own, and those of the other tables of its connection.
    pub fn rename_referenced(&mut self, table: &mut Table, from: &str, to: &str) {
        let name = table.name.clone();
        table.rename_reference(&name, from, to);
        for other in self.tables.iter_mut().filter(|t| t.connection == table.connection) {
            other.rename_reference(&name, from, to);
        }
    }

    /// Renames a table, and the keys that reference it, which the database keeps pointing at it.
    pub fn rename(&mut self, connection: &str, from: &str, to: &str, origin: &Origin) {
        let table = self.table_for_change(connection, from, origin);
        table.name = to.to_owned();
        for table in self.tables.iter_mut().filter(|t| t.connection == connection) {
            for key in &mut table.foreign_keys {
                if key.on.as_deref().is_some_and(|on| on.eq_ignore_ascii_case(from)) {
                    key.on = Some(to.to_owned());
                }
            }
        }
    }
}

/// Laravel's default name for an index or key: `users_email_unique`, `posts_user_id_foreign` (`Blueprint::createIndexName`).
pub fn index_name(table: &str, columns: &[String], kind: &str) -> String {
    format!("{table}_{}_{kind}", columns.join("_"))
        .replace(['-', '.'], "_")
        .to_lowercase()
}

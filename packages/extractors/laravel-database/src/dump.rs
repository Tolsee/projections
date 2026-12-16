//! The schema a `php artisan schema:dump` file (`database/schema/<connection>-schema.sql`) declares, and the
//! migrations it already holds.
//!
//! Laravel writes the dump with the database's own tool (mysqldump, pg_dump or sqlite3's `.schema`), then appends the
//! rows of its `migrations` table: a new database loads the dump and runs only the migrations not listed there. This
//! reads the dump's `CREATE TABLE`, `CREATE INDEX` and `ALTER TABLE ... ADD` statements into the tables the
//! migrations would have built, with SQL types mapped back to Blueprint types, and the migration rows from their
//! `INSERT` statements or pg_dump's `COPY` block. Session settings, sequences and the like are the dump tool's
//! boilerplate; any other statement is listed as unresolved.

use crate::state::{Column, ForeignKey, Index, Origin, State, Table, Unresolved, index_name};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

mod columns;
mod keys;
mod schemas;
mod tokens;
mod types;

use columns::*;
use keys::*;
use schemas::*;
use tokens::*;
use types::*;

/// Laravel's own table of the migrations run, which the dump holds but no migration creates.
const MIGRATIONS_TABLE: &str = "migrations";

/// What a dump holds: its tables and the migrations it includes.
pub struct Dump {
    pub migrations: BTreeSet<String>,
}

/// pg_dump's `COPY ... migrations ... FROM stdin;` blocks, removed from `source`, and the migration names in them.
fn copy_blocks(source: &str, migrations: &mut BTreeSet<String>) -> String {
    let mut kept = String::new();
    let mut copying = false;
    for line in source.split_inclusive('\n') {
        let trimmed = line.trim();
        if copying {
            if trimmed == "\\." {
                copying = false;
            } else if let Some(name) = trimmed.split('\t').nth(1) {
                migrations.insert(name.to_owned());
            }
            // Keep line numbers.
            kept.push('\n');
            continue;
        }
        let upper = trimmed.to_ascii_uppercase();
        if upper.starts_with("COPY ") && upper.ends_with("FROM STDIN;") {
            copying = true;
            kept.push('\n');
            continue;
        }
        kept.push_str(line);
    }
    kept
}

/// The dump tool's own statements: session settings, sequences, locks and the `DROP` before each `CREATE`.
fn boilerplate(tokens: &[Token]) -> bool {
    let word = |at: usize| tokens.get(at).filter(|t| t.kind == Kind::Word).map(|t| t.text.to_ascii_uppercase());
    let (first, second) = (word(0), word(1));
    matches!(
        first.as_deref(),
        Some("SET" | "SELECT" | "LOCK" | "UNLOCK" | "USE" | "BEGIN" | "COMMIT" | "PRAGMA" | "START" | "DELIMITER")
    ) || matches!(
        (first.as_deref(), second.as_deref()),
        (Some("CREATE" | "ALTER"), Some("SEQUENCE" | "SCHEMA" | "EXTENSION"))
            | (Some("DROP"), Some("TABLE" | "VIEW" | "SEQUENCE" | "INDEX"))
            | (Some("COMMENT"), Some("ON"))
    )
}

struct Reader<'a> {
    path: &'a str,
    state: State,
    migrations: BTreeSet<String>,
    /// The schema the tables shown are in ([`default_schema`]).
    default: Option<String>,
}

impl Reader<'_> {
    fn origin(&self, line: usize) -> Origin {
        Origin {
            source: self.path.to_owned(),
            line,
        }
    }

    fn unresolved(&mut self, tokens: &[Token], reason: &str) {
        let text: Vec<&str> = tokens.iter().take(12).map(|t| t.text.as_str()).collect();
        let line = tokens.first().map_or(1, |t| t.line);
        self.state.unresolved.push(Unresolved {
            text: text.join(" "),
            reason: reason.to_owned(),
            origin: self.origin(line),
        });
    }

    fn statement(&mut self, tokens: &[Token]) {
        if boilerplate(tokens) {
            return;
        }
        let read = match tokens.first().map(|t| t.text.to_ascii_uppercase()).as_deref() {
            Some("CREATE") => self.create(tokens),
            Some("ALTER") => self.alter(tokens),
            Some("INSERT") => self.insert(tokens),
            _ => false,
        };
        if !read {
            self.unresolved(tokens, "a statement of the schema dump Projections doesn't read");
        }
    }

    fn create(&mut self, tokens: &[Token]) -> bool {
        let mut at = 1;
        let unique = tokens.get(at).is_some_and(|t| t.is("UNIQUE"));
        if unique {
            at += 1;
        }
        if tokens.get(at).is_some_and(|t| t.is("INDEX")) {
            return self.create_index(tokens, at + 1, unique);
        }
        let Some((name, mut at)) = created(tokens) else { return false };
        let Some(name) = self.local(tokens, name) else { return true };
        let origin = self.origin(tokens[0].line);
        let Some(items) = group(tokens, &mut at) else { return false };
        if name.eq_ignore_ascii_case(MIGRATIONS_TABLE) {
            return true;
        }
        let mut table = Table::new(&name, "", origin);
        let mut keyed = Vec::new();
        for item in items {
            let origin = self.origin(item[0].line);
            match constraint(&mut table, &item, &origin, self.default.as_deref()) {
                Item::Added => continue,
                Item::Unread(reason) => {
                    self.unresolved(&item, reason);
                    continue;
                }
                Item::Column => {}
            }
            match column(&item, &origin) {
                Some((column, primary, unique)) => {
                    if primary {
                        keyed.push(column.name.clone());
                    }
                    if unique {
                        let columns = vec![column.name.clone()];
                        table.add_index(Index {
                            kind: "unique",
                            name: index_name(&name, &columns, "unique"),
                            columns,
                            options: Map::new(),
                            origin: origin.clone(),
                        });
                    }
                    table.columns.push(column);
                }
                None => self.unresolved(&item, "a column definition Projections doesn't read"),
            }
        }
        if !keyed.is_empty() {
            table.add_index(Index {
                kind: "primary",
                name: index_name(&name, &keyed, "primary"),
                columns: keyed,
                options: Map::new(),
                origin: table.origin.clone(),
            });
        }
        // MySQL indexes each foreign key under its name; Laravel adds no index of its own.
        let keys: Vec<String> = table.foreign_keys.iter().map(|k| k.name.to_lowercase()).collect();
        table
            .indexes
            .retain(|i| i.kind != "index" || !keys.contains(&i.name.to_lowercase()));
        // Laravel's auto-incrementing columns are its integer key's; a key over one says so.
        for options in tail_options(tokens, at) {
            table.options.insert(options.0, json!(options.1));
        }
        self.state.tables.push(table);
        true
    }

    fn create_index(&mut self, tokens: &[Token], mut at: usize, unique: bool) -> bool {
        if tokens.get(at).is_some_and(|t| t.is("IF")) {
            at += 3;
        }
        let Some(name) = object(tokens, &mut at).map(|index| index.name) else {
            return false;
        };
        if !tokens.get(at).is_some_and(|t| t.is("ON")) {
            return false;
        }
        at += 1;
        while tokens.get(at).is_some_and(|t| t.is("ONLY")) {
            at += 1;
        }
        let Some(table_name) = object(tokens, &mut at) else { return false };
        let Some(table_name) = self.local(tokens, table_name) else {
            return true;
        };
        let mut algorithm = None;
        if tokens.get(at).is_some_and(|t| t.is("USING")) {
            algorithm = tokens.get(at + 1).map(|t| t.text.to_ascii_lowercase());
            at += 2;
        }
        let Some(columns) = names(tokens, &mut at) else { return false };
        let origin = self.origin(tokens[0].line);
        let Some(index) = self.state.find("", &table_name) else {
            return false;
        };
        let mut options = Map::new();
        if let Some(algorithm) = algorithm.filter(|a| a != "btree") {
            options.insert("algorithm".into(), json!(algorithm));
        }
        self.state.tables[index].add_index(Index {
            kind: if unique { "unique" } else { "index" },
            name,
            columns,
            options,
            origin,
        });
        true
    }

    fn alter(&mut self, tokens: &[Token]) -> bool {
        let mut at = 1;
        if !tokens.get(at).is_some_and(|t| t.is("TABLE")) {
            return false;
        }
        at += 1;
        while tokens.get(at).is_some_and(|t| t.is("ONLY") || t.is("IF") || t.is("EXISTS")) {
            at += 1;
        }
        let Some(name) = object(tokens, &mut at) else { return false };
        let Some(name) = self.local(tokens, name) else { return true };
        let origin = self.origin(tokens[0].line);
        let Some(index) = self.state.find("", &name) else {
            return name.eq_ignore_ascii_case(MIGRATIONS_TABLE);
        };
        let rest = &tokens[at..];
        // pg_dump: `ALTER TABLE ONLY users ALTER COLUMN id SET DEFAULT nextval(...)` makes it auto-increment.
        if rest.first().is_some_and(|t| t.is("ALTER")) {
            let column = rest
                .iter()
                .position(|t| t.is("COLUMN"))
                .and_then(|i| rest.get(i + 1))
                .and_then(Token::name);
            let serial = rest.iter().any(|t| t.is("nextval"));
            if let (Some(column), true) = (column, serial) {
                if let Some(column) = self.state.tables[index].column_mut(column) {
                    column.auto_increment = true;
                }
                return true;
            }
            return rest.iter().any(|t| t.is("OWNER"));
        }
        if rest.first().is_some_and(|t| t.is("OWNER")) {
            return true;
        }
        if !rest.first().is_some_and(|t| t.is("ADD")) {
            return false;
        }
        match constraint(&mut self.state.tables[index], &rest[1..], &origin, self.default.as_deref()) {
            Item::Added => true,
            Item::Unread(reason) => {
                self.unresolved(tokens, reason);
                true
            }
            Item::Column => false,
        }
    }

    /// `INSERT INTO migrations ...`: the names of the migrations the dump holds.
    fn insert(&mut self, tokens: &[Token]) -> bool {
        let mut at = 2;
        let into = object(tokens, &mut at);
        if !into.is_some_and(|into| into.name.eq_ignore_ascii_case(MIGRATIONS_TABLE)) {
            return false;
        }
        for token in &tokens[at..] {
            if token.kind == Kind::String {
                self.migrations.insert(token.text.clone());
            }
        }
        true
    }
}

/// A MySQL table's options after its definition (`ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COMMENT='...'`): only its
/// comment, which a migration writes; the engine and character set are the server's defaults.
fn tail_options(tokens: &[Token], at: usize) -> Vec<(String, String)> {
    let rest = &tokens[at.min(tokens.len())..];
    rest.iter()
        .position(|t| t.is("COMMENT"))
        .and_then(|i| rest.get(i + 2).or(rest.get(i + 1)).filter(|t| t.kind == Kind::String))
        .map(|comment| vec![("comment".to_owned(), comment.text.clone())])
        .unwrap_or_default()
}

/// Reads a schema dump into a state of its tables, and the migrations it holds.
pub fn read(source: &str, path: &str) -> (State, Dump) {
    let mut migrations = BTreeSet::new();
    let source = copy_blocks(source, &mut migrations);
    let statements = statements(tokenize(&source));
    let mut reader = Reader {
        path,
        state: State::default(),
        migrations,
        default: default_schema(&statements),
    };
    for statement in statements {
        reader.statement(&statement);
    }
    let migrations = reader.migrations;
    (reader.state, Dump { migrations })
}

#[cfg(test)]
mod tests;

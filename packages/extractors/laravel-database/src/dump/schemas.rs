//! The schema a dump's tables are in: the default one, whose tables are shown, and the statements about another's.

use super::*;

/// PostgreSQL's default schema, which a dump's tables are in unless it says otherwise.
const PUBLIC_SCHEMA: &str = "public";
/// Why a statement about a table in another schema than the dump's default isn't read: its tables would share their
/// IDs with the default schema's of the same names.
const OTHER_SCHEMA: &str = "a table in a schema other than the dump's default, which Projections doesn't show";

impl Reader<'_> {
    /// A table's name, when it is in the default schema; otherwise the statement is listed, and `None`.
    pub(super) fn local(&mut self, tokens: &[Token], object: Object) -> Option<String> {
        let name = object.local(self.default.as_deref());
        if name.is_none() {
            self.unresolved(tokens, OTHER_SCHEMA);
        }
        name
    }
}

/// The table a `CREATE TABLE` creates, as written, and where its definition starts.
pub(super) fn created(tokens: &[Token]) -> Option<(Object, usize)> {
    if !(tokens.first()?.is("CREATE") && tokens.get(1)?.is("TABLE")) {
        return None;
    }
    let mut at = 2;
    if tokens.get(at).is_some_and(|t| t.is("IF")) {
        at += 3;
    }
    let name = object(tokens, &mut at)?;
    Some((name, at))
}

/// The schema whose tables a dump shows, which Laravel's own schema dump has them in: PostgreSQL's `public` when a
/// table is there, else the only schema every table is qualified with. Another schema's tables are listed as not
/// applied rather than conflated with the default schema's of the same names.
pub(super) fn default_schema(statements: &[Vec<Token>]) -> Option<String> {
    let mut schemas = BTreeSet::new();
    let mut unqualified = false;
    for (table, _) in statements.iter().filter_map(|statement| created(statement)) {
        match table.schema {
            Some(schema) => {
                schemas.insert(schema.to_ascii_lowercase());
            }
            None => unqualified = true,
        }
    }
    if schemas.contains(PUBLIC_SCHEMA) {
        return Some(PUBLIC_SCHEMA.to_owned());
    }
    match (unqualified, schemas.len()) {
        (false, 1) => schemas.pop_first(),
        _ => None,
    }
}

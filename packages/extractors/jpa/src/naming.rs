//! Physical names: what the database calls the tables and columns JPA names.
//!
//! [`Naming::jpa`] keeps JPA's names as they are, as Hibernate's default physical naming strategy does: the entity name
//! for a table, the attribute name for a column. [`Naming::spring_boot`] follows Spring Boot's defaults: Hibernate's
//! `CamelCaseToUnderscoresNamingStrategy` (`PhysicalNamingStrategySnakeCaseImpl` in Hibernate 7) for every name,
//! explicit ones included, and `SpringImplicitNamingStrategy`'s join table names. Quoted names are kept as written
//! either way. A team's own strategy, as a `PhysicalNamingStrategy` of its own applies it, is one of these with the
//! tables, columns, namespaces or join tables named its way. As in Hibernate, the table naming applies to every table,
//! a join table's implicit name included.

use anyhow::{Result, bail};
use serde_json::Value;
use std::rc::Rc;

/// How a logical name becomes a physical one.
type Physical = dyn Fn(&str) -> String;

/// How a join table is named by default, from its owning table, the owning attribute and the other table.
type JoinTable = dyn Fn(&str, &str, &str) -> String;

/// The `inputs.naming` value of [`Naming::jpa`].
pub const NAMING_JPA: &str = "jpa";
/// The `inputs.naming` value of [`Naming::spring_boot`].
pub const NAMING_SPRING_BOOT: &str = "spring-boot";

/// A physical naming strategy: the physical name of each table, column and namespace (schema or catalog) JPA names,
/// and a join table's default name. A quoted name never reaches it: it is kept as written.
#[derive(Clone)]
pub struct Naming {
    name: String,
    tables: Rc<Physical>,
    columns: Rc<Physical>,
    namespaces: Rc<Physical>,
    join_tables: Rc<JoinTable>,
}

/// A name in quotes (`"\"Order\""` or `` "`Order`" ``), without them.
fn unquoted(name: &str) -> Option<&str> {
    let quoted = |open: char, close: char| name.strip_prefix(open).and_then(|rest| rest.strip_suffix(close));
    quoted('"', '"').or_else(|| quoted('`', '`'))
}

/// `logical`'s physical name by `physical`, unless it is quoted.
fn physical(logical: &str, physical: &Physical) -> String {
    match unquoted(logical) {
        Some(name) => name.to_owned(),
        None => physical(logical),
    }
}

fn underscore_before(before: char, current: char, after: char) -> bool {
    (before.is_lowercase() || before.is_ascii_digit()) && current.is_uppercase() && (after.is_lowercase() || after.is_ascii_digit())
}

/// `orderLine` as `order_line`, as Hibernate's snake-case strategy converts it:
/// dots become underscores, an underscore goes before an uppercase letter between
/// lowercase letters or digits, and the result is lowercased.
pub fn snake_case(name: &str) -> String {
    let chars: Vec<char> = name.replace('.', "_").chars().collect();
    let mut result = String::new();
    for (index, c) in chars.iter().enumerate() {
        if index > 0 && index + 1 < chars.len() && underscore_before(chars[index - 1], *c, chars[index + 1]) {
            result.push('_');
        }
        result.push(*c);
    }
    result.to_lowercase()
}

impl Naming {
    /// JPA's names, as Hibernate's default physical naming strategy keeps them; a join table is
    /// `<owning table>_<other table>`.
    pub fn jpa() -> Self {
        let same: Rc<Physical> = Rc::new(str::to_owned);
        Naming {
            name: NAMING_JPA.to_owned(),
            tables: same.clone(),
            columns: same.clone(),
            namespaces: same,
            join_tables: Rc::new(|owner, _, target| format!("{owner}_{target}")),
        }
    }

    /// Spring Boot's: every name in snake case; a join table is `<owning table>_<attribute>`.
    pub fn spring_boot() -> Self {
        let snake: Rc<Physical> = Rc::new(snake_case);
        Naming {
            name: NAMING_SPRING_BOOT.to_owned(),
            tables: snake.clone(),
            columns: snake.clone(),
            namespaces: snake,
            join_tables: Rc::new(|owner, attribute, _| format!("{owner}_{attribute}")),
        }
    }

    /// The strategy `inputs.naming` names: [`NAMING_JPA`] (the default) or [`NAMING_SPRING_BOOT`].
    pub fn from_input(value: Option<&Value>) -> Result<Self> {
        match value.map(|value| value.as_str()) {
            None | Some(Some(NAMING_JPA)) => Ok(Naming::jpa()),
            Some(Some(NAMING_SPRING_BOOT)) => Ok(Naming::spring_boot()),
            _ => bail!("inputs.naming must be \"{NAMING_JPA}\" or \"{NAMING_SPRING_BOOT}\""),
        }
    }

    /// Its name, which the extraction's `metadata.naming` reports.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// This strategy named `name`.
    pub fn named(mut self, name: &str) -> Self {
        name.clone_into(&mut self.name);
        self
    }

    /// This strategy with each table's physical name by `table` (from its logical name: `@Table`'s, a join or
    /// collection table's, else the entity name).
    pub fn tables(mut self, table: impl Fn(&str) -> String + 'static) -> Self {
        self.tables = Rc::new(table);
        self
    }

    /// This strategy with each column's physical name by `column`.
    pub fn columns(mut self, column: impl Fn(&str) -> String + 'static) -> Self {
        self.columns = Rc::new(column);
        self
    }

    /// This strategy with each schema's and catalog's physical name by `namespace`.
    pub fn namespaces(mut self, namespace: impl Fn(&str) -> String + 'static) -> Self {
        self.namespaces = Rc::new(namespace);
        self
    }

    /// This strategy with a join table's implicit name by `join_table`, from the owning table's and the other table's
    /// physical names and the owning attribute's: `(owner, attribute, target)`, as Hibernate's implicit naming strategy
    /// names it. Its physical name is then the strategy's table name for it ([`Naming::join_table`]).
    pub fn join_tables(mut self, join_table: impl Fn(&str, &str, &str) -> String + 'static) -> Self {
        self.join_tables = Rc::new(join_table);
        self
    }

    /// A table's physical name.
    pub fn table(&self, logical: &str) -> String {
        physical(logical, &*self.tables)
    }

    /// A column's physical name.
    pub fn column(&self, logical: &str) -> String {
        physical(logical, &*self.columns)
    }

    /// A schema's or catalog's physical name.
    pub fn namespace(&self, logical: &str) -> String {
        physical(logical, &*self.namespaces)
    }

    /// A join table's default physical name: the strategy's table name ([`Naming::table`]) for its implicit name, as
    /// Hibernate applies a physical naming strategy to every table. The implicit name is built from the owning and
    /// other tables' physical names, so a strategy that prefixes table names prefixes a join table's again
    /// (`shop_shop_order_shop_product`), as Hibernate does.
    pub fn join_table(&self, owner: &str, attribute: &str, target: &str) -> String {
        self.table(&(self.join_tables)(owner, attribute, target))
    }
}

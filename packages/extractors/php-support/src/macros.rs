//! A team's macros: methods a Laravel application adds to the router or the Blueprint with `Route::macro` or
//! `Blueprint::macro`, which only running the application would define. A reader that meets a call to a method it
//! doesn't know looks it up here, and reads the PHP the macro expands to in its place, as if written at the call.

use crate::Literal;
use std::collections::BTreeMap;

/// One call to a macro, as the reader met it. A call that spreads its arguments (`...$options`) isn't one: the reader
/// lists it as unresolved, since which argument is which isn't known.
pub struct MacroCall<'a> {
    /// The method's name, as written.
    pub name: &'a str,
    /// Each argument's PHP source, as written and in order: `'price'`, `$name`, `[8, 2]`.
    pub arguments: Vec<String>,
    /// Each argument's name when it is passed by name (`controller: TicketController::class`), else `None`.
    pub names: Vec<Option<String>>,
    /// Each argument's literal value, when it has one the reader can evaluate.
    pub literals: Vec<Option<Literal>>,
}

impl MacroCall<'_> {
    /// Which argument is the macro's parameter `name`, the one at `index` in its signature, as PHP binds them: the
    /// argument passed by that name, or else the positional one at `index`.
    pub fn position(&self, index: usize, name: &str) -> Option<usize> {
        let named = self.names.iter().position(|given| given.as_deref() == Some(name));
        named.or_else(|| self.names.get(index).filter(|given| given.is_none()).map(|_| index))
    }

    /// The PHP source of the macro's parameter `name`, the one at `index` in its signature ([`MacroCall::position`]).
    pub fn argument(&self, index: usize, name: &str) -> Option<&str> {
        self.arguments.get(self.position(index, name)?).map(String::as_str)
    }

    /// The macro's parameter `name`, the one at `index` in its signature, as text: a string or number written
    /// literally, or a variable the reader knows.
    pub fn text(&self, index: usize, name: &str) -> Option<String> {
        self.literals.get(self.position(index, name)?)?.as_ref()?.to_text()
    }
}

/// How a macro expands: the PHP statements a call stands for, or why it can't be expanded.
type Expand = dyn Fn(&MacroCall) -> Result<String, String>;

/// A macro: what a call to it expands to.
pub struct Macro(Box<Expand>);

impl Macro {
    /// A macro that `expand` expands. Its PHP is statements (`Route::get('/up', HealthController::class);`), read
    /// where the call is, in the call's group or with the call's Blueprint as `$table`; an error is listed as the call's
    /// unresolved reason.
    pub fn new(expand: impl Fn(&MacroCall) -> Result<String, String> + 'static) -> Self {
        Macro(Box::new(expand))
    }

    /// The PHP `call` expands to, as a file the reader parses.
    pub fn expand(&self, call: &MacroCall) -> Result<String, String> {
        (self.0)(call).map(|source| format!("<?php\n{source}\n"))
    }
}

/// The macros a reader knows, by name. PHP finds a macro by its exact name, as Laravel's `Macroable` does.
#[derive(Default)]
pub struct Macros(BTreeMap<String, Macro>);

impl Macros {
    /// Defines the macro `name`, replacing one of that name.
    pub fn define(&mut self, name: &str, expand: Macro) {
        self.0.insert(name.to_owned(), expand);
    }

    /// The macro named `name`.
    pub fn get(&self, name: &str) -> Option<&Macro> {
        self.0.get(name)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

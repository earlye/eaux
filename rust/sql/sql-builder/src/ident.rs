use std::borrow::Cow;

use crate::error::{Error, Result};
use crate::expr::{Expr, Node};
use crate::select::Table;

/// The name of a table, a column, an index, an alias or a common table expression.
///
/// A name is always rendered inside double quotes, with each double quote in it doubled, so
/// every name is safe except the empty name and a name that contains a NUL byte. A dot is an
/// ordinary character: `metrics.health_projections` is one name, not a schema and a table.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ident(Cow<'static, str>);

const fn check(name: &str) -> Result<()> {
    let bytes = name.as_bytes();
    if bytes.is_empty() {
        return Err(Error::EmptyIdentifier);
    }
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0 {
            return Err(Error::NulInIdentifier);
        }
        i += 1;
    }
    Ok(())
}

impl Ident {
    /// Checks a name that arrives at run time.
    pub fn new(name: impl Into<String>) -> Result<Self> {
        let name = name.into();
        match check(&name) {
            Ok(()) => Ok(Self(Cow::Owned(name))),
            Err(e) => Err(e),
        }
    }

    /// Checks a name that is written in the source.
    ///
    /// In a `const` item, a bad name fails the build. The [`ident!`](crate::ident) macro puts
    /// any call in such a position.
    ///
    /// # Panics
    ///
    /// Panics on a bad name when it is called at run time.
    pub const fn from_static(name: &'static str) -> Self {
        match check(name) {
            Ok(()) => Self(Cow::Borrowed(name)),
            Err(Error::EmptyIdentifier) => panic!("an identifier must not be empty"),
            Err(_) => panic!("an identifier must not contain a NUL byte"),
        }
    }

    /// The name as it was given, without quotes.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// This table under another name, as in `FROM "es_events" AS "e"`.
    pub fn alias(&self, alias: impl Into<Ident>) -> Table {
        Table {
            name: self.clone(),
            alias: Some(alias.into()),
        }
    }

    /// A column of this table or alias, as in `"e"."id"`.
    pub fn col(&self, column: impl Into<Ident>) -> Expr {
        Expr::new(Node::Column {
            qualifier: Some(self.clone()),
            name: column.into(),
        })
    }
}

impl From<&Ident> for Ident {
    fn from(ident: &Ident) -> Self {
        ident.clone()
    }
}

/// An [`Ident`] from a string literal, checked when the crate that uses it is compiled.
///
/// ```
/// use eaux_sql_builder::{Ident, ident};
/// let events: Ident = ident!("es_events");
/// assert_eq!(events.as_str(), "es_events");
/// ```
///
/// A bad name does not compile:
///
/// ```compile_fail
/// let empty = eaux_sql_builder::ident!("");
/// ```
#[macro_export]
macro_rules! ident {
    ($name:expr) => {
        const { $crate::Ident::from_static($name) }
    };
}

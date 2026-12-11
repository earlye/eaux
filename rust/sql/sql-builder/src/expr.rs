use std::sync::Arc;

use crate::ident::Ident;
use crate::select::Query;
use crate::value::Value;

/// One parameter of a statement: a value that the statement binds instead of writing it into
/// its text.
///
/// The builder gives each parameter a number when it renders the statement. A clone of a
/// `Param` is the same parameter, so a caller who wants one value in two places makes one
/// `Param` and uses it, or a clone of it, in both. The statement then holds one placeholder
/// number and one value for it.
#[derive(Debug, Clone)]
pub struct Param(pub(crate) Arc<Value>);

impl Param {
    pub fn value(&self) -> &Value {
        &self.0
    }
}

/// Makes a parameter that can be used in several places. See [`val`] for the common case of a
/// value that is used once.
pub fn param(value: impl Into<Value>) -> Param {
    Param(Arc::new(value.into()))
}

/// An expression: a column, a parameter, a literal, or a combination of them.
///
/// An expression is an ordinary value. It can be built in one place, cloned, combined at run
/// time, and used in more than one statement. It carries its own parameters.
#[derive(Debug, Clone)]
pub struct Expr {
    pub(crate) node: Node,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum BinaryOp {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
}

#[derive(Debug, Clone)]
pub(crate) enum Node {
    Column {
        qualifier: Option<Ident>,
        name: Ident,
    },
    Excluded(Ident),
    Param(Param),
    Int(i64),
    Text(String),
    Null,
    CountAll,
    Substr(Box<[Expr; 3]>),
    Binary {
        left: Box<Expr>,
        op: BinaryOp,
        right: Box<Expr>,
    },
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    IsNull(Box<Expr>),
    In {
        value: Box<Expr>,
        query: Box<Query>,
    },
    Exists {
        negated: bool,
        query: Box<Query>,
    },
}

impl Expr {
    pub(crate) fn new(node: Node) -> Self {
        Self { node }
    }

    fn binary(self, op: BinaryOp, right: impl Into<Expr>) -> Expr {
        Expr::new(Node::Binary {
            left: Box::new(self),
            op,
            right: Box::new(right.into()),
        })
    }

    /// `self = right`
    pub fn eq(self, right: impl Into<Expr>) -> Expr {
        self.binary(BinaryOp::Eq, right)
    }

    /// `self < right`
    pub fn lt(self, right: impl Into<Expr>) -> Expr {
        self.binary(BinaryOp::Lt, right)
    }

    /// `self <= right`
    pub fn le(self, right: impl Into<Expr>) -> Expr {
        self.binary(BinaryOp::Le, right)
    }

    /// `self > right`
    pub fn gt(self, right: impl Into<Expr>) -> Expr {
        self.binary(BinaryOp::Gt, right)
    }

    /// `self >= right`
    pub fn ge(self, right: impl Into<Expr>) -> Expr {
        self.binary(BinaryOp::Ge, right)
    }

    /// `self + right`
    pub fn plus(self, right: impl Into<Expr>) -> Expr {
        self.binary(BinaryOp::Plus, right)
    }

    /// `self - right`
    pub fn minus(self, right: impl Into<Expr>) -> Expr {
        self.binary(BinaryOp::Minus, right)
    }

    /// `self AND right`
    pub fn and(self, right: impl Into<Expr>) -> Expr {
        let mut terms = match self.node {
            Node::And(terms) => terms,
            node => vec![Expr::new(node)],
        };
        match right.into().node {
            Node::And(more) => terms.extend(more),
            node => terms.push(Expr::new(node)),
        }
        Expr::new(Node::And(terms))
    }

    /// `self AND right` if `right` is set, and `self` unchanged if it is not.
    pub fn and_opt(self, right: Option<impl Into<Expr>>) -> Expr {
        match right {
            Some(right) => self.and(right),
            None => self,
        }
    }

    /// `self OR right`
    pub fn or(self, right: impl Into<Expr>) -> Expr {
        let mut terms = match self.node {
            Node::Or(terms) => terms,
            node => vec![Expr::new(node)],
        };
        match right.into().node {
            Node::Or(more) => terms.extend(more),
            node => terms.push(Expr::new(node)),
        }
        Expr::new(Node::Or(terms))
    }

    /// `self IS NULL`
    pub fn is_null(self) -> Expr {
        Expr::new(Node::IsNull(Box::new(self)))
    }

    /// `self IN (query)`
    pub fn in_(self, query: impl Into<Query>) -> Expr {
        Expr::new(Node::In {
            value: Box::new(self),
            query: Box::new(query.into()),
        })
    }

    /// Sorts by this expression, ascending, with `ASC` written out.
    pub fn asc(self) -> OrderTerm {
        self.order(Direction::Asc)
    }

    /// Sorts by this expression, descending.
    pub fn desc(self) -> OrderTerm {
        self.order(Direction::Desc)
    }

    /// Sorts by this expression in a direction that is chosen at run time.
    pub fn order(self, direction: Direction) -> OrderTerm {
        OrderTerm {
            expr: self,
            direction: Some(direction),
        }
    }
}

impl From<Ident> for Expr {
    fn from(name: Ident) -> Self {
        col(name)
    }
}

impl From<&Ident> for Expr {
    fn from(name: &Ident) -> Self {
        col(name)
    }
}

impl From<Param> for Expr {
    fn from(param: Param) -> Self {
        Expr::new(Node::Param(param))
    }
}

impl From<&Param> for Expr {
    fn from(param: &Param) -> Self {
        Expr::new(Node::Param(param.clone()))
    }
}

/// A column by its bare name. [`Ident::col`] makes a column that is qualified by a table.
pub fn col(name: impl Into<Ident>) -> Expr {
    Expr::new(Node::Column {
        qualifier: None,
        name: name.into(),
    })
}

/// A value from the caller, bound as a parameter of its own.
pub fn val(value: impl Into<Value>) -> Expr {
    param(value).into()
}

/// An integer that is written into the text of the statement instead of being bound.
pub fn int_literal(value: i64) -> Expr {
    Expr::new(Node::Int(value))
}

/// A string that is written into the text of the statement instead of being bound. The builder
/// writes it inside single quotes and doubles each single quote in it.
///
/// A NUL byte is written as it is. Some drivers end the text of a statement at a NUL byte, and
/// with such a driver the statement fails to prepare. Bind a text that can contain a NUL byte
/// with [`val`] instead.
pub fn text_literal(value: impl Into<String>) -> Expr {
    Expr::new(Node::Text(value.into()))
}

/// The literal `NULL`.
pub fn null() -> Expr {
    Expr::new(Node::Null)
}

/// `count(*)`
pub fn count_all() -> Expr {
    Expr::new(Node::CountAll)
}

/// `substr(value, start, length)`
pub fn substr(value: impl Into<Expr>, start: impl Into<Expr>, length: impl Into<Expr>) -> Expr {
    Expr::new(Node::Substr(Box::new([
        value.into(),
        start.into(),
        length.into(),
    ])))
}

/// `excluded.column`: in the `DO UPDATE` part of an insert, the value that the insert tried to
/// write.
pub fn excluded(column: impl Into<Ident>) -> Expr {
    Expr::new(Node::Excluded(column.into()))
}

/// `NOT (condition)`
pub fn not(condition: impl Into<Expr>) -> Expr {
    Expr::new(Node::Not(Box::new(condition.into())))
}

/// `EXISTS (query)`
pub fn exists(query: impl Into<Query>) -> Expr {
    Expr::new(Node::Exists {
        negated: false,
        query: Box::new(query.into()),
    })
}

/// `NOT EXISTS (query)`
pub fn not_exists(query: impl Into<Query>) -> Expr {
    Expr::new(Node::Exists {
        negated: true,
        query: Box::new(query.into()),
    })
}

/// Joins the conditions with `AND`. Returns `None` when there are none, which
/// [`where_opt`](crate::Select::where_opt) takes as "no `WHERE` clause".
pub fn all_of(conditions: impl IntoIterator<Item = Expr>) -> Option<Expr> {
    conditions.into_iter().reduce(Expr::and)
}

/// Joins the conditions with `OR`. Returns `None` when there are none.
pub fn any_of(conditions: impl IntoIterator<Item = Expr>) -> Option<Expr> {
    conditions.into_iter().reduce(Expr::or)
}

/// The direction of a sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Asc,
    Desc,
}

/// One entry of an `ORDER BY` list. A bare column or expression converts into an entry with no
/// direction written, which sorts ascending.
#[derive(Debug, Clone)]
pub struct OrderTerm {
    pub(crate) expr: Expr,
    pub(crate) direction: Option<Direction>,
}

impl From<Expr> for OrderTerm {
    fn from(expr: Expr) -> Self {
        OrderTerm {
            expr,
            direction: None,
        }
    }
}

impl From<Ident> for OrderTerm {
    fn from(name: Ident) -> Self {
        col(name).into()
    }
}

impl From<&Ident> for OrderTerm {
    fn from(name: &Ident) -> Self {
        col(name).into()
    }
}

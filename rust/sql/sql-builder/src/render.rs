use std::fmt::Write;
use std::sync::Arc;

use crate::expr::{BinaryOp, Direction, Expr, Node, OrderTerm, Param};
use crate::ident::Ident;
use crate::value::Value;

/// A syntax tree that can be written as text: a whole statement, or a part of one such as a
/// select or a `WITH` clause.
pub(crate) trait Render {
    fn render(&self, out: &mut Renderer);
}

// Binding strength, weakest first. An operand is put in parentheses when it binds more weakly
// than its position requires.
const OR: u8 = 1;
const AND: u8 = 2;
const NOT: u8 = 3;
const COMPARISON: u8 = 4;
const ADDITIVE: u8 = 5;
const ATOM: u8 = 6;

fn strength(node: &Node) -> u8 {
    match node {
        Node::Or(_) => OR,
        Node::And(_) => AND,
        Node::Not(_) | Node::Exists { negated: true, .. } => NOT,
        Node::IsNull(_) | Node::In { .. } => COMPARISON,
        Node::Binary { op, .. } => match op {
            BinaryOp::Plus | BinaryOp::Minus => ADDITIVE,
            _ => COMPARISON,
        },
        _ => ATOM,
    }
}

/// Writes the text of one statement and collects its parameters in the order in which they
/// first appear.
#[derive(Default)]
pub(crate) struct Renderer {
    sql: String,
    params: Vec<Param>,
}

impl Renderer {
    pub(crate) fn push(&mut self, text: &str) {
        self.sql.push_str(text);
    }

    /// Writes `text` between two `quote` characters, with each `quote` inside it doubled.
    fn quoted(&mut self, text: &str, quote: char) {
        self.sql.push(quote);
        for c in text.chars() {
            if c == quote {
                self.sql.push(quote);
            }
            self.sql.push(c);
        }
        self.sql.push(quote);
    }

    pub(crate) fn ident(&mut self, ident: &Ident) {
        self.quoted(ident.as_str(), '"');
    }

    pub(crate) fn idents(&mut self, idents: &[Ident]) {
        self.list(idents, |out, ident| out.ident(ident));
    }

    pub(crate) fn list<T>(&mut self, items: &[T], mut each: impl FnMut(&mut Self, &T)) {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.push(", ");
            }
            each(self, item);
        }
    }

    fn param(&mut self, param: &Param) {
        let position = self
            .params
            .iter()
            .position(|known| Arc::ptr_eq(&known.0, &param.0));
        let number = match position {
            Some(position) => position + 1,
            None => {
                self.params.push(param.clone());
                self.params.len()
            }
        };
        let _ = write!(self.sql, "?{number}");
    }

    pub(crate) fn exprs(&mut self, exprs: &[Expr]) {
        self.list(exprs, |out, expr| out.expr(expr));
    }

    /// An expression in a position where nothing else can bind to it, such as an entry of a
    /// list.
    pub(crate) fn expr(&mut self, expr: &Expr) {
        self.operand(expr, 0);
    }

    fn operand(&mut self, expr: &Expr, required: u8) {
        if strength(&expr.node) < required {
            self.push("(");
            self.node(&expr.node);
            self.push(")");
        } else {
            self.node(&expr.node);
        }
    }

    fn joined(&mut self, terms: &[Expr], separator: &str) {
        for (i, term) in terms.iter().enumerate() {
            if i > 0 {
                self.push(separator);
            }
            // NOT is the weakest strength that goes without parentheses, so an OR inside an
            // AND and an AND inside an OR are both written in parentheses.
            self.operand(term, NOT);
        }
    }

    fn node(&mut self, node: &Node) {
        match node {
            Node::Column { qualifier, name } => {
                if let Some(qualifier) = qualifier {
                    self.ident(qualifier);
                    self.push(".");
                }
                self.ident(name);
            }
            Node::Excluded(name) => {
                self.push("excluded.");
                self.ident(name);
            }
            Node::Param(param) => self.param(param),
            Node::Int(value) => {
                let _ = write!(self.sql, "{value}");
            }
            Node::Text(text) => self.quoted(text, '\''),
            Node::Null => self.push("NULL"),
            Node::CountAll => self.push("count(*)"),
            Node::Substr(arguments) => {
                self.push("substr(");
                self.exprs(arguments.as_slice());
                self.push(")");
            }
            Node::Binary { left, op, right } => {
                let (symbol, left_strength, right_strength) = match op {
                    BinaryOp::Eq => (" = ", ADDITIVE, ADDITIVE),
                    BinaryOp::Lt => (" < ", ADDITIVE, ADDITIVE),
                    BinaryOp::Le => (" <= ", ADDITIVE, ADDITIVE),
                    BinaryOp::Gt => (" > ", ADDITIVE, ADDITIVE),
                    BinaryOp::Ge => (" >= ", ADDITIVE, ADDITIVE),
                    BinaryOp::Plus => (" + ", ADDITIVE, ATOM),
                    BinaryOp::Minus => (" - ", ADDITIVE, ATOM),
                };
                self.operand(left, left_strength);
                self.push(symbol);
                self.operand(right, right_strength);
            }
            Node::And(terms) => self.joined(terms, " AND "),
            Node::Or(terms) => self.joined(terms, " OR "),
            Node::Not(inner) => {
                self.push("NOT (");
                self.expr(inner);
                self.push(")");
            }
            Node::IsNull(inner) => {
                self.operand(inner, ADDITIVE);
                self.push(" IS NULL");
            }
            Node::In { value, query } => {
                self.operand(value, ADDITIVE);
                self.push(" IN (");
                query.0.render(self);
                self.push(")");
            }
            Node::Exists { negated, query } => {
                self.push(if *negated { "NOT EXISTS (" } else { "EXISTS (" });
                query.0.render(self);
                self.push(")");
            }
        }
    }

    /// ` WHERE filter`, or nothing when there is no filter.
    pub(crate) fn where_clause(&mut self, filter: Option<&Expr>) {
        if let Some(filter) = filter {
            self.push(" WHERE ");
            self.expr(filter);
        }
    }

    /// ` RETURNING columns`, or nothing when the list is empty.
    pub(crate) fn returning(&mut self, columns: &[Expr]) {
        if !columns.is_empty() {
            self.push(" RETURNING ");
            self.exprs(columns);
        }
    }

    /// The list of a `SET`: `column = value, ...`.
    pub(crate) fn sets(&mut self, sets: &[(Ident, Expr)]) {
        self.list(sets, |out, (column, value)| {
            out.ident(column);
            out.push(" = ");
            out.expr(value);
        });
    }

    pub(crate) fn order_by(&mut self, terms: &[OrderTerm]) {
        self.list(terms, |out, term| {
            out.expr(&term.expr);
            match term.direction {
                Some(Direction::Asc) => out.push(" ASC"),
                Some(Direction::Desc) => out.push(" DESC"),
                None => {}
            }
        });
    }
}

/// Renders `ast`, then drops it, then takes the values out of the parameters. Dropping the tree
/// first leaves each value with one owner, so a value moves out without a copy unless the
/// caller still holds a clone of its [`Param`] or of a fragment that contains it.
pub(crate) fn finish(ast: impl Render) -> (String, Vec<Value>) {
    let mut out = Renderer::default();
    ast.render(&mut out);
    drop(ast);
    let values = out
        .params
        .into_iter()
        .map(|param| Arc::try_unwrap(param.0).unwrap_or_else(|shared| (*shared).clone()))
        .collect();
    (out.sql, values)
}

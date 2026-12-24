//! Parses a `format!` string into literal pieces and fields.

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ArgRef {
    /// `{}`: the next positional argument.
    Next,
    /// `{2}`
    Index(usize),
    /// `{name}`: a named argument, or a variable in scope.
    Name(String),
}

#[derive(Debug, PartialEq, Eq, Default)]
pub struct Spec {
    pub fill: Option<char>,
    pub align: Option<Align>,
    pub zero: bool,
    pub width: usize,
    pub precision: Option<usize>,
    pub hex: bool,
}

impl Spec {
    /// Whether the field can need padding.
    pub fn padded(&self) -> bool {
        self.width > 0
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Piece {
    Literal(String),
    Field { arg: ArgRef, spec: Spec },
}

pub fn parse(text: &str) -> Result<Vec<Piece>, String> {
    let mut pieces = Vec::new();
    let mut literal = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                literal.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                literal.push('}');
            }
            '}' => return Err("unmatched `}` in format string".into()),
            '{' => {
                let mut arg = String::new();
                while let Some(&c) = chars.peek() {
                    if c == ':' || c == '}' {
                        break;
                    }
                    arg.push(c);
                    chars.next();
                }
                let mut spec = Spec::default();
                if chars.peek() == Some(&':') {
                    chars.next();
                    // The fill can be `}` or `{`, so read it before looking for the end.
                    let mut ahead = chars.clone();
                    let first = ahead.next();
                    let second = ahead.next();
                    if let Some(align) = second.and_then(align_of) {
                        spec.fill = first;
                        spec.align = Some(align);
                        chars.next();
                        chars.next();
                    } else if let Some(align) = first.and_then(align_of) {
                        spec.align = Some(align);
                        chars.next();
                    }
                    let mut rest = String::new();
                    loop {
                        match chars.next() {
                            Some('}') => break,
                            Some(c) => rest.push(c),
                            None => return Err("unterminated `{` in format string".into()),
                        }
                    }
                    parse_tail(&rest, &mut spec)?;
                } else if chars.next() != Some('}') {
                    return Err("unterminated `{` in format string".into());
                }
                if !literal.is_empty() {
                    pieces.push(Piece::Literal(std::mem::take(&mut literal)));
                }
                pieces.push(Piece::Field {
                    arg: parse_arg(&arg)?,
                    spec,
                });
            }
            c => literal.push(c),
        }
    }
    if !literal.is_empty() {
        pieces.push(Piece::Literal(literal));
    }
    Ok(pieces)
}

fn align_of(c: char) -> Option<Align> {
    match c {
        '<' => Some(Align::Left),
        '^' => Some(Align::Center),
        '>' => Some(Align::Right),
        _ => None,
    }
}

fn parse_arg(arg: &str) -> Result<ArgRef, String> {
    if arg.is_empty() {
        Ok(ArgRef::Next)
    } else if arg.bytes().all(|b| b.is_ascii_digit()) {
        arg.parse()
            .map(ArgRef::Index)
            .map_err(|_| format!("argument index `{arg}` is too large"))
    } else {
        Ok(ArgRef::Name(arg.to_string()))
    }
}

/// `['0'][width]['.' precision]['x']`, what follows the fill and the alignment.
fn parse_tail(tail: &str, spec: &mut Spec) -> Result<(), String> {
    let unsupported = || {
        format!(
            "unsupported format spec `{tail}`: only fill, alignment, `0`, width, `.precision` \
             and `x` are supported"
        )
    };
    let mut rest = tail;
    if let Some(after) = rest.strip_prefix('0') {
        // `0$` is a width taken from argument 0, not the zero flag.
        if !after.starts_with('$') {
            spec.zero = true;
            rest = after;
        }
    }
    let number = |rest: &mut &str| -> Result<Option<usize>, String> {
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if end == 0 {
            return Ok(None);
        }
        // `format!` stores widths and precisions in 16 bits on newer compilers.
        let value: u16 = rest[..end]
            .parse()
            .map_err(|_| format!("width or precision `{}` is too large", &rest[..end]))?;
        *rest = &rest[end..];
        Ok(Some(value.into()))
    };
    spec.width = number(&mut rest)?.unwrap_or(0);
    if let Some(after) = rest.strip_prefix('.') {
        rest = after;
        spec.precision = Some(number(&mut rest)?.ok_or_else(unsupported)?);
    }
    if let Some(after) = rest.strip_prefix('x') {
        spec.hex = true;
        rest = after;
    }
    if !rest.is_empty() {
        return Err(unsupported());
    }
    if spec.hex && spec.precision.is_some() {
        return Err(unsupported());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec_of(text: &str) -> Spec {
        match parse(text).unwrap().pop().unwrap() {
            Piece::Field { spec, .. } => spec,
            other => panic!("not a field: {other:?}"),
        }
    }

    #[test]
    fn literals_and_escapes() {
        assert_eq!(parse("a{{b}}c").unwrap(), [Piece::Literal("a{b}c".into())]);
        assert_eq!(parse("").unwrap(), []);
    }

    #[test]
    fn full_spec() {
        assert_eq!(
            spec_of("{:→^012.3}"),
            Spec {
                fill: Some('→'),
                align: Some(Align::Center),
                zero: true,
                width: 12,
                precision: Some(3),
                hex: false,
            }
        );
        assert!(spec_of("{0:08x}").hex);
        assert_eq!(spec_of("{:}<5}").fill, Some('}'));
        assert_eq!(spec_of("{:0<5}").fill, Some('0'));
        assert!(!spec_of("{:0<5}").zero);
    }

    #[test]
    fn unsupported_specs_are_errors() {
        for text in [
            "{:?}",
            "{:#x}",
            "{:+}",
            "{:-}",
            "{:X}",
            "{:e}",
            "{:o}",
            "{:b}",
            "{:p}",
            "{:x?}",
            "{:w$}",
            "{:0$}",
            "{:1$}",
            "{:.*}",
            "{:.p$}",
            "{:.}",
            "{:.3x}",
            "{:99999}",
            "{:.99999}",
            "{:5 }",
        ] {
            assert!(parse(text).is_err(), "{text} parsed");
        }
    }

    #[test]
    fn broken_strings_are_errors() {
        for text in ["{", "}", "a}b", "{0", "{:5", "{:}<", "{{}"] {
            assert!(parse(text).is_err(), "{text} parsed");
        }
    }
}

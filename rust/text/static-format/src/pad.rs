//! Width, fill and alignment, as `core::fmt::Formatter` applies them.

#[derive(Debug, Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy)]
pub struct Pad {
    pub fill: char,
    pub align: Option<Align>,
    /// The `0` flag. It applies to numbers only.
    pub zero: bool,
    pub width: usize,
}

/// `sign` then `body`, padded to the width. Numbers align right by default, and with the `0`
/// flag the zeros go between the sign and the digits, whatever the fill and alignment say.
#[inline]
pub(crate) fn number(out: &mut String, pad: &Pad, sign: &str, body: &str) {
    // A number is ASCII, so its length in bytes is its width.
    let missing = pad.width.saturating_sub(sign.len() + body.len());
    if pad.zero {
        out.push_str(sign);
        out.extend(std::iter::repeat_n('0', missing));
        out.push_str(body);
        return;
    }
    let (before, after) = split(missing, pad.align.unwrap_or(Align::Right));
    out.extend(std::iter::repeat_n(pad.fill, before));
    out.push_str(sign);
    out.push_str(body);
    out.extend(std::iter::repeat_n(pad.fill, after));
}

/// A string, padded to the width in `char`s. Strings align left by default.
#[inline]
pub(crate) fn text(out: &mut String, pad: &Pad, text: &str) {
    let missing = pad.width.saturating_sub(text.chars().count());
    let (before, after) = split(missing, pad.align.unwrap_or(Align::Left));
    out.extend(std::iter::repeat_n(pad.fill, before));
    out.push_str(text);
    out.extend(std::iter::repeat_n(pad.fill, after));
}

#[inline]
fn split(missing: usize, align: Align) -> (usize, usize) {
    match align {
        Align::Left => (0, missing),
        Align::Right => (missing, 0),
        Align::Center => (missing / 2, missing.div_ceil(2)),
    }
}

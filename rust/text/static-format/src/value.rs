//! The types that can be formatted, one trait for each kind of spec, so that a spec which a
//! type does not support fails to compile.

use std::borrow::Cow;

use crate::float::{self, SHORTEST_LEN};
use crate::pad::{self, Pad};

/// `{}`
pub trait Display {
    fn display(&self, out: &mut String);
    fn display_padded(&self, out: &mut String, pad: &Pad);
}

/// `{:x}`
pub trait Hex {
    fn hex(&self, out: &mut String);
    fn hex_padded(&self, out: &mut String, pad: &Pad);
}

/// `{:.3}`
pub trait Precise {
    fn precise(&self, out: &mut String, precision: usize);
    fn precise_padded(&self, out: &mut String, precision: usize, pad: &Pad);
}

/// Room for the 32 hex digits of a `u128`.
pub(crate) const HEX_LEN: usize = 32;

pub(crate) fn hex_digits(mut value: u128, out: &mut [u8; HEX_LEN]) -> &str {
    let mut at = HEX_LEN;
    loop {
        at -= 1;
        out[at] = b"0123456789abcdef"[(value & 15) as usize];
        value >>= 4;
        if value == 0 {
            break;
        }
    }
    // SAFETY: only ASCII was written.
    unsafe { std::str::from_utf8_unchecked(&out[at..]) }
}

macro_rules! integer {
    ($($type:ty => $unsigned:ty),*) => {$(
        impl Display for $type {
            #[inline]
            fn display(&self, out: &mut String) {
                out.push_str(itoa::Buffer::new().format(*self));
            }

            #[inline]
            fn display_padded(&self, out: &mut String, pad: &Pad) {
                let mut buffer = itoa::Buffer::new();
                let text = buffer.format(*self);
                let (sign, digits) = text.split_at(usize::from(text.starts_with('-')));
                pad::number(out, pad, sign, digits);
            }
        }

        // A negative value shows the bits of its own width, as `format!` does.
        impl Hex for $type {
            #[inline]
            fn hex(&self, out: &mut String) {
                out.push_str(hex_digits((*self as $unsigned) as u128, &mut [0; HEX_LEN]));
            }

            #[inline]
            fn hex_padded(&self, out: &mut String, pad: &Pad) {
                let mut buffer = [0; HEX_LEN];
                let digits = hex_digits((*self as $unsigned) as u128, &mut buffer);
                pad::number(out, pad, "", digits);
            }
        }
    )*};
}

integer!(
    i8 => u8, i16 => u16, i32 => u32, i64 => u64, i128 => u128, isize => usize,
    u8 => u8, u16 => u16, u32 => u32, u64 => u64, u128 => u128, usize => usize
);

macro_rules! float {
    ($($type:ty => $shortest:ident),*) => {$(
        impl Display for $type {
            #[inline]
            fn display(&self, out: &mut String) {
                let mut buffer = [0; SHORTEST_LEN];
                let digits = float::$shortest(*self, &mut buffer);
                out.push_str(float::sign_of(f64::from(*self)));
                out.push_str(digits);
            }

            #[inline]
            fn display_padded(&self, out: &mut String, pad: &Pad) {
                let mut buffer = [0; SHORTEST_LEN];
                let digits = float::$shortest(*self, &mut buffer);
                pad::number(out, pad, float::sign_of(f64::from(*self)), digits);
            }
        }

        impl Precise for $type {
            #[inline]
            fn precise(&self, out: &mut String, precision: usize) {
                let value = f64::from(*self);
                float::with_fixed(value, precision, |digits| {
                    out.push_str(float::sign_of(value));
                    out.push_str(digits);
                });
            }

            #[inline]
            fn precise_padded(&self, out: &mut String, precision: usize, pad: &Pad) {
                let value = f64::from(*self);
                float::with_fixed(value, precision, |digits| {
                    pad::number(out, pad, float::sign_of(value), digits);
                });
            }
        }
    )*};
}

float!(f32 => shortest32, f64 => shortest64);

/// The first `precision` chars.
pub(crate) fn truncate(text: &str, precision: usize) -> &str {
    match text.char_indices().nth(precision) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

impl Display for str {
    #[inline]
    fn display(&self, out: &mut String) {
        out.push_str(self);
    }

    #[inline]
    fn display_padded(&self, out: &mut String, pad: &Pad) {
        pad::text(out, pad, self);
    }
}

impl Precise for str {
    #[inline]
    fn precise(&self, out: &mut String, precision: usize) {
        out.push_str(truncate(self, precision));
    }

    #[inline]
    fn precise_padded(&self, out: &mut String, precision: usize, pad: &Pad) {
        pad::text(out, pad, truncate(self, precision));
    }
}

/// `&T` and the owned string types format as what they point to.
macro_rules! forward {
    ($($type:ty),*) => {$(
        impl Display for $type {
            #[inline]
            fn display(&self, out: &mut String) {
                (**self).display(out);
            }

            #[inline]
            fn display_padded(&self, out: &mut String, pad: &Pad) {
                (**self).display_padded(out, pad);
            }
        }

        impl Precise for $type {
            #[inline]
            fn precise(&self, out: &mut String, precision: usize) {
                (**self).precise(out, precision);
            }

            #[inline]
            fn precise_padded(&self, out: &mut String, precision: usize, pad: &Pad) {
                (**self).precise_padded(out, precision, pad);
            }
        }
    )*};
}

forward!(String, Box<str>, Cow<'_, str>);

impl<T: Display + ?Sized> Display for &T {
    #[inline]
    fn display(&self, out: &mut String) {
        (**self).display(out);
    }

    #[inline]
    fn display_padded(&self, out: &mut String, pad: &Pad) {
        (**self).display_padded(out, pad);
    }
}

impl<T: Precise + ?Sized> Precise for &T {
    #[inline]
    fn precise(&self, out: &mut String, precision: usize) {
        (**self).precise(out, precision);
    }

    #[inline]
    fn precise_padded(&self, out: &mut String, precision: usize, pad: &Pad) {
        (**self).precise_padded(out, precision, pad);
    }
}

impl<T: Hex + ?Sized> Hex for &T {
    #[inline]
    fn hex(&self, out: &mut String) {
        (**self).hex(out);
    }

    #[inline]
    fn hex_padded(&self, out: &mut String, pad: &Pad) {
        (**self).hex_padded(out, pad);
    }
}

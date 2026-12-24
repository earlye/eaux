//! The crate's converters behind `core::fmt`'s traits, for `write!` and `format!`. A field
//! then costs the call through a function pointer plus this crate's conversion, which tells
//! the two costs apart in the benchmark.

use std::fmt::{Display, Formatter, LowerHex, Result};

use crate::float::{self, SHORTEST_LEN};
use crate::value::{HEX_LEN, hex_digits};

/// Formats the value with this crate's conversion instead of `core`'s.
#[derive(Debug, Clone, Copy)]
pub struct Direct<T>(pub T);

macro_rules! integer {
    ($($type:ty => $unsigned:ty),*) => {$(
        impl Display for Direct<$type> {
            fn fmt(&self, f: &mut Formatter<'_>) -> Result {
                let mut buffer = itoa::Buffer::new();
                let text = buffer.format(self.0);
                let negative = text.starts_with('-');
                f.pad_integral(!negative, "", &text[usize::from(negative)..])
            }
        }

        impl LowerHex for Direct<$type> {
            fn fmt(&self, f: &mut Formatter<'_>) -> Result {
                let mut buffer = [0; HEX_LEN];
                f.pad_integral(true, "0x", hex_digits((self.0 as $unsigned) as u128, &mut buffer))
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
        impl Display for Direct<$type> {
            fn fmt(&self, f: &mut Formatter<'_>) -> Result {
                let value = f64::from(self.0);
                // `core` writes no sign for a NaN, but `pad_integral` adds the `+` of `{:+}`.
                if value.is_nan() {
                    return Display::fmt(&self.0, f);
                }
                let positive = float::sign_of(value).is_empty();
                match f.precision() {
                    Some(precision) => float::with_fixed(value, precision, |digits| {
                        f.pad_integral(positive, "", digits)
                    }),
                    None => {
                        let mut buffer = [0; SHORTEST_LEN];
                        f.pad_integral(positive, "", float::$shortest(self.0, &mut buffer))
                    }
                }
            }
        }
    )*};
}

float!(f32 => shortest32, f64 => shortest64);

/// Strings have no conversion to replace.
impl Display for Direct<&str> {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.pad(self.0)
    }
}

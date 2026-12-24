//! A prototype of `format!` that formats each field through a direct call.
//!
//! `format!` calls each argument's formatting function through a function pointer.
//! [`sformat!`] and [`swrite!`] parse the same syntax at compile time and call the converters
//! of this crate directly. The output is the same, byte for byte.
//!
//! ```
//! use eaux_static_format::{sformat, swrite};
//!
//! let name = "σ";
//! assert_eq!(sformat!("{name:<3}|{:>8.3}|{:04x}", 3.14159, 255), "σ  |   3.142|00ff");
//!
//! let mut out = String::new();
//! swrite!(&mut out, "{1} {0}", "b", 1.5);
//! assert_eq!(out, "1.5 b");
//! ```
//!
//! The values can be integers, `f32`, `f64` and strings. A spec can have a fill, an
//! alignment, the `0` flag, a width, a precision (floats and strings) and `x` (integers).
//! Everything else fails to compile:
//!
//! ```compile_fail
//! eaux_static_format::sformat!("{:?}", 1);
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("{:#x}", 1);
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("{:+}", 1);
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("{:e}", 1.0);
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("{:w$}", 1, w = 4);
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("{:.*}", 2, 1.0);
//! ```
//! ```compile_fail,E0277
//! eaux_static_format::sformat!("{:x}", 1.0);
//! ```
//! ```compile_fail,E0277
//! eaux_static_format::sformat!("{:x}", "a");
//! ```
//! ```compile_fail,E0277
//! eaux_static_format::sformat!("{:.3}", 1);
//! ```
//! ```compile_fail,E0277
//! eaux_static_format::sformat!("{}", true);
//! ```
//! ```compile_fail,E0277
//! eaux_static_format::sformat!("{}", 'c');
//! ```
//!
//! As with `format!`, a missing or unused argument is an error:
//!
//! ```compile_fail
//! eaux_static_format::sformat!("{} {}", 1);
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("{}", 1, 2);
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("", name = 2);
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("{} {}", x = 1, 2);
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("{x} {1}", x = 1, x = 2);
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("{x} {1}", x = 1, r#x = 2);
//! ```
//!
//! Nor does it take these as names:
//!
//! ```compile_fail
//! let x = 1;
//! eaux_static_format::sformat!("{ x}");
//! ```
//! ```compile_fail
//! let x = 1;
//! eaux_static_format::sformat!("{r#x}");
//! ```
//! ```compile_fail
//! let x = 1;
//! eaux_static_format::sformat!("{x/**/}");
//! ```
//! ```compile_fail
//! eaux_static_format::sformat!("{_}", _ = 1);
//! ```
//! ```compile_fail
//! let mut out = Vec::<u8>::new();
//! eaux_static_format::swrite!(&mut out, "{}", 1);
//! ```

mod float;
mod pad;
mod value;
mod wrapper;

pub use eaux_static_format_macros::{sformat, swrite};
pub use wrapper::Direct;

/// What the macros expand to. Not an interface: the tests also call it, to try every width
/// and precision without one macro call for each.
#[doc(hidden)]
pub mod __private {
    pub use crate::pad::{Align, Pad};
    pub use crate::value::{Display, Hex, Precise};

    #[inline]
    pub fn display<T: Display + ?Sized>(value: &T, out: &mut String) {
        value.display(out);
    }

    #[inline]
    pub fn display_padded<T: Display + ?Sized>(value: &T, out: &mut String, pad: &Pad) {
        value.display_padded(out, pad);
    }

    #[inline]
    pub fn hex<T: Hex + ?Sized>(value: &T, out: &mut String) {
        value.hex(out);
    }

    #[inline]
    pub fn hex_padded<T: Hex + ?Sized>(value: &T, out: &mut String, pad: &Pad) {
        value.hex_padded(out, pad);
    }

    #[inline]
    pub fn precise<T: Precise + ?Sized>(value: &T, out: &mut String, precision: usize) {
        value.precise(out, precision);
    }

    #[inline]
    pub fn precise_padded<T: Precise + ?Sized>(
        value: &T,
        out: &mut String,
        precision: usize,
        pad: &Pad,
    ) {
        value.precise_padded(out, precision, pad);
    }
}

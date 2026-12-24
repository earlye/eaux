//! Every supported spec and type against `format!`, over many values.
//!
//! Parsing is tested in `macros/src/parse.rs` and the macros in `macros.rs`. Here the values do the work, and the
//! specs are built at run time through the functions that the macros call, so that every
//! width and precision can be tried.

use std::fmt::{Display, LowerHex};

use eaux_static_format::__private::{self as private, Align, Pad};
use eaux_static_format::Direct;

/// xorshift64*, with a fixed seed so that a failure reproduces.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }
}

fn ours(write: impl FnOnce(&mut String)) -> String {
    let mut out = String::new();
    write(&mut out);
    out
}

/// Values that sit on the boundaries of the algorithms.
fn special_f64() -> Vec<f64> {
    let mut values = vec![
        0.0,
        f64::NAN,
        f64::INFINITY,
        f64::MIN,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::EPSILON,
        f64::from_bits(1),
        f64::from_bits(0x000f_ffff_ffff_ffff),
        u64::MAX as f64,
        u128::MAX as f64,
        0.1,
        0.3,
        1.0 / 3.0,
        2.0 / 3.0,
        0.5,
        1.5,
        2.5,
        0.125,
        0.375,
        0.0005,
        0.0015,
        0.0025,
        1.005,
        9.9995,
        999.9995,
        0.9999999999999999,
        1e15,
        1e16,
        1e17,
        1e-4,
        1e-5,
        1e-6,
        1e-7,
        1e21,
        1e22,
        1e23,
        1.2345e-300,
        1.2345e300,
    ];
    // Every power of two and of ten, and their neighbors: the edges of the fast paths.
    for exponent in -1074..=1023 {
        values.push(2f64.powi(exponent.max(-1022)) * 2f64.powi((exponent + 1022).min(0)));
    }
    for exponent in -323..=308 {
        values.push(format!("1e{exponent}").parse().unwrap());
    }
    let neighbors: Vec<f64> = values
        .iter()
        .flat_map(|v| [v.next_up(), v.next_down()])
        .collect();
    values.extend(neighbors);
    let negated: Vec<f64> = values.iter().map(|v| -v).collect();
    values.extend(negated);
    values
}

/// Random bit patterns, short decimals, exact binary fractions (the ties of rounding half to
/// even) and large integers.
fn random_f64(count: usize, seed: u64) -> impl Iterator<Item = f64> {
    let mut random = Random(seed);
    (0..count).map(move |i| {
        let sign = if random.below(2) == 0 { 1.0 } else { -1.0 };
        match i % 5 {
            0 => f64::from_bits(random.next()),
            1 => sign * random.below(1_000_000_000) as f64 / 10f64.powi(random.below(15) as i32),
            2 => sign * random.below(1 << 20) as f64 / (1u64 << random.below(40)) as f64,
            3 => sign * (random.next() >> random.below(64)) as f64,
            // Magnitudes of everyday values, with all 53 bits in use.
            _ => {
                let exponent = 1023 - 30 + random.below(100);
                sign * f64::from_bits(exponent << 52 | random.next() >> 12)
            }
        }
    })
}

#[test]
fn f64_shortest() {
    for value in special_f64()
        .into_iter()
        .chain(random_f64(2_000_000, 0x9e37))
    {
        let actual = ours(|out| private::display(&value, out));
        assert_eq!(actual, format!("{value}"), "bits {:#x}", value.to_bits());
    }
}

/// Where the exact value lies halfway between two shortest candidates, `Display` takes the
/// upper one. That happens to values with few decimals for their size.
#[test]
fn f64_shortest_ties() {
    let same = |value: f64| {
        let actual = ours(|out| private::display(&value, out));
        assert_eq!(actual, format!("{value}"), "bits {:#x}", value.to_bits());
    };
    let mut random = Random(0x7777);
    // From 2^46 to 2^53, where a value has up to 6 fraction bits.
    for base in 46..53 {
        for _ in 0..100_000 {
            let value = f64::from_bits((1023 + base) << 52 | random.next() >> 12);
            same(value);
            same(value.floor() + 0.5);
            same(-(value.floor() + 0.25));
        }
    }
    // Mantissas with many trailing zeros: exact values with short decimal expansions.
    for _ in 0..2_000_000 {
        let exponent = 1023 - 70 + random.below(130);
        let fraction = (random.next() >> 12) & (u64::MAX << random.below(52));
        same(f64::from_bits(exponent << 52 | fraction));
    }
}

#[test]
fn f32_shortest_and_precision() {
    let mut random = Random(0x1234_5678);
    let special = [
        0.0,
        f32::NAN,
        f32::INFINITY,
        f32::MIN,
        f32::MAX,
        f32::MIN_POSITIVE,
        f32::EPSILON,
        f32::from_bits(1),
        0.1,
        1.005,
        16_777_216.0,
        1e10,
        1e-10,
    ];
    let mut values: Vec<f32> = special.iter().flat_map(|&v| [v, -v]).collect();
    values.extend(
        (0..=255u32)
            .flat_map(|e| [0, 1, 0x7f_ffff].map(|fraction| f32::from_bits(e << 23 | fraction))),
    );
    values.extend((0..1_000_000).map(|_| f32::from_bits(random.next() as u32)));
    for (i, value) in values.into_iter().enumerate() {
        let actual = ours(|out| private::display(&value, out));
        assert_eq!(actual, format!("{value}"), "bits {:#x}", value.to_bits());
        let precision = i % 12;
        let actual = ours(|out| private::precise(&value, out, precision));
        assert_eq!(
            actual,
            format!("{value:.precision$}"),
            "bits {:#x}",
            value.to_bits()
        );
    }
}

fn same_fixed(value: f64, precision: usize) {
    let actual = ours(|out| private::precise(&value, out, precision));
    assert_eq!(
        actual,
        format!("{value:.precision$}"),
        "precision {precision}, bits {:#x}",
        value.to_bits()
    );
}

#[test]
fn f64_precision_special_values() {
    for value in special_f64() {
        for precision in (0..=30).chain([40, 64, 100]) {
            same_fixed(value, precision);
        }
    }
}

#[test]
fn f64_precision_random_values() {
    for (i, value) in random_f64(1_000_000, 0xabcd).enumerate() {
        same_fixed(value, i % 7);
        same_fixed(value, i % 31);
    }
}

/// The largest precisions, past the point where the smallest subnormal has no more digits.
#[test]
fn f64_huge_precision() {
    let mut values = vec![f64::from_bits(1), f64::MAX, f64::MIN_POSITIVE, 0.1, -2.5];
    values.extend(random_f64(200, 77));
    for value in values {
        for precision in [350, 1074, 1075, 1100, 5000] {
            same_fixed(value, precision);
        }
    }
}

/// Every odd multiple of 2^-k is a tie at precision k - 1.
#[test]
fn f64_rounding_ties() {
    for k in 1..=40i32 {
        for n in (1..400u64).step_by(2) {
            for whole in [0.0, 1.0, 9.0, 99.0, 1000.0] {
                let value = whole + n as f64 / 2f64.powi(k);
                for precision in [k as usize - 1, (k as usize).saturating_sub(2)] {
                    same_fixed(value, precision);
                    same_fixed(-value, precision);
                }
            }
        }
    }
}

fn same_integer<T>(value: T)
where
    T: Display + LowerHex + private::Display + private::Hex + Copy,
{
    assert_eq!(
        ours(|out| private::display(&value, out)),
        format!("{value}")
    );
    assert_eq!(ours(|out| private::hex(&value, out)), format!("{value:x}"));
}

macro_rules! integer_test {
    ($($name:ident: $type:ty),*) => {$(
        #[test]
        fn $name() {
            let mut random = Random(0x55aa);
            for value in [<$type>::MIN, <$type>::MIN.wrapping_add(1), <$type>::MAX, 0, 1, 9, 10] {
                same_integer(value);
                same_integer(value.wrapping_neg());
            }
            for _ in 0..100_000 {
                let bits = u128::from(random.next()) << 64 | u128::from(random.next());
                same_integer((bits >> random.below(128)) as $type);
                same_integer(((bits >> random.below(128)) as $type).wrapping_neg());
            }
        }
    )*};
}

integer_test!(
    int_i8: i8, int_i16: i16, int_i32: i32, int_i64: i64, int_i128: i128, int_isize: isize,
    int_u8: u8, int_u16: u16, int_u32: u32, int_u64: u64, int_u128: u128, int_usize: usize
);

const STRINGS: &[&str] = &[
    "",
    "a",
    "abc",
    "hello, world",
    "a much longer string than any width in the test",
    "σ",
    "µs σ_max",
    "中文字符",
    "e\u{301}e\u{301}",
    "👩‍👩‍👧",
    "nul\0byte",
    "{}",
];

/// Calls `check(expected, pad, precision)` for every width, precision and zero flag with one
/// fill and alignment. `format!` needs the fill and the alignment in the literal.
macro_rules! matrix {
    ($value:expr, $widths:expr, $precisions:expr, $check:ident) => {
        matrix!(@fills $value, $widths, $precisions, $check,
            (' ', None, ""),
            (' ', Some(Align::Left), "<"),
            (' ', Some(Align::Center), "^"),
            (' ', Some(Align::Right), ">")
        );
    };
    (@fills $value:expr, $widths:expr, $precisions:expr, $check:ident,
        $(($fill:literal, $align:expr, $spec:literal)),*) => {$(
        for width in $widths {
            for precision in $precisions {
                let pad = |zero| Pad { fill: $fill, align: $align, zero, width };
                let value = $value;
                $check(
                    format!(concat!("{:", $spec, "w$}"), value, w = width),
                    format!(concat!("{:", $spec, "0w$}"), value, w = width),
                    format!(concat!("{:", $spec, "w$.p$}"), value, w = width, p = precision),
                    format!(concat!("{:", $spec, "0w$.p$}"), value, w = width, p = precision),
                    pad(false),
                    pad(true),
                    precision,
                );
            }
        }
    )*};
}

/// The same with explicit fills: ASCII, the `0` that is not the flag, braces and non-ASCII.
macro_rules! filled {
    ($value:expr, $width:expr, $precision:expr, $check:ident) => {
        filled!(@each $value, $width, $precision, $check,
            ('*', Left, "*<"), ('*', Center, "*^"), ('*', Right, "*>"),
            ('0', Left, "0<"), ('0', Center, "0^"), ('0', Right, "0>"),
            ('{', Left, "{<"), ('}', Right, "}>"),
            ('→', Left, "→<"), ('→', Center, "→^"), ('→', Right, "→>")
        );
    };
    (@each $value:expr, $width:expr, $precision:expr, $check:ident,
        $(($fill:literal, $align:ident, $spec:literal)),*) => {$({
        let (width, precision) = ($width, $precision);
        let pad = |zero| Pad { fill: $fill, align: Some(Align::$align), zero, width };
        let value = $value;
        $check(
            format!(concat!("{:", $spec, "w$}"), value, w = width),
            format!(concat!("{:", $spec, "0w$}"), value, w = width),
            format!(concat!("{:", $spec, "w$.p$}"), value, w = width, p = precision),
            format!(concat!("{:", $spec, "0w$.p$}"), value, w = width, p = precision),
            pad(false),
            pad(true),
            precision,
        );
    })*};
}

/// For floats and strings: with and without precision, with and without the zero flag, both
/// through the macros' functions and through the `Direct` wrapper.
macro_rules! padded_precise {
    ($value:expr, $direct:expr) => {{
        let value = $value;
        let check = |plain: String,
                     zero: String,
                     precise: String,
                     zero_precise: String,
                     pad: Pad,
                     zero_pad: Pad,
                     precision: usize| {
            let context = format!("{value:?} {pad:?} {precision}");
            assert_eq!(
                ours(|o| private::display_padded(&value, o, &pad)),
                plain,
                "{context}"
            );
            assert_eq!(
                ours(|o| private::display_padded(&value, o, &zero_pad)),
                zero,
                "{context}"
            );
            assert_eq!(
                ours(|o| private::precise_padded(&value, o, precision, &pad)),
                precise,
                "{context}"
            );
            assert_eq!(
                ours(|o| private::precise_padded(&value, o, precision, &zero_pad)),
                zero_precise,
                "{context}"
            );
        };
        matrix!(value, 0..24, 0..10, check);
        for width in [0, 1, 5, 17, 40] {
            filled!(value, width, 3, check);
        }
        // The wrapper leaves padding to `core`, so a few shapes are enough.
        let direct = $direct;
        for width in 0..24 {
            assert_eq!(format!("{direct:width$}"), format!("{value:width$}"));
            assert_eq!(
                format!("{direct:*^0width$.3}"),
                format!("{value:*^0width$.3}")
            );
            assert_eq!(format!("{direct:<width$.0}"), format!("{value:<width$.0}"));
        }
    }};
}

#[test]
fn padded_floats() {
    for value in [
        0.0,
        -0.0,
        1.0,
        -1.5,
        1234.56785,
        -1234567.875,
        1e-9,
        1e30,
        -2.5e-30,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        padded_precise!(value, Direct(value));
    }
    for value in [-0.0f32, 1.25, -7e20, f32::NAN, f32::NEG_INFINITY] {
        padded_precise!(value, Direct(value));
    }
}

#[test]
fn padded_strings() {
    for &value in STRINGS {
        padded_precise!(value, Direct(value));
        assert_eq!(ours(|o| private::display(value, o)), value);
    }
}

macro_rules! padded_integer {
    ($value:expr) => {{
        let value = $value;
        // Integers take no precision, so only the first two strings and pads are used.
        let check = |plain: String,
                     zero: String,
                     _: String,
                     _: String,
                     pad: Pad,
                     zero_pad: Pad,
                     _: usize| {
            let context = format!("{value} {pad:?}");
            assert_eq!(
                ours(|o| private::display_padded(&value, o, &pad)),
                plain,
                "{context}"
            );
            assert_eq!(
                ours(|o| private::display_padded(&value, o, &zero_pad)),
                zero,
                "{context}"
            );
        };
        matrix!(value, 0..45, 0..1, check);
        for width in [0, 1, 5, 17, 40] {
            filled!(value, width, 0, check);
        }
        let direct = Direct(value);
        for width in 0..45 {
            let pad = Pad {
                fill: ' ',
                align: None,
                zero: false,
                width,
            };
            let zero = Pad { zero: true, ..pad };
            assert_eq!(
                ours(|o| private::hex_padded(&value, o, &pad)),
                format!("{value:width$x}")
            );
            assert_eq!(
                ours(|o| private::hex_padded(&value, o, &zero)),
                format!("{value:0width$x}")
            );
            let center = Pad {
                fill: '*',
                align: Some(Align::Center),
                ..pad
            };
            assert_eq!(
                ours(|o| private::hex_padded(&value, o, &center)),
                format!("{value:*^width$x}")
            );
            assert_eq!(format!("{direct:width$}"), format!("{value:width$}"));
            assert_eq!(format!("{direct:<0width$}"), format!("{value:<0width$}"));
            assert_eq!(format!("{direct:^width$x}"), format!("{value:^width$x}"));
            assert_eq!(format!("{direct:0width$x}"), format!("{value:0width$x}"));
        }
    }};
}

#[test]
fn padded_integers() {
    for value in [0, 1, -1, 42, -12345, i64::MIN, i64::MAX] {
        padded_integer!(value);
    }
    padded_integer!(i8::MIN);
    padded_integer!(u128::MAX);
    padded_integer!(i128::MIN);
}

/// The flags that only `core` can apply reach the wrappers.
#[test]
fn direct_alternate_hex() {
    for value in [0, 1, -1, 255, i64::MIN] {
        let direct = Direct(value);
        assert_eq!(format!("{direct:#x}"), format!("{value:#x}"));
        assert_eq!(format!("{direct:#010x}"), format!("{value:#010x}"));
        assert_eq!(format!("{direct:+x}"), format!("{value:+x}"));
    }
}

#[test]
fn direct_plus_sign() {
    macro_rules! check {
        ($value:expr) => {{
            let value = $value;
            let direct = Direct(value);
            assert_eq!(format!("{direct:+}"), format!("{value:+}"));
            assert_eq!(format!("{direct:+08}"), format!("{value:+08}"));
            assert_eq!(format!("{direct:+.3}"), format!("{value:+.3}"));
            assert_eq!(format!("{direct:*<+8.3}"), format!("{value:*<+8.3}"));
        }};
    }
    for value in [1.5, -1.5, 0.0, -0.0, f64::INFINITY, f64::NAN, -f64::NAN] {
        check!(value);
    }
    for value in [1.5f32, f32::NEG_INFINITY, f32::NAN] {
        check!(value);
    }
}

/// Every `f32` there is, shortest and `{:.3}`. Run it with `make test-exhaustive`.
#[test]
#[ignore = "takes about 90 seconds on 16 cores"]
fn every_f32() {
    use std::fmt::Write;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()) as u64;
    std::thread::scope(|scope| {
        for thread in 0..threads {
            scope.spawn(move || {
                let (mut actual, mut expected) = (String::new(), String::new());
                for bits in (thread..1 << 32).step_by(threads as usize) {
                    let value = f32::from_bits(bits as u32);
                    actual.clear();
                    expected.clear();
                    private::display(&value, &mut actual);
                    private::precise(&value, &mut actual, 3);
                    write!(expected, "{value}{value:.3}").unwrap();
                    assert_eq!(actual, expected, "bits {bits:#x}");
                }
            });
        }
    });
}

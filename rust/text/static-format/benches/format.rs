//! `format!` and `write!` against `sformat!` and `swrite!`.
//!
//! Each case has five contenders, over the same 1024 values:
//!
//! - `format` and `sformat` return a new `String`. Both start at the capacity that `format!`
//!   picks (the macro computes it the same way, and a test compares the two).
//! - `write`, `write_direct` and `swrite` append to one `String` that is cleared, never
//!   reallocated. `write_direct` is `write!` with the `Direct` wrappers, so it has `format!`'s
//!   calls and this crate's conversions.

use std::fmt::Write;
use std::hint::black_box;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use eaux_static_format::{Direct, sformat, swrite};

const VALUES: usize = 1024;

/// xorshift64*, with a fixed seed: every run formats the same values.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// Of either sign, with 1 to 19 digits.
    fn int(&mut self) -> i64 {
        (self.next() as i64) >> (self.next() % 60)
    }

    /// Of either sign, with all 53 bits in use, from 1e-9 to 1e9, evenly by magnitude.
    fn float(&mut self) -> f64 {
        let unit = |bits: u64| (bits >> 11) as f64 / (1u64 << 53) as f64;
        let magnitude = 10f64.powf(unit(self.next()) * 18.0 - 9.0);
        if self.next().is_multiple_of(2) {
            magnitude
        } else {
            -magnitude
        }
    }

    fn label(&mut self) -> &'static str {
        const LABELS: [&str; 8] = [
            "alpha",
            "beta",
            "gamma_ray",
            "delta-v",
            "epsilon_max",
            "zeta",
            "throughput",
            "latency_p99",
        ];
        LABELS[self.next() as usize % LABELS.len()]
    }
}

fn data<T>(mut make: impl FnMut(&mut Random) -> T) -> Vec<T> {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    (0..VALUES).map(|_| make(&mut random)).collect()
}

/// `$value` names one element of `$data`, and the arguments are taken from it.
macro_rules! case {
    ($c:ident, $name:literal, $data:expr, $format:literal, |$value:ident| [$($arg:expr),+]) => {{
        let data = $data;
        // Before timing anything: the five contenders write the same bytes.
        for $value in &data {
            let expected = format!($format, $($arg),+);
            assert_eq!(sformat!($format, $($arg),+), expected);
            let mut out = String::new();
            write!(out, $format, $($arg),+).unwrap();
            assert_eq!(out, expected);
            out.clear();
            swrite!(&mut out, $format, $($arg),+);
            assert_eq!(out, expected);
            out.clear();
            write!(out, $format, $(Direct($arg)),+).unwrap();
            assert_eq!(out, expected);
        }

        let mut group = $c.benchmark_group($name);
        let mut at = 0;
        let mut next = || {
            at = (at + 1) % VALUES;
            at
        };
        group.bench_function("format", |b| {
            b.iter(|| {
                let $value = black_box(&data[next()]);
                black_box(format!($format, $($arg),+))
            })
        });
        group.bench_function("sformat", |b| {
            b.iter(|| {
                let $value = black_box(&data[next()]);
                black_box(sformat!($format, $($arg),+))
            })
        });
        let mut out = String::with_capacity(4096);
        group.bench_function("write", |b| {
            b.iter(|| {
                let $value = black_box(&data[next()]);
                out.clear();
                write!(out, $format, $($arg),+).unwrap();
                black_box(out.as_str());
            })
        });
        group.bench_function("write_direct", |b| {
            b.iter(|| {
                let $value = black_box(&data[next()]);
                out.clear();
                write!(out, $format, $(Direct($arg)),+).unwrap();
                black_box(out.as_str());
            })
        });
        group.bench_function("swrite", |b| {
            b.iter(|| {
                let $value = black_box(&data[next()]);
                out.clear();
                swrite!(&mut out, $format, $($arg),+);
                black_box(out.as_str());
            })
        });
        group.finish();
    }};
}

struct Row {
    labels: [&'static str; 2],
    values: [f64; 28],
}

fn cases(c: &mut Criterion) {
    case!(c, "int", data(Random::int), "{}", |v| [*v]);
    case!(c, "int_width", data(Random::int), "{:>20}", |v| [*v]);
    case!(c, "hex", data(|r| r.next() as u32), "0x{:08x}", |v| [*v]);
    case!(c, "float", data(Random::float), "{}", |v| [*v]);
    case!(c, "float_prec", data(Random::float), "{:.3}", |v| [*v]);
    case!(c, "float_width_prec", data(Random::float), "{:12.3}", |v| [
        *v
    ]);
    // A precision above 22 is outside the range of the `u128` arithmetic and takes the
    // digit-by-digit conversion.
    case!(c, "float_prec30", data(Random::float), "{:.30}", |v| [*v]);
    // So do values of 2^127 and above.
    case!(
        c,
        "float_huge_prec",
        data(|r| r.float() * 1e60),
        "{:.3}",
        |v| [*v]
    );
    // Shortest digits far from 1, where the exponent form of ryu is laid out again.
    case!(c, "float_huge", data(|r| r.float() * 1e60), "{}", |v| [*v]);
    case!(c, "str", data(Random::label), "{}", |v| [*v]);
    case!(c, "str_width", data(Random::label), "{:<12}", |v| [*v]);
    case!(
        c,
        "mixed_line",
        data(|r| (r.int(), r.label(), r.float(), r.next() as u16)),
        "id={} name={} score={:.3} flags={:04x}\n",
        |v| [v.0, v.1, v.2, v.3]
    );
    case!(
        c,
        "row30",
        data(|r| Row {
            labels: [r.label(), r.label()],
            values: std::array::from_fn(|_| r.float()),
        }),
        "{:<12}{:<12}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}\
         {:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}\
         {:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}\n",
        |v| [
            v.labels[0],
            v.labels[1],
            v.values[0],
            v.values[1],
            v.values[2],
            v.values[3],
            v.values[4],
            v.values[5],
            v.values[6],
            v.values[7],
            v.values[8],
            v.values[9],
            v.values[10],
            v.values[11],
            v.values[12],
            v.values[13],
            v.values[14],
            v.values[15],
            v.values[16],
            v.values[17],
            v.values[18],
            v.values[19],
            v.values[20],
            v.values[21],
            v.values[22],
            v.values[23],
            v.values[24],
            v.values[25],
            v.values[26],
            v.values[27]
        ]
    );
    // Thirty cheap conversions: the case where the calls are the largest share of the time.
    case!(
        c,
        "row30_int",
        data(|r| std::array::from_fn::<u32, 30, _>(|_| (r.next() % 1000) as u32)),
        "{} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}\n",
        |v| [
            v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9], v[10], v[11], v[12], v[13],
            v[14], v[15], v[16], v[17], v[18], v[19], v[20], v[21], v[22], v[23], v[24], v[25],
            v[26], v[27], v[28], v[29]
        ]
    );
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(2))
        .sample_size(50);
    targets = cases
}
criterion_main!(benches);

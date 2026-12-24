//! What the macros make of a format string and its arguments, against `format!`.

// `keyword_names` takes named arguments by position. The lint ignores an `allow` on the function.
#![allow(named_arguments_used_positionally)]

use std::borrow::Cow;
use std::fmt::Write;

use eaux_static_format::{Direct, sformat, swrite};

/// Both forms of the macro against `format!`.
macro_rules! same {
    ($($input:tt)*) => {{
        let expected = format!($($input)*);
        let actual = sformat!($($input)*);
        assert_eq!(actual, expected);
        let mut written = String::from("> ");
        swrite!(&mut written, $($input)*);
        assert_eq!(written, ["> ", &expected].concat());
    }};
}

#[test]
fn literals_and_escapes() {
    same!("");
    same!("plain text");
    same!("{{}} {{{}}} }}{{", 1);
    same!("µs={}σ", 2);
}

#[test]
fn every_spec_shape() {
    let (i, f, s) = (-42i32, -3.0625f64, "σ_max");
    same!("{}|{}|{}", i, f, s);
    same!("{:}|{:0}|{:00}|{:1}", i, i, i, i);
    same!("{:8}|{:<8}|{:^8}|{:>8}|{:08}|{:<08}", i, i, i, i, i, i);
    same!("{:x}|{:8x}|{:08x}|{:<x}|{:*^12x}", i, i, i, i, i);
    same!(
        "{:.0}|{:.3}|{:10.3}|{:010.3}|{:<10.3}|{:+<10.3}",
        f,
        f,
        f,
        f,
        f,
        f
    );
    same!("{:5 }|{:x>3\t}|{: }", 1, 2, 3);
    same!("{:12}|{:012}|{:→>12}", f, f, f);
    same!("{:8}|{:>8}|{:^8}|{:.2}|{:8.2}|{:08}", s, s, s, s, s, s);
    same!(
        "{:}<8}|{:{>8}|{::^8}|{:0>8}|{:<<8}|{:>>8}|{:^^8}",
        i,
        i,
        i,
        i,
        i,
        i,
        i
    );
}

#[test]
fn argument_forms() {
    let name = "captured";
    let width_of_row = 3;
    same!("{name}|{width_of_row:04}|{name:>12}");
    same!("{1} {0} {1}", "a", 2);
    same!("{} {1} {}", 1, 2);
    same!("{x} {y:.2} {x}", x = 1, y = 2.5);
    same!("{0} {x} {}", 1, x = 2);
    same!("{} {name}", 1, name = "named beats captured");
    same!("{}", 1,);
    same!("{} {}", 1 + 2, if name == "x" { 3 } else { 4 });
}

/// `format!` allows whitespace after an argument name or index, and an argument of nothing
/// but whitespace.
#[test]
fn whitespace_after_the_argument() {
    // The local must lose to the named argument.
    let x = "local";
    same!("{x }|{x\t}|{x\n}|{x\u{3000}}|{x :>8}", x = "named");
    same!("{x }|{x :>8}");
    same!("{0 }|{ }|{ :>3}", 1, 2);
}

/// A keyword can name an argument, and a captured name can be `self` or a raw identifier.
#[test]
fn keyword_names() {
    same!("{type}|{self}|{Self}|{crate}", type = 1, self = 2, Self = 3, crate = 4);
    // A named argument can also be taken by position.
    same!("{}|{}", gen = 1, _ = 2);
    same!("{x}", r#x = 1);
    let (r#type, r#gen, r#true) = (1, 2, 3);
    same!("{type}|{gen}|{true}");

    struct Me;
    impl std::fmt::Display for Me {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("me")
        }
    }
    impl eaux_static_format::__private::Display for Me {
        fn display(&self, out: &mut String) {
            out.push_str("me");
        }
        fn display_padded(&self, out: &mut String, _: &eaux_static_format::__private::Pad) {
            out.push_str("me");
        }
    }
    impl Me {
        fn check(&self) {
            same!("{self}|{self}");
        }
    }
    Me.check();
}

#[test]
fn types() {
    let owned = String::from("owned");
    let boxed: Box<str> = "boxed".into();
    let cow: Cow<str> = Cow::Borrowed("cow");
    let reference = &&owned;
    same!("{owned} {boxed:>7} {cow:.2} {reference:7.3}");
    // Unsuffixed literals fall back to `i32` and `f64`, as they do in `format!`.
    same!("{} {} {:x}", 7, 0.1, -1);
    same!("{} {} {}", 0.1f32, 0.1f64, u128::MAX);
    let numbers = (&-5i8, &&2.5f32);
    same!("{:x} {:6.2}", numbers.0, numbers.1);
    // The arguments are borrowed, not moved.
    assert_eq!(owned, "owned");
}

#[test]
fn arguments_are_evaluated_once_and_in_order() {
    let mut calls = Vec::new();
    let mut next = |n| {
        calls.push(n);
        n
    };
    assert_eq!(sformat!("{1}{0}{1}{0}", next(1), next(2)), "2121");
    assert_eq!(calls, [1, 2]);
}

#[test]
fn swrite_takes_any_place_that_is_a_string() {
    struct Holder {
        text: String,
    }
    let mut holder = Holder {
        text: String::new(),
    };
    swrite!(&mut holder.text, "{}", 1);
    let borrowed = &mut holder.text;
    swrite!(borrowed, "{}", 2);
    swrite!(borrowed, "{}", 3);
    assert_eq!(holder.text, "123");
}

#[test]
fn many_fields() {
    let (a, b) = ("left", "right");
    let v: [f64; 28] = std::array::from_fn(|i| (i as f64 - 14.0) * 1234.56789);
    macro_rules! row {
        ($macro:ident) => {
            $macro!(
                "{:<12}{:<12}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}\
                 {:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}\
                 {:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}{:10.4}\n",
                a, b, v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9], v[10], v[11],
                v[12], v[13], v[14], v[15], v[16], v[17], v[18], v[19], v[20], v[21], v[22],
                v[23], v[24], v[25], v[26], v[27]
            )
        };
    }
    assert_eq!(row!(sformat), row!(format));
}

#[test]
fn initial_capacity_matches_format() {
    macro_rules! capacity {
        ($($input:tt)*) => {
            assert_eq!(sformat!($($input)*).capacity(), format!($($input)*).capacity());
        };
    }
    let (i, s) = (7, "a string that does not fit in sixteen bytes");
    capacity!("");
    capacity!("no fields at all");
    capacity!("{}", i);
    capacity!("{}", s);
    capacity!("{:04x}", i);
    capacity!("0x{:04x}", i);
    capacity!("{} and a tail of sixteen bytes or more", i);
    capacity!("id={i} name={s} done");
    // A string that starts with a field: the estimate changes at 16 literal bytes.
    capacity!("{}123456789012345", i);
    capacity!("{}1234567890123456", i);
}

#[test]
fn direct_wrappers_work_with_write() {
    let mut out = String::new();
    write!(
        out,
        "{:>6}|{:04x}|{:8.3}|{}|{:6}|{:.1}|",
        Direct(-42i64),
        Direct(255u8),
        Direct(-1.5f64),
        Direct(1e21f32),
        Direct("σ"),
        Direct("abc"),
    )
    .unwrap();
    assert_eq!(
        out,
        format!(
            "{:>6}|{:04x}|{:8.3}|{}|{:6}|{:.1}|",
            -42i64, 255u8, -1.5f64, 1e21f32, "σ", "abc"
        )
    );
}

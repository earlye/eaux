//! Float to text, as `Display` writes it: never exponent notation; without a precision the
//! shortest digits that read back as the same value; with one, the exact binary value rounded
//! half to even.
//!
//! The functions return the text without its sign, and the sign apart, because zero padding
//! goes between the two.

/// Room for the longest shortest-form text: `f64` needs about 330 bytes, for `5e-324`.
pub(crate) const SHORTEST_LEN: usize = 400;
/// Room for `u128::MAX`, a point and the leading zeros of a precision of up to 22.
pub(crate) const FIXED_LEN: usize = 64;

/// The largest precision for which `mantissa * 10^precision` fits in a `u128`.
const FAST_PRECISION: usize = 22;

pub(crate) fn sign_of(value: f64) -> &'static str {
    if value.is_sign_negative() && !value.is_nan() {
        "-"
    } else {
        ""
    }
}

fn non_finite(value: f64) -> Option<&'static str> {
    if value.is_nan() {
        Some("NaN")
    } else if value.is_infinite() {
        Some("inf")
    } else {
        None
    }
}

/// An append-only text buffer on the stack. It holds ASCII only.
struct Buffer<'a> {
    bytes: &'a mut [u8],
    len: usize,
}

impl<'a> Buffer<'a> {
    fn new(bytes: &'a mut [u8]) -> Self {
        Self { bytes, len: 0 }
    }

    #[inline]
    fn push(&mut self, text: &[u8]) {
        self.bytes[self.len..self.len + text.len()].copy_from_slice(text);
        self.len += text.len();
    }

    #[inline]
    fn zeros(&mut self, count: usize) {
        self.bytes[self.len..self.len + count].fill(b'0');
        self.len += count;
    }

    #[inline]
    fn finish(self) -> &'a str {
        let bytes: &'a [u8] = self.bytes;
        // SAFETY: only ASCII is ever pushed.
        unsafe { std::str::from_utf8_unchecked(&bytes[..self.len]) }
    }
}

/// `|value| = mantissa * 2^exponent`, for a finite value.
fn decompose(value: f64) -> (u64, i32) {
    let bits = value.to_bits();
    let biased = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & ((1 << 52) - 1);
    if biased == 0 {
        (fraction, -1074)
    } else {
        (fraction | 1 << 52, biased - 1075)
    }
}

/// When the value lies exactly halfway between two shortest candidates, ryu takes the even
/// one and `Display` takes the upper one. This turns ryu's choice into that of `Display`.
/// `text` is the positional form of `|value|`.
///
/// Only a value with a fraction can tie. An integer halfway between two multiples of 10^k is
/// further from both than half the gap to the next float, so neither reads back as it.
#[inline]
fn round_tie_up(value: f64, text: &mut [u8]) {
    let (mantissa, exponent) = decompose(value);
    if mantissa == 0 {
        return;
    }
    // |value| = odd * 2^twos.
    let zeros = mantissa.trailing_zeros();
    let twos = exponent + zeros as i32;
    // With a fraction, the exact decimal expansion ends in 25 or 75, or is a single .5. The
    // lower candidate is even, so ryu may have taken it, only when odd = 1 (mod 4).
    if twos >= 0 || (mantissa >> zeros) % 4 != 1 {
        return;
    }
    // In a tie, ryu's last digit stands one place before the end of the exact expansion.
    let decimals = twos.unsigned_abs() as usize - 1;
    let len = text.len();
    let at_that_place = if decimals > 0 {
        len > decimals && text[len - decimals - 1] == b'.'
    } else {
        std::str::from_utf8(text).ok().and_then(|t| t.parse().ok()) == Some(value.abs() as u64)
    };
    // An even digit is below 9, so there is no carry.
    if at_that_place && text[len - 1] % 2 == 0 {
        text[len - 1] += 1;
    }
}

/// Lays out the text of ryu, which may use an exponent and ends integers in `.0`, the way
/// `Display` does.
fn positional<'a>(value: f64, shortest: &str, out: &'a mut [u8; SHORTEST_LEN]) -> &'a str {
    let mut out = Buffer::new(out);
    let Some(e) = shortest.bytes().position(|b| b == b'e') else {
        out.push(shortest.strip_suffix(".0").unwrap_or(shortest).as_bytes());
        round_tie_up(value, &mut out.bytes[..out.len]);
        return out.finish();
    };
    let exponent: i32 = shortest[e + 1..].parse().expect("ryu writes an exponent");
    let mut digits = [0u8; 32];
    let mut count = 0;
    for byte in shortest[..e].bytes().filter(|&b| b != b'.') {
        digits[count] = byte;
        count += 1;
    }
    let digits = &digits[..count];
    // The number of digits before the point.
    let point = exponent + 1;
    if point <= 0 {
        out.push(b"0.");
        out.zeros(point.unsigned_abs() as usize);
        out.push(digits);
    } else if point as usize >= count {
        out.push(digits);
        out.zeros(point as usize - count);
    } else {
        out.push(&digits[..point as usize]);
        out.push(b".");
        out.push(&digits[point as usize..]);
    }
    round_tie_up(value, &mut out.bytes[..out.len]);
    out.finish()
}

#[inline]
pub(crate) fn shortest64(value: f64, out: &mut [u8; SHORTEST_LEN]) -> &str {
    if let Some(text) = non_finite(value) {
        return text;
    }
    positional(value, ryu::Buffer::new().format_finite(value.abs()), out)
}

#[inline]
pub(crate) fn shortest32(value: f32, out: &mut [u8; SHORTEST_LEN]) -> &str {
    if let Some(text) = non_finite(value.into()) {
        return text;
    }
    let mut ryu = ryu::Buffer::new();
    positional(value.into(), ryu.format_finite(value.abs()), out)
}

/// Calls `sink` with the digits of `|value|` to `precision` places. An `f32` widens to `f64`
/// exactly, so this serves both.
#[inline]
pub(crate) fn with_fixed<R>(value: f64, precision: usize, sink: impl FnOnce(&str) -> R) -> R {
    if let Some(text) = non_finite(value) {
        return sink(text);
    }
    let (mantissa, exponent) = decompose(value);
    if precision <= FAST_PRECISION && exponent <= 74 {
        let mut out = [0; FIXED_LEN];
        sink(fixed_fast(mantissa, exponent, precision, &mut out))
    } else {
        sink(&fixed_exact(mantissa, exponent, precision))
    }
}

/// The usual case, in `u128` arithmetic. `mantissa < 2^53`.
fn fixed_fast(mantissa: u64, exponent: i32, precision: usize, out: &mut [u8; FIXED_LEN]) -> &str {
    let mut out = Buffer::new(out);
    let mut digits = itoa::Buffer::new();
    if exponent >= 0 {
        out.push(digits.format(u128::from(mantissa) << exponent).as_bytes());
        if precision > 0 {
            out.push(b".");
            out.zeros(precision);
        }
        return out.finish();
    }
    // value * 10^precision = scaled / 2^shift, and scaled < 2^127.
    let scaled = u128::from(mantissa) * 10u128.pow(precision as u32);
    let shift = exponent.unsigned_abs();
    let rounded = if shift >= 128 {
        0 // less than one half
    } else {
        let quotient = scaled >> shift;
        let remainder = scaled & ((1 << shift) - 1);
        let half = 1 << (shift - 1);
        quotient + u128::from(remainder > half || (remainder == half && quotient & 1 == 1))
    };
    let digits = match u64::try_from(rounded) {
        Ok(small) => digits.format(small),
        Err(_) => digits.format(rounded),
    }
    .as_bytes();
    if precision == 0 {
        out.push(digits);
    } else if digits.len() > precision {
        let point = digits.len() - precision;
        out.push(&digits[..point]);
        out.push(b".");
        out.push(&digits[point..]);
    } else {
        out.push(b"0.");
        out.zeros(precision - digits.len());
        out.push(digits);
    }
    out.finish()
}

/// Limbs of 64 bits, least significant first. An `f64` needs at most 1074 bits, and the
/// multiplication by ten needs four more.
type Big = [u64; 17];

fn shifted(value: u64, shift: u32) -> Big {
    let mut big = [0; 17];
    let (limb, bit) = ((shift / 64) as usize, shift % 64);
    big[limb] = value << bit;
    if bit > 0 && value >> (64 - bit) != 0 {
        big[limb + 1] = value >> (64 - bit);
    }
    big
}

/// The decimal digits of a big integer.
fn integer_digits(mut big: Big) -> Vec<u8> {
    const CHUNK: u64 = 10_000_000_000_000_000_000; // 10^19
    let mut chunks = Vec::new();
    loop {
        let mut remainder = 0u128;
        for limb in big.iter_mut().rev() {
            let current = remainder << 64 | u128::from(*limb);
            *limb = (current / u128::from(CHUNK)) as u64;
            remainder = current % u128::from(CHUNK);
        }
        chunks.push(remainder as u64);
        if big.iter().all(|&limb| limb == 0) {
            break;
        }
    }
    let mut digits = chunks.pop().expect("one chunk").to_string().into_bytes();
    for chunk in chunks.iter().rev() {
        digits.extend_from_slice(format!("{chunk:019}").as_bytes());
    }
    digits
}

/// Any precision and any magnitude, one digit at a time. Slow, and only for huge values and
/// precisions above [`FAST_PRECISION`].
#[cold]
fn fixed_exact(mantissa: u64, exponent: i32, precision: usize) -> String {
    let shift = if exponent < 0 {
        exponent.unsigned_abs()
    } else {
        0
    };
    let mut digits = if exponent >= 0 {
        integer_digits(shifted(mantissa, exponent as u32))
    } else {
        let whole = if shift < 64 { mantissa >> shift } else { 0 };
        whole.to_string().into_bytes()
    };
    let point = digits.len();
    // The fraction is `rest / 2^shift`.
    let mut rest = shifted(
        if shift < 64 {
            mantissa & ((1 << shift) - 1)
        } else {
            mantissa
        },
        0,
    );
    let (limb, bit) = ((shift / 64) as usize, shift % 64);
    for _ in 0..precision {
        let mut carry = 0u128;
        for part in rest.iter_mut() {
            let product = u128::from(*part) * 10 + carry;
            *part = product as u64;
            carry = product >> 64;
        }
        // The digit is what moved above the point; take it out.
        let above =
            u128::from(rest[limb]) | u128::from(rest.get(limb + 1).copied().unwrap_or(0)) << 64;
        digits.push(b'0' + (above >> bit) as u8);
        rest[limb] &= (1 << bit) - 1;
        rest[limb + 1..].fill(0);
    }
    if shift > 0 && round_up(&rest, shift, digits[digits.len() - 1]) {
        let mut at = digits.len();
        loop {
            if at == 0 {
                digits.insert(0, b'1');
                break;
            }
            at -= 1;
            if digits[at] == b'9' {
                digits[at] = b'0';
            } else {
                digits[at] += 1;
                break;
            }
        }
    }
    if precision > 0 {
        // A carry may have added a digit in front.
        let point = point + (digits.len() - point - precision);
        digits.insert(point, b'.');
    }
    String::from_utf8(digits).expect("digits are ASCII")
}

/// Whether `rest / 2^shift` rounds the last digit up, half going to even.
fn round_up(rest: &Big, shift: u32, last: u8) -> bool {
    let half = shifted(1, shift - 1);
    match rest.iter().rev().cmp(half.iter().rev()) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Equal => last & 1 == 1,
        std::cmp::Ordering::Less => false,
    }
}

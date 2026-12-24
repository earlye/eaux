#pragma once

#include <array>
#include <bit>
#include <cmath>
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <cstring>

// MSVC's /arch:AVX2 defines __AVX2__ and allows the FMA intrinsics, but never defines __FMA__.
#if defined(__AVX2__) && (defined(__FMA__) || defined(_MSC_VER))
#include <immintrin.h>
#define EAUX_STATIC_FORMAT_SIMD_AVX2 1
#elif defined(__ARM_NEON) && defined(__aarch64__)
#include <arm_neon.h>
#define EAUX_STATIC_FORMAT_SIMD_NEON 1
#endif

namespace eaux::text::static_format::simd {

// How the SIMD path (simd_to and the table formatter) turns rounded values into characters. It is
// the caller's choice, as in fmt.simd_to<simd::vector_digits>(out, x), so that they can
// benchmark both on their own hardware. The output is the same either way.

// Digits are converted one value at a time with 64-bit integer operations. The default.
struct scalar_digits {};
// Digits are converted in NEON or AVX2 registers. One conversion covers the whole group, except
// with NEON in fields wider than 9 characters, where each conversion covers one value.
struct vector_digits {};

template <class T>
concept digit_policy = std::same_as<T, scalar_digits> || std::same_as<T, vector_digits>;

}  // namespace eaux::text::static_format::simd

// Opt-in SIMD path for %f fields with a fixed width: N fields are rounded in vector lanes (N is 4
// with AVX2, 2 with NEON). The caller's digit policy decides how the digits are converted and
// laid out: with integer operations on one value at a time (scalar_digits), or in NEON or AVX2
// registers (vector_digits).
// The lanes that this path cannot decide (NaN, infinity, a value that needs more characters than
// the field is wide, a scaled value of 10^15 or more) make the whole group return false, and the
// caller formats that group with the scalar path, so the output is identical either way.
namespace eaux::text::static_format::detail::simd {

#if defined(EAUX_STATIC_FORMAT_SIMD_AVX2) || defined(EAUX_STATIC_FORMAT_SIMD_NEON)
inline constexpr bool available = std::endian::native == std::endian::little;
#else
inline constexpr bool available = false;
#endif

#if defined(EAUX_STATIC_FORMAT_SIMD_AVX2)

struct vec {
  using type = __m256d;
  using mask = __m256d;
  static constexpr std::size_t lanes = 4;
  static type load(double const* p) noexcept { return _mm256_loadu_pd(p); }
  static void store(double* p, type v) noexcept { _mm256_storeu_pd(p, v); }
  static type set1(double x) noexcept { return _mm256_set1_pd(x); }
  static type abs(type a) noexcept { return _mm256_andnot_pd(_mm256_set1_pd(-0.0), a); }
  static type add(type a, type b) noexcept { return _mm256_add_pd(a, b); }
  static type sub(type a, type b) noexcept { return _mm256_sub_pd(a, b); }
  static type mul(type a, type b) noexcept { return _mm256_mul_pd(a, b); }
  static type div(type a, type b) noexcept { return _mm256_div_pd(a, b); }
  // a * b + c with one rounding.
  static type fma(type a, type b, type c) noexcept { return _mm256_fmadd_pd(a, b, c); }
  static type roundeven(type a) noexcept { return _mm256_round_pd(a, _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC); }
  static type floor(type a) noexcept { return _mm256_floor_pd(a); }
  static mask eq(type a, type b) noexcept { return _mm256_cmp_pd(a, b, _CMP_EQ_OQ); }
  static mask lt(type a, type b) noexcept { return _mm256_cmp_pd(a, b, _CMP_LT_OQ); }
  static mask gt(type a, type b) noexcept { return _mm256_cmp_pd(a, b, _CMP_GT_OQ); }
  static mask both(mask a, mask b) noexcept { return _mm256_and_pd(a, b); }
  // m ? b : a
  static type select(mask m, type a, type b) noexcept { return _mm256_blendv_pd(a, b, m); }
  static bool all(mask m) noexcept { return _mm256_movemask_pd(m) == 0xF; }
};

#elif defined(EAUX_STATIC_FORMAT_SIMD_NEON)

struct vec {
  using type = float64x2_t;
  using mask = uint64x2_t;
  static constexpr std::size_t lanes = 2;
  static type load(double const* p) noexcept { return vld1q_f64(p); }
  static void store(double* p, type v) noexcept { vst1q_f64(p, v); }
  static type set1(double x) noexcept { return vdupq_n_f64(x); }
  static type abs(type a) noexcept { return vabsq_f64(a); }
  static type add(type a, type b) noexcept { return vaddq_f64(a, b); }
  static type sub(type a, type b) noexcept { return vsubq_f64(a, b); }
  static type mul(type a, type b) noexcept { return vmulq_f64(a, b); }
  static type div(type a, type b) noexcept { return vdivq_f64(a, b); }
  static type fma(type a, type b, type c) noexcept { return vfmaq_f64(c, a, b); }
  static type roundeven(type a) noexcept { return vrndnq_f64(a); }
  static type floor(type a) noexcept { return vrndmq_f64(a); }
  static mask eq(type a, type b) noexcept { return vceqq_f64(a, b); }
  static mask lt(type a, type b) noexcept { return vcltq_f64(a, b); }
  static mask gt(type a, type b) noexcept { return vcgtq_f64(a, b); }
  static mask both(mask a, mask b) noexcept { return vandq_u64(a, b); }
  static type select(mask m, type a, type b) noexcept { return vbslq_f64(m, b, a); }
  static bool all(mask m) noexcept { return (vgetq_lane_u64(m, 0) & vgetq_lane_u64(m, 1)) == ~std::uint64_t{0}; }
};

#else

struct vec {
  static constexpr std::size_t lanes = 1;
};

#endif

inline constexpr std::size_t lanes = vec::lanes;

// The largest scaled value (value * 10^precision) the path handles: 15 digits, well inside the 53
// bits where a double holds integers exactly.
inline constexpr double max_scaled = 1e15;
inline constexpr std::size_t max_precision = 12;

constexpr double pow10(std::size_t n) noexcept {
  double x = 1;
  for (std::size_t i = 0; i < n; ++i) x *= 10;
  return x;
}

// Whether a %<width>.<precision>f field with this precision and width can take the vector path.
constexpr bool supports(std::size_t width, std::size_t precision) noexcept {
  return available && precision >= 1 && precision <= max_precision && width >= precision + 2;
}

// The eight ASCII digits of n < 10^8, first digit in the lowest byte.
inline std::uint64_t ascii8(std::uint32_t n) noexcept {
  std::uint64_t const high = n / 10000;
  std::uint64_t const low = n % 10000;
  std::uint64_t const v = high | (low << 32);
  std::uint64_t const hundreds = ((v * 10486) >> 20) & 0x0000007F0000007FULL;
  std::uint64_t const v2 = hundreds | ((v - hundreds * 100) << 16);
  std::uint64_t const tens = ((v2 * 103) >> 10) & 0x000F000F000F000FULL;
  std::uint64_t const v3 = tens | ((v2 - tens * 10) << 8);
  return v3 | 0x3030303030303030ULL;
}

#if defined(EAUX_STATIC_FORMAT_SIMD_AVX2) || defined(EAUX_STATIC_FORMAT_SIMD_NEON)

// The vector digit stage (simd::vector_digits).

#if defined(EAUX_STATIC_FORMAT_SIMD_AVX2)

// The 16 bytes that hold one value's digits, and then its field.
struct bytes {
  using type = __m128i;
  static type load(void const* p) noexcept { return _mm_loadu_si128(static_cast<__m128i const*>(p)); }
  static void store(void* p, type v) noexcept { _mm_storeu_si128(static_cast<__m128i*>(p), v); }
  static type set1(int x) noexcept { return _mm_set1_epi8(static_cast<char>(x)); }
  // An index of 0x80 gives a zero byte.
  static type shuffle(type v, type index) noexcept { return _mm_shuffle_epi8(v, index); }
  static type bit_or(type a, type b) noexcept { return _mm_or_si128(a, b); }
  static type eq(type a, type b) noexcept { return _mm_cmpeq_epi8(a, b); }
  // Signed comparison.
  static type lt(type a, type b) noexcept { return _mm_cmplt_epi8(a, b); }
  // m ? b : a
  static type select(type m, type a, type b) noexcept { return _mm_blendv_epi8(a, b, m); }
  // The index of the first byte that is not '0', or `cap` (below 16) if that comes first.
  static std::size_t first_nonzero(type digits, std::size_t cap) noexcept {
    auto const zeros = static_cast<std::uint32_t>(_mm_movemask_epi8(eq(digits, set1('0'))));
    return static_cast<std::size_t>(std::countr_zero(~zeros | (std::uint32_t{1} << cap)));
  }
};

// The eight ASCII digits of each n < 10^8, one value per 64-bit lane, first digit in the lowest
// byte: ascii8 in vector registers.
inline __m256i ascii8_lanes(__m256i n) noexcept {
  __m256i const high = _mm256_srli_epi64(_mm256_mul_epu32(n, _mm256_set1_epi64x(3518437209)), 45);  // n / 10000
  __m256i const low = _mm256_sub_epi64(n, _mm256_mul_epu32(high, _mm256_set1_epi64x(10000)));
  __m256i const v = _mm256_or_si256(high, _mm256_slli_epi64(low, 32));
  __m256i const hundreds = _mm256_srli_epi32(_mm256_mullo_epi32(v, _mm256_set1_epi32(10486)), 20);
  __m256i const v2 = _mm256_or_si256(
      hundreds, _mm256_slli_epi32(_mm256_sub_epi32(v, _mm256_mullo_epi32(hundreds, _mm256_set1_epi32(100))), 16));
  __m256i const tens = _mm256_srli_epi16(_mm256_mullo_epi16(v2, _mm256_set1_epi16(103)), 10);
  __m256i const v3 = _mm256_or_si256(
      tens, _mm256_slli_epi16(_mm256_sub_epi16(v2, _mm256_mullo_epi16(tens, _mm256_set1_epi16(10))), 8));
  return _mm256_or_si256(v3, _mm256_set1_epi8('0'));
}

// Puts the digits of lane k at the front of out[k]: 16 digits of high * 10^8 + low, or the 8
// digits of low when HasHigh is false (the other 8 bytes are then not this value's: they are
// zero or hold another lane's digits).
template <bool HasHigh>
inline void lane_digits([[maybe_unused]] vec::type high, vec::type low, bytes::type (&out)[vec::lanes]) noexcept {
  auto const digits = [](vec::type x) noexcept { return ascii8_lanes(_mm256_cvtepu32_epi64(_mm256_cvttpd_epi32(x))); };
  if constexpr (HasHigh) {
    __m256i const h = digits(high);
    __m256i const l = digits(low);
    __m256i const even = _mm256_unpacklo_epi64(h, l);  // lanes 0 and 2
    __m256i const odd = _mm256_unpackhi_epi64(h, l);   // lanes 1 and 3
    out[0] = _mm256_castsi256_si128(even);
    out[1] = _mm256_castsi256_si128(odd);
    out[2] = _mm256_extracti128_si256(even, 1);
    out[3] = _mm256_extracti128_si256(odd, 1);
  } else {
    __m256i const l = digits(low);
    out[0] = _mm256_castsi256_si128(l);
    out[1] = _mm_srli_si128(out[0], 8);
    out[2] = _mm256_extracti128_si256(l, 1);
    out[3] = _mm_srli_si128(out[2], 8);
  }
}

#else

// The 16 bytes that hold one value's digits, and then its field.
struct bytes {
  using type = uint8x16_t;
  static type load(void const* p) noexcept { return vld1q_u8(static_cast<std::uint8_t const*>(p)); }
  static void store(void* p, type v) noexcept { vst1q_u8(static_cast<std::uint8_t*>(p), v); }
  static type set1(int x) noexcept { return vdupq_n_u8(static_cast<std::uint8_t>(x)); }
  // An index of 0x80 gives a zero byte.
  static type shuffle(type v, type index) noexcept { return vqtbl1q_u8(v, index); }
  static type bit_or(type a, type b) noexcept { return vorrq_u8(a, b); }
  static type eq(type a, type b) noexcept { return vceqq_u8(a, b); }
  // Signed comparison.
  static type lt(type a, type b) noexcept { return vcltq_s8(vreinterpretq_s8_u8(a), vreinterpretq_s8_u8(b)); }
  // m ? b : a
  static type select(type m, type a, type b) noexcept { return vbslq_u8(m, b, a); }
  // The index of the first byte that is not '0', or `cap` (below 16) if that comes first.
  static std::size_t first_nonzero(type digits, std::size_t cap) noexcept {
    // Four bits of the result for each byte.
    uint8x8_t const nibbles = vshrn_n_u16(vreinterpretq_u16_u8(eq(digits, set1('0'))), 4);
    std::uint64_t const zeros = vget_lane_u64(vreinterpret_u64_u8(nibbles), 0);
    return static_cast<std::size_t>(std::countr_zero(~zeros | (std::uint64_t{1} << (4 * cap)))) / 4;
  }
};

// The eight ASCII digits of each n < 10^8, one value per 64-bit lane, first digit in the lowest
// byte: ascii8 in vector registers.
inline uint8x16_t ascii8_lanes(uint64x2_t n) noexcept {
  uint64x2_t const high = vshrq_n_u64(vmull_u32(vmovn_u64(n), vdup_n_u32(3518437209U)), 45);  // n / 10000
  uint64x2_t const low = vmlsl_u32(n, vmovn_u64(high), vdup_n_u32(10000));
  uint32x4_t const v = vreinterpretq_u32_u64(vorrq_u64(high, vshlq_n_u64(low, 32)));
  uint32x4_t const hundreds = vshrq_n_u32(vmulq_n_u32(v, 10486), 20);
  uint16x8_t const v2 = vreinterpretq_u16_u32(vorrq_u32(hundreds, vshlq_n_u32(vmlsq_n_u32(v, hundreds, 100), 16)));
  uint16x8_t const tens = vshrq_n_u16(vmulq_n_u16(v2, 103), 10);
  uint16x8_t const v3 = vorrq_u16(tens, vshlq_n_u16(vmlsq_n_u16(v2, tens, 10), 8));
  return vorrq_u8(vreinterpretq_u8_u16(v3), vdupq_n_u8('0'));
}

// Puts the digits of lane k at the front of out[k]: 16 digits of high * 10^8 + low, or the 8
// digits of low when HasHigh is false (the other 8 bytes are then not this value's: they are
// zero or hold another lane's digits).
template <bool HasHigh>
inline void lane_digits([[maybe_unused]] vec::type high, vec::type low, bytes::type (&out)[vec::lanes]) noexcept {
  uint64x2_t const l = vcvtq_u64_f64(low);
  if constexpr (HasHigh) {
    uint64x2_t const h = vcvtq_u64_f64(high);
    out[0] = ascii8_lanes(vzip1q_u64(h, l));
    out[1] = ascii8_lanes(vzip2q_u64(h, l));
  } else {
    out[0] = ascii8_lanes(l);
    out[1] = vextq_u8(out[0], out[0], 8);
  }
}

#endif

// Where the last (up to 16) characters of a field come from. The characters of a value are its
// `DigitCount` digits with a point before the last `Precision` of them; a field shows the end of that.
template <std::size_t Width, std::size_t Precision, std::size_t DigitCount>
struct field_window {
  static constexpr std::size_t shown = Width < 16 ? Width : 16;
  // Otherwise the index of the first character shown would be below zero.
  static_assert(shown <= DigitCount + 1);
  // For each byte of the field: the digit to copy (0x80 for none), its number for comparing with
  // the count of blanks (127 where there is no digit), and the point.
  struct table_type {
    std::array<std::uint8_t, 16> source{};
    std::array<std::uint8_t, 16> digit{};
    std::array<std::uint8_t, 16> point{};
  };
  static constexpr table_type table = [] {
    table_type t;
    for (std::size_t j = 0; j < 16; ++j) {
      t.source[j] = 0x80;
      t.digit[j] = 127;
      if (j >= shown) continue;
      std::size_t const i = DigitCount + 1 - shown + j;
      if (i == DigitCount - Precision) {
        t.point[j] = '.';
      } else {
        std::size_t const d = i < DigitCount - Precision ? i : i - 1;
        t.source[j] = t.digit[j] = static_cast<std::uint8_t>(d);
      }
    }
    return t;
  }();
};

// Writes one field from the digits of its value: blanks the leading zeros (keeping one integral
// digit), puts the sign before the first digit shown and inserts the point.
template <std::size_t Width, std::size_t Precision, char Fill, std::size_t DigitCount>
inline void put_field(bytes::type digits, bool negative, char* field) noexcept {
  using window = field_window<Width, Precision, DigitCount>;
  std::size_t const blank = bytes::first_nonzero(digits, DigitCount - 1 - Precision);
  auto const number = bytes::load(window::table.digit.data());
  auto text = bytes::bit_or(bytes::shuffle(digits, bytes::load(window::table.source.data())),
                            bytes::load(window::table.point.data()));
  // The sign goes in the last blanked place, the digit numbered blank - 1. A negative value that
  // gets here has such a place. When blank is 0 there is none (no digit is numbered -1), and the
  // value is not negative.
  auto const before_first = bytes::eq(number, bytes::set1(static_cast<int>(blank) - 1));
  auto const pad = bytes::select(before_first, bytes::set1(Fill), bytes::set1(negative ? '-' : Fill));
  text = bytes::select(bytes::lt(number, bytes::set1(static_cast<int>(blank))), text, pad);

  char buffer[16];
  bytes::store(buffer, text);
  if constexpr (Width <= 16) {
    std::memcpy(field, buffer, Width);
  } else {
    // Everything before the last 16 characters is fill, except that a 15-digit negative value
    // has its sign in the last of those.
    std::memset(field, Fill, Width - 16);
    if (negative && blank == 1) field[Width - 17] = '-';
    std::memcpy(field + (Width - 16), buffer, 16);
  }
}

// Formats `Count` values (at most `lanes`) as %<Width>.<Precision>f padded with `Fill`, writing
// field k at out + Offsets[k]. Returns false, with nothing written, unless every value is finite
// and its rendering fits the field, so a field never widens here.
template <std::size_t Width, std::size_t Precision, char Fill, std::size_t Count, std::array<std::size_t, Count> Offsets,
          ::eaux::text::static_format::simd::digit_policy Policy = ::eaux::text::static_format::simd::scalar_digits>
inline bool format_fixed(double const* values, char* out) noexcept {
  static_assert(supports(Width, Precision) && Count >= 1 && Count <= lanes);
  constexpr std::size_t digits = 16;
  constexpr double scale = pow10(Precision);
  // Beside the point and the sign of a negative value, a field has room for Width - 1 - negative
  // digits, so r must be below 10^(Width - 1 - negative), and below max_scaled. At least
  // Precision + 1 digits are always shown: where even those do not fit, the limit is 0.
  constexpr double limit_positive = Width - 1 >= Precision + 1 ? (Width - 1 >= 15 ? max_scaled : pow10(Width - 1)) : 0.0;
  constexpr double limit_negative = Width - 2 >= Precision + 1 ? (Width - 2 >= 15 ? max_scaled : pow10(Width - 2)) : 0.0;

  alignas(32) double x[lanes] = {};
  alignas(32) double limit[lanes];
  for (std::size_t k = 0; k < Count; ++k) x[k] = values[k];
  for (std::size_t k = 0; k < lanes; ++k) limit[k] = std::signbit(x[k]) ? limit_negative : limit_positive;

  auto const a = vec::abs(vec::load(x));
  auto const scaled = vec::mul(a, vec::set1(scale));
  // The product's rounding error, exactly. scaled + error is the true a * 10^Precision.
  auto const error = vec::fma(a, vec::set1(scale), vec::sub(vec::set1(0.0), scaled));
  auto const nearest = vec::roundeven(scaled);
  auto const diff = vec::sub(scaled, nearest);
  auto const zero = vec::set1(0.0);
  auto const one = vec::set1(1.0);
  auto const half = vec::set1(0.5);
  // |diff| < 1/2 leaves the rounding as it is: the error is under half a unit of the last place of
  // `scaled`, and for |scaled| >= 1 diff is a whole number of those units. (Below 1, nearest is 0
  // and diff is `scaled` itself, so it is a tie only if it is exactly 1/2.) Only an exact tie of
  // `scaled` is decided by the sign of the error (and a true tie rounds to even, which roundeven
  // already did).
  auto const up = vec::both(vec::eq(diff, half), vec::gt(error, zero));
  auto const down = vec::both(vec::eq(diff, vec::sub(zero, half)), vec::lt(error, zero));
  auto const r = vec::sub(vec::add(nearest, vec::select(up, zero, one)), vec::select(down, zero, one));
  // Comparisons with NaN are false, so NaN and infinity fail here too.
  if (!vec::all(vec::lt(r, vec::load(limit)))) return false;

  // A field of 9 or fewer characters holds r < 10^8, so the high 8 digits are always zero and are
  // not converted.
  constexpr bool has_high = Width > 9;
  auto high = zero;
  auto low = r;
  if constexpr (has_high) {
    high = vec::floor(vec::div(r, vec::set1(1e8)));
    low = vec::fma(vec::sub(zero, high), vec::set1(1e8), r);
  }

  if constexpr (std::same_as<Policy, ::eaux::text::static_format::simd::vector_digits>) {
    bytes::type digit_lanes[lanes];
    lane_digits<has_high>(high, low, digit_lanes);
    for (std::size_t k = 0; k < Count; ++k) {
      put_field<Width, Precision, Fill, has_high ? 16 : 8>(digit_lanes[k], std::signbit(values[k]), out + Offsets[k]);
    }
  } else {
    alignas(32) double high_out[lanes];
    alignas(32) double low_out[lanes];
    if constexpr (has_high) vec::store(high_out, high);
    vec::store(low_out, low);

    for (std::size_t k = 0; k < Count; ++k) {
      std::uint64_t word[2] = {0x3030303030303030ULL, ascii8(static_cast<std::uint32_t>(low_out[k]))};
      if constexpr (has_high) word[0] = ascii8(static_cast<std::uint32_t>(high_out[k]));
      // The leading zeros of the 16 digits, but keep one integral digit.
      std::uint64_t const z0 = word[0] ^ 0x3030303030303030ULL;
      std::uint64_t const z1 = word[1] ^ 0x3030303030303030ULL;
      std::size_t const first = z0 != 0 ? static_cast<std::size_t>(std::countr_zero(z0)) / 8
                                        : (z1 != 0 ? 8 + static_cast<std::size_t>(std::countr_zero(z1)) / 8 : digits);
      std::size_t const blank = first < digits - 1 - Precision ? first : digits - 1 - Precision;
      constexpr std::uint64_t fill = 0x0101010101010101ULL * static_cast<unsigned char>(Fill);
      std::uint64_t const m0 = blank >= 8 ? ~std::uint64_t{0} : (std::uint64_t{1} << (8 * blank)) - 1;
      std::uint64_t const m1 = blank > 8 ? (std::uint64_t{1} << (8 * (blank - 8))) - 1 : 0;
      word[0] = (word[0] & ~m0) | (fill & m0);
      word[1] = (word[1] & ~m1) | (fill & m1);

      char d[digits];
      std::memcpy(d, word, 16);
      char t[digits + 1];
      std::memcpy(t, d, digits - Precision);
      t[digits - Precision] = '.';
      std::memcpy(t + digits - Precision + 1, d + digits - Precision, Precision);
      t[blank - 1] = std::signbit(values[k]) ? '-' : Fill;

      char* const field = out + Offsets[k];
      if constexpr (Width <= digits + 1) {
        std::memcpy(field, t + (digits + 1 - Width), Width);
      } else {
        std::memset(field, Fill, Width - (digits + 1));
        std::memcpy(field + (Width - (digits + 1)), t, digits + 1);
      }
    }
  }
  return true;
}

#else

template <std::size_t Width, std::size_t Precision, char Fill, std::size_t Count, std::array<std::size_t, Count> Offsets,
          ::eaux::text::static_format::simd::digit_policy Policy = ::eaux::text::static_format::simd::scalar_digits>
inline bool format_fixed(double const*, char*) noexcept {
  return false;
}

#endif

}  // namespace eaux::text::static_format::detail::simd

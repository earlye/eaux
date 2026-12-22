#pragma once

#include <array>
#include <bit>
#include <cmath>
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

// Opt-in SIMD path for %f fields with a fixed width: N fields are rounded in vector lanes (N is 4
// with AVX2, 2 with NEON), and a lane's digits are laid out with a few integer operations. The
// lanes that this path cannot decide (NaN, infinity, a value that needs more characters than the
// field is wide, a scaled value of 10^15 or more) make the whole group return false, and the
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

// Formats `Count` values (at most `lanes`) as %<Width>.<Precision>f padded with `Fill`, writing
// field k at out + Offsets[k]. Returns false, with nothing written, unless every value is finite
// and its rendering fits the field, so a field never widens here.
template <std::size_t Width, std::size_t Precision, char Fill, std::size_t Count, std::array<std::size_t, Count> Offsets>
inline bool format_fixed(double const* values, char* out) noexcept {
  static_assert(supports(Width, Precision) && Count >= 1 && Count <= lanes);
  constexpr std::size_t digits = 16;
  constexpr double scale = pow10(Precision);
  // r < 10^(Width - 1 - negative): at most Width - 1 - negative digits, of which at least
  // Precision + 1 are shown, so a field holds the digits, the point and the sign.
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
  alignas(32) double high_out[lanes];
  alignas(32) double low_out[lanes];
  if constexpr (has_high) {
    auto const high = vec::floor(vec::div(r, vec::set1(1e8)));
    vec::store(high_out, high);
    vec::store(low_out, vec::fma(vec::sub(zero, high), vec::set1(1e8), r));
  } else {
    vec::store(low_out, r);
  }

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
  return true;
}

#else

template <std::size_t Width, std::size_t Precision, char Fill, std::size_t Count, std::array<std::size_t, Count> Offsets>
inline bool format_fixed(double const*, char*) noexcept {
  return false;
}

#endif

}  // namespace eaux::text::static_format::detail::simd

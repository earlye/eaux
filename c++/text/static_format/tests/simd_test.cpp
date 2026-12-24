#include <eaux/text/static_format/static_format.hpp>

#include <doctest/doctest.h>

#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <iterator>
#include <cstring>
#include <limits>
#include <random>
#include <string>
#include <utility>
#include <vector>

// The opt-in SIMD path (simd_to) must write what the scalar path (to) writes, byte for byte, under
// both digit policies, with or without vector instructions in the build (without them it is the
// scalar path).

using namespace eaux::text::static_format::literals;
namespace simd = eaux::text::static_format::detail::simd;
using eaux::text::static_format::simd::scalar_digits;
using eaux::text::static_format::simd::vector_digits;

// Without these, a build that lost its vector instructions would pass every test on the scalar
// path. CMake defines the macro when EAUX_STATIC_FORMAT_AVX2 is on; arm64 always has NEON.
#if defined(EAUX_STATIC_FORMAT_EXPECT_AVX2)
static_assert(simd::available && simd::lanes == 4);
#elif defined(__aarch64__)
static_assert(simd::available);
#endif

namespace {

// Values around the cases the vector path decides specially: ties of the scaled value, field
// widths, signed zeros, non-finite values and magnitudes past 10^15.
std::vector<double> edge_values() {
  std::vector<double> v = {0.0,
                           -0.0,
                           std::numeric_limits<double>::quiet_NaN(),
                           -std::numeric_limits<double>::quiet_NaN(),
                           std::numeric_limits<double>::infinity(),
                           -std::numeric_limits<double>::infinity(),
                           std::numeric_limits<double>::denorm_min(),
                           -std::numeric_limits<double>::denorm_min(),
                           std::numeric_limits<double>::min(),
                           std::numeric_limits<double>::max(),
                           -std::numeric_limits<double>::max(),
                           std::numeric_limits<double>::epsilon(),
                           0.5,
                           1.5,
                           2.5,
                           0.125,
                           0.375,
                           0.0005,
                           0.0015,
                           0.0025,
                           -0.0005,
                           -0.0015,
                           0.00049999999999999,
                           0.00050000000000001,
                           0.05,
                           0.15,
                           0.25,
                           0.35,
                           1.005,
                           2.675,
                           1.0 / 3,
                           2.0 / 3,
                           0x1p52,
                           0x1p53,
                           0x1p-1074,
                           123456789.123456789,
                           999999999999999.0,
                           1e15,
                           1e15 + 2,
                           9.99999999999999e14,
                           1e16,
                           1e300,
                           1e-300};
  // Powers of ten, with their neighbours and the values that round up to them at the common
  // precisions: these are the edges of a field's width.
  for (int e = -12; e <= 17; ++e) {
    double const p = std::strtod(("1e" + std::to_string(e)).c_str(), nullptr);
    for (double const base : {p, 5 * p, 9.5 * p}) {
      for (double const x : {base, std::nextafter(base, 0.0), std::nextafter(base, 2 * base)}) {
        v.push_back(x);
        v.push_back(-x);
      }
    }
  }
  for (int digits = 1; digits <= 17; ++digits) {
    for (int decimals = 0; decimals <= 7; ++decimals) {
      std::string const nines(static_cast<std::size_t>(digits), '9');
      std::string const tail(static_cast<std::size_t>(decimals), '9');
      for (char const* suffix : {"", "5", "49999", "50001", "4999999999", "5000000001"}) {
        double const x = std::strtod((nines + "." + tail + suffix).c_str(), nullptr);
        v.push_back(x);
        v.push_back(-x);
      }
    }
  }
  return v;
}

std::vector<double> pool() {
  static std::vector<double> const edges = edge_values();
  std::vector<double> v = edges;
  std::mt19937_64 rng(20261213);
  std::uniform_real_distribution<double> unit(-1.0, 1.0);
  for (int i = 0; i < 4000; ++i) {
    double const mantissa = unit(rng);
    int const exponent = static_cast<int>(rng() % 24) - 8;
    v.push_back(mantissa * std::pow(10.0, exponent));
  }
  // Exact decimal ties and near ties at 1 to 6 decimals.
  for (int i = 0; i < 2000; ++i) {
    int const decimals = 1 + static_cast<int>(rng() % 6);
    std::string s = std::to_string(rng() % 100000) + ".";
    for (int d = 0; d < decimals; ++d) s += static_cast<char>('0' + rng() % 10);
    s += "5";
    double const x = std::strtod(s.c_str(), nullptr);
    v.push_back(x);
    v.push_back(std::nextafter(x, 0.0));
    v.push_back(std::nextafter(x, 1e300));
  }
  return v;
}

template <class Digits, class Format, class... Args>
void same_with(Format const& f, Args const&... args) {
  char scalar[2048];
  char vector[2048];
  std::memset(scalar, 0x55, sizeof scalar);
  std::memset(vector, 0x55, sizeof vector);
  char* const scalar_end = f.to(scalar + 8, args...);
  char* const vector_end = f.template simd_to<Digits>(vector + 8, args...);
  std::string const expected(scalar + 8, scalar_end);
  std::string const actual(vector + 8, vector_end);
  CHECK(actual == expected);
  // Whole buffers: bytes before the start and after the end must stay untouched.
  CHECK(std::memcmp(scalar, vector, sizeof scalar) == 0);
}

template <class Format, class... Args>
void same(Format const& f, Args const&... args) {
  same_with<scalar_digits>(f, args...);
  same_with<vector_digits>(f, args...);
  // The output of simd_to without a policy matches to() too.
  char expected[2048];
  char actual[2048];
  std::string const a(expected, f.to(expected, args...));
  std::string const b(actual, f.simd_to(actual, args...));
  CHECK(a == b);
}

template <std::size_t N, class Format, class T = double>
void differential(Format const& f, std::uint64_t seed, int rows = 3000) {
  static std::vector<double> const values = pool();
  std::mt19937_64 rng(seed);
  for (int i = 0; i < rows; ++i) {
    std::array<T, N> row;
    for (auto& x : row) x = static_cast<T>(values[rng() % values.size()]);
    // Most rows have no wide or non-finite values, so the vector path is taken as well.
    if (i % 3 == 0) {
      for (auto& x : row) x = static_cast<T>(std::fmod(static_cast<double>(x), 9000.0));
    }
    [&]<std::size_t... K>(std::index_sequence<K...>) { same(f, row[K]...); }(std::make_index_sequence<N>{});
  }
}

}  // namespace

TEST_CASE("simd_to matches to on rows of fixed-width %f fields") {
  differential<4>("%8.3f %8.3f %8.3f %8.3f"_pfmt, 1);
  differential<4>("{:8.3f} {:8.3f} {:8.3f} {:8.3f}"_bfmt, 2);
  differential<4>("{:10.4f}|{:10.4f}|{:10.4f}|{:10.4f}"_bfmt, 3);
  differential<5>("%6.1f,%6.1f,%6.1f,%6.1f,%6.1f\n"_pfmt, 4);
  differential<3>("{:>12.6f}{:>12.6f}{:>12.6f}"_bfmt, 5);
  differential<7>("%9.2f%9.2f%9.2f%9.2f%9.2f%9.2f%9.2f"_pfmt, 6);
  differential<3>("{:*>9.2f}{:*>9.2f}{:*>9.2f}"_bfmt, 7);
  differential<3>("%20.12f%20.12f%20.12f"_pfmt, 8);
  differential<2>("%4.2f %4.2f"_pfmt, 9);
  differential<4>("%8.3F %8.3F %8.3F %8.3F"_pfmt, 10);
  differential<1>("%8.3f"_pfmt, 11);
  differential<3>("%8f %8f %8f"_pfmt, 12);
  differential<2>("%16.12f%16.12f"_pfmt, 13);
  differential<3>("%17.3f%17.3f%17.3f"_pfmt, 14);
  differential<3>("%18.3f%18.3f%18.3f"_pfmt, 15);
  differential<3>("{:0>10.3f}{:0>10.3f}{:0>10.3f}"_bfmt, 16);
  differential<4>("%5.2f %5.2f %5.2f %5.2f"_pfmt, 17);
  differential<3>("%8.3f %9.3f %8.3f"_pfmt, 18);
  differential<2>("{:*>8.3f}{: >8.3f}"_bfmt, 19);
  differential<4>("%3.1f %3.1f %3.1f %3.1f"_pfmt, 20);
  differential<2>("{1:8.3f}{0:8.3f}"_bfmt, 21);
}

namespace {

template <class Digits, class Format>
void every_iterator(Format const& row, std::array<double, 4> const& v, std::string const& expected) {
  std::string s(expected.size() + 4, '\x55');
  auto const s_end = row.template simd_to<Digits>(s.begin(), v[0], v[1], v[2], v[3]);
  CHECK(s_end - s.begin() == static_cast<std::ptrdiff_t>(expected.size()));
  CHECK(s.substr(0, expected.size()) == expected);
  CHECK(s.substr(expected.size()) == std::string(4, '\x55'));

  std::vector<char> vec(expected.size() + 4, '\x55');
  auto const vec_end = row.template simd_to<Digits>(vec.begin(), v[0], v[1], v[2], v[3]);
  CHECK(vec_end - vec.begin() == static_cast<std::ptrdiff_t>(expected.size()));
  CHECK(std::string(vec.begin(), vec.begin() + static_cast<std::ptrdiff_t>(expected.size())) == expected);
  CHECK(vec[expected.size()] == '\x55');

  std::string appended;
  row.template simd_to<Digits>(std::back_inserter(appended), v[0], v[1], v[2], v[3]);
  CHECK(appended == expected);

  for (std::size_t shift = 1; shift < 8; ++shift) {
    char raw[2048];
    std::memset(raw, 0x55, sizeof raw);
    char* const end = row.template simd_to<Digits>(raw + shift, v[0], v[1], v[2], v[3]);
    CHECK(std::string(raw + shift, end) == expected);
    CHECK(raw[shift - 1] == 0x55);
    CHECK(*end == 0x55);
  }
}

}  // namespace

TEST_CASE("simd_to works with each kind of output iterator and any alignment") {
  static std::vector<double> const values = pool();
  auto const row = "%8.3f %8.3f %8.3f %8.3f\n"_pfmt;
  std::mt19937_64 rng(44);
  for (int i = 0; i < 500; ++i) {
    std::array<double, 4> v;
    for (auto& x : v) x = i % 5 == 0 ? values[rng() % values.size()] : std::fmod(values[rng() % values.size()], 9000.0);
    std::string const expected = row(v[0], v[1], v[2], v[3]);

    every_iterator<scalar_digits>(row, v, expected);
    every_iterator<vector_digits>(row, v, expected);
  }
}

TEST_CASE("simd_to matches to on fields that never take the vector path") {
  differential<4>("%-8.3f %-8.3f %-8.3f %-8.3f"_pfmt, 21);
  differential<4>("%+8.3f %+8.3f %+8.3f %+8.3f"_pfmt, 22);
  differential<4>("%08.3f %08.3f %08.3f %08.3f"_pfmt, 23);
  differential<3>("%.3f %.3f %.3f"_pfmt, 24);
  differential<3>("%8.0f %8.0f %8.0f"_pfmt, 26);
  differential<3>("%#8.0f %#8.0f %#8.0f"_pfmt, 27);
  differential<3>("{:^9.2f}{:^9.2f}{:^9.2f}"_bfmt, 28);
  differential<3>("%8.3e %8.3e %8.3e"_pfmt, 29);
  differential<3>("%8.3g %8.3g %8.3g"_pfmt, 30);
  differential<3>("%3.2f %3.2f %3.2f"_pfmt, 31);
}

TEST_CASE("simd_to matches to on float arguments and mixed rows") {
  differential<4, decltype("%8.3f %8.3f %8.3f %8.3f"_pfmt), float>("%8.3f %8.3f %8.3f %8.3f"_pfmt, 41);
  static std::vector<double> const values = pool();
  std::mt19937_64 rng(42);
  for (int i = 0; i < 3000; ++i) {
    auto const pick = [&] { return std::fmod(values[rng() % values.size()], i % 2 ? 90000.0 : 1e30); };
    same("%-6s|%8.3f %8.3f|%d|%8.3f %8.3f|%5.1f%%\n"_pfmt, "ab", pick(), pick(), i, pick(), pick(), pick());
    same("{:<6}|{:8.3f} {:8.3f}|{}|{:8.3f} {:8.3f}\n"_bfmt, "name", pick(), static_cast<float>(pick()), i, pick(),
         pick());
    same("{:8.3f}{:8.3f}{:8.3f}{:8.3f}{:8.3f}"_bfmt, pick(), 1.5f, pick(), pick(), pick());
  }
}

TEST_CASE("simd_to matches to on a wide row") {
  static std::vector<double> const values = pool();
  std::mt19937_64 rng(43);
  auto const row = "%-12s%-12s"
                   "%10.4f%10.4f%10.4f%10.4f%10.4f%10.4f%10.4f"
                   "%10.4f%10.4f%10.4f%10.4f%10.4f%10.4f%10.4f"
                   "%10.4f%10.4f%10.4f%10.4f%10.4f%10.4f%10.4f"
                   "%10.4f%10.4f%10.4f%10.4f%10.4f%10.4f%10.4f\n"_pfmt;
  for (int i = 0; i < 2000; ++i) {
    std::array<double, 28> v;
    for (auto& x : v) x = i % 4 == 0 ? values[rng() % values.size()] : std::fmod(values[rng() % values.size()], 90000.0);
    [&]<std::size_t... K>(std::index_sequence<K...>) { same(row, "alpha", "beta", v[K]...); }(std::make_index_sequence<28>{});
  }
}

namespace {

template <std::size_t Width, std::size_t Count>
constexpr std::array<std::size_t, Count> field_offsets() {
  std::array<std::size_t, Count> a{};
  for (std::size_t k = 0; k < Count; ++k) a[k] = k * Width;
  return a;
}

// Calls the kernel directly on groups of Count values and checks, against snprintf, that it
// returns true exactly when every value is finite and fits the field, that it then writes the
// right bytes and nothing else, and that it writes nothing when it returns false.
template <std::size_t Width, std::size_t Precision, char Fill, std::size_t Count, class Digits>
void kernel_group(std::uint64_t seed) {
  static std::vector<double> const values = pool();
  constexpr auto offsets = field_offsets<Width, Count>();
  std::mt19937_64 rng(seed);
  int taken = 0;
  for (int i = 0; i < 4000; ++i) {
    double v[Count];
    bool eligible = true;
    std::string expected;
    for (std::size_t k = 0; k < Count; ++k) {
      double x = values[rng() % values.size()];
      // Mostly values that fit, so that groups where every lane is eligible are common.
      if (i % 4 != 0) x = std::fmod(x, std::pow(10.0, static_cast<double>(Width) - static_cast<double>(Precision) - 3));
      v[k] = x;
      char text[512];
      std::snprintf(text, sizeof text, "%.*f", static_cast<int>(Precision), x);
      std::size_t const len = std::strlen(text);
      bool const negative = text[0] == '-';
      if (!std::isfinite(x) || len > Width || len - 1 - (negative ? 1 : 0) > 15) {
        eligible = false;
        continue;
      }
      expected += std::string(Width - len, Fill) + text;
    }
    char buffer[Count * Width + 16];
    std::memset(buffer, 0x55, sizeof buffer);
    bool const took = simd::format_fixed<Width, Precision, Fill, Count, offsets, Digits>(v, buffer);
    CHECK(took == eligible);
    char reference[Count * Width + 16];
    std::memset(reference, 0x55, sizeof reference);
    if (eligible) {
      ++taken;
      std::memcpy(reference, expected.data(), expected.size());
    }
    CHECK(std::memcmp(buffer, reference, sizeof buffer) == 0);
  }
  CHECK(taken > 0);
}

template <std::size_t Width, std::size_t Precision, char Fill, std::size_t... C>
void kernel_counts(std::uint64_t seed, std::index_sequence<C...>) {
  (kernel_group<Width, Precision, Fill, C + 1, scalar_digits>(seed + C), ...);
  (kernel_group<Width, Precision, Fill, C + 1, vector_digits>(seed + C), ...);
}

// Count 1 to the number of lanes.
template <std::size_t Width, std::size_t Precision, char Fill = ' '>
void kernel_all_counts(std::uint64_t seed) {
  kernel_counts<Width, Precision, Fill>(seed, std::make_index_sequence<simd::lanes>{});
}

}  // namespace

TEST_CASE("the vector kernel agrees with snprintf for every group size and field shape") {
  if constexpr (simd::available) {
    kernel_all_counts<8, 3>(100);
    kernel_all_counts<8, 3, '*'>(101);
    kernel_all_counts<8, 3, '0'>(102);
    kernel_all_counts<3, 1>(103);       // Width == Precision + 2
    kernel_all_counts<14, 12>(104);     // Width == Precision + 2, the largest precision
    kernel_all_counts<5, 3>(105);       // Width == Precision + 2
    kernel_all_counts<10, 1>(106);
    kernel_all_counts<16, 12>(107);
    kernel_all_counts<17, 3>(108);
    kernel_all_counts<18, 3>(109);
    kernel_all_counts<18, 12, '#'>(110);
    kernel_all_counts<20, 4>(111);
    kernel_all_counts<24, 6, '-'>(112);
  } else {
    CHECK_FALSE(simd::available);
  }
}

namespace {

// Values whose scaled form has every number of digits from 1 to 16, so that every count of
// leading zeros in both halves of eight digits occurs: whole, on a tie, and next to a tie.
[[maybe_unused]] std::vector<double> digit_values(std::size_t precision) {
  std::vector<double> v;
  std::mt19937_64 rng(20261221 + precision);
  double const scale = simd::pow10(precision);
  auto const add = [&](double scaled) {
    for (double const x : {scaled / scale, (scaled + 0.5) / scale}) {
      for (double const y : {x, std::nextafter(x, 0.0), std::nextafter(x, 1e300)}) {
        v.push_back(y);
        v.push_back(-y);
      }
    }
  };
  add(0.0);
  std::uint64_t power = 1;
  for (int digits = 1; digits <= 16; ++digits, power *= 10) {
    add(static_cast<double>(power));
    add(static_cast<double>(power * 10 - 1));
    add(static_cast<double>(power + rng() % (power * 9)));
    add(static_cast<double>(power + rng() % (power * 9)));
  }
  // Around 10^8, where the two halves meet.
  for (std::uint64_t const scaled : {99999999ULL, 100000000ULL, 100000001ULL, 199999999ULL, 100000000000000ULL,
                                     100000001000000ULL, 999999990000000ULL, 999999999999999ULL}) {
    add(static_cast<double>(scaled));
  }
  return v;
}

template <class Digits, std::size_t Width, std::size_t Precision, char Fill>
void sweep(std::vector<double> const& values) {
  constexpr std::size_t n = simd::lanes;
  constexpr auto offsets = field_offsets<Width, n>();
  for (std::size_t i = 0; i < values.size(); ++i) {
    double v[n];
    std::string expected;
    bool eligible = true;
    for (std::size_t k = 0; k < n; ++k) {
      // Every value goes through every lane.
      v[k] = values[(i + k) % values.size()];
      char text[512];
      std::snprintf(text, sizeof text, "%.*f", static_cast<int>(Precision), v[k]);
      std::size_t const len = std::strlen(text);
      if (len > Width || len - 1 - (text[0] == '-' ? 1 : 0) > 15) {
        eligible = false;
      } else {
        expected += std::string(Width - len, Fill) + text;
      }
    }
    char buffer[n * Width + 16];
    std::memset(buffer, 0x55, sizeof buffer);
    bool const took = simd::format_fixed<Width, Precision, Fill, n, offsets, Digits>(v, buffer);
    CHECK(took == eligible);
    std::string const reference = (eligible ? expected : std::string(n * Width, '\x55')) + std::string(16, '\x55');
    CHECK(std::string(buffer, sizeof buffer) == reference);
  }
}

// Every width from the narrowest (Precision + 2) past the widest that a value can fill.
template <std::size_t Precision, std::size_t... W>
void sweep_widths(std::index_sequence<W...>) {
  auto const values = digit_values(Precision);
  (sweep<scalar_digits, Precision + 2 + W, Precision, ' '>(values), ...);
  (sweep<vector_digits, Precision + 2 + W, Precision, ' '>(values), ...);
  (sweep<vector_digits, Precision + 2 + W, Precision, '*'>(values), ...);
}

template <std::size_t... P>
void sweep_precisions(std::index_sequence<P...>) {
  (sweep_widths<P + 1>(std::make_index_sequence<22 - (P + 1)>{}), ...);
}

}  // namespace

TEST_CASE("both digit policies agree with snprintf at every width and precision") {
  if constexpr (simd::available) {
    // Precisions 1 to 12 and widths up to 23.
    sweep_precisions(std::make_index_sequence<simd::max_precision>{});
  } else {
    CHECK_FALSE(simd::available);
  }
}

TEST_CASE("the vector kernel decides what it can and declines the rest") {
  if constexpr (simd::available) {
    constexpr std::array<std::size_t, 1> at{0};
    char out[32];
    auto const one = [&](double x) { return simd::format_fixed<8, 3, ' ', 1, at>(&x, out); };
    CHECK(one(1.5));
    CHECK(std::string(out, 8) == "   1.500");
    CHECK(one(-0.0));
    CHECK(std::string(out, 8) == "  -0.000");
    CHECK(one(9999.9994));
    CHECK(std::string(out, 8) == "9999.999");
    CHECK(one(-999.9994));
    CHECK(std::string(out, 8) == "-999.999");
    CHECK_FALSE(one(9999.9996));
    CHECK_FALSE(one(100000.0));
    CHECK_FALSE(one(-1000.0));
    CHECK_FALSE(one(std::numeric_limits<double>::quiet_NaN()));
    CHECK_FALSE(one(std::numeric_limits<double>::infinity()));
    CHECK_FALSE(one(-std::numeric_limits<double>::infinity()));
    CHECK_FALSE(one(1e300));
  } else {
    CHECK_FALSE(simd::available);
  }
}

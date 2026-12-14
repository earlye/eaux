#include <eaux/text/static_format/static_format.hpp>

#include <doctest/doctest.h>

#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <random>
#include <string>
#include <utility>
#include <vector>

// The opt-in SIMD path (simd_to) must write what the scalar path (to) writes, byte for byte, with
// or without vector instructions in the build (without them it is the scalar path).

using namespace eaux::text::static_format::literals;
namespace simd = eaux::text::static_format::detail::simd;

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

template <class Format, class... Args>
void same(Format const& f, Args const&... args) {
  char scalar[2048];
  char vector[2048];
  std::memset(scalar, 0x55, sizeof scalar);
  std::memset(vector, 0x55, sizeof vector);
  char* const scalar_end = f.to(scalar, args...);
  char* const vector_end = f.simd_to(vector, args...);
  std::string const expected(scalar, scalar_end);
  std::string const actual(vector, vector_end);
  CHECK(actual == expected);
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
}

TEST_CASE("simd_to matches to on fields that never take the vector path") {
  differential<4>("%-8.3f %-8.3f %-8.3f %-8.3f"_pfmt, 21);
  differential<4>("%+8.3f %+8.3f %+8.3f %+8.3f"_pfmt, 22);
  differential<4>("%08.3f %08.3f %08.3f %08.3f"_pfmt, 23);
  differential<3>("%.3f %.3f %.3f"_pfmt, 24);
  differential<3>("%8f %8f %8f"_pfmt, 25);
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

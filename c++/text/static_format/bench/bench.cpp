// static_format against snprintf, std::format and fmt's compiled formats. Informational: there
// is no pass/fail bar. Each workload writes into a preallocated buffer, and a second set returns
// std::string. Inputs rotate through small tables so nothing folds to a constant.
#include <eaux/text/static_format/static_format.hpp>
#include <eaux/text/static_format/table.hpp>

#include <benchmark/benchmark.h>
#include <fmt/compile.h>
#include <fmt/format.h>

#include <array>
#include <cmath>
#include <cstddef>
#include <cstdio>
#include <format>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace eaux::text::static_format::literals;
using eaux::text::ascii_string_view;
using eaux::text::static_format::simd::scalar_digits;
using eaux::text::static_format::simd::vector_digits;

namespace {

// The inlining preset of every to() and str() call below (see inlining.hpp). CMake's
// EAUX_STATIC_FORMAT_BENCH_INLINING sets it; simd_to and table() take no inlining policy.
#ifndef EAUX_BENCH_INLINING
#define EAUX_BENCH_INLINING default_policy
#endif
constexpr auto bench_policy = eaux::text::static_format::inlining::EAUX_BENCH_INLINING;

constexpr std::size_t table_size = 64;

struct inputs {
  std::array<unsigned, table_size> bytes{};
  std::array<int, table_size> ints{};
  std::array<double, table_size> doubles{};
  std::array<double, table_size> sci{};  // 17 significant digits, magnitudes 1e-9 to 1e9
  std::array<std::string, table_size> names;
  std::array<std::string_view, table_size> views{};
  std::array<ascii_string_view, table_size> ascii{};
};

inputs const& data() {
  static inputs const d = [] {
    inputs in;
    unsigned state = 12345;
    auto const next = [&] { return state = state * 1103515245u + 12345u; };
    for (std::size_t i = 0; i < table_size; ++i) {
      in.bytes[i] = next() >> 24;
      in.ints[i] = static_cast<int>(next() >> 20) - 2048;
      in.doubles[i] = static_cast<double>(static_cast<int>(next() >> 8)) / 4096.0 - 1000.0;
      double const mantissa = 1.0 + static_cast<double>(next()) / 4294967296.0 * 9.0;
      int const exponent = static_cast<int>(next() >> 16) % 19 - 9;
      in.sci[i] = (next() & 0x10000u ? -mantissa : mantissa) * std::pow(10.0, exponent);
      in.names[i] = "member_" + std::to_string(next() % 1000);
      in.views[i] = in.names[i];
      in.ascii[i] = *ascii_string_view::from(in.names[i]);
    }
    return in;
  }();
  return d;
}

// Rotates through the tables; the mask keeps the 28-wide row window in bounds.
#define BENCH(name, ...)                                    \
  void name(benchmark::State& state) {                      \
    auto const& d = data();                                 \
    char buffer[1024];                                      \
    std::size_t i = 0;                                      \
    for (auto _ : state) {                                  \
      std::size_t const k = i++ & 31;                       \
      auto result = (__VA_ARGS__);                          \
      benchmark::DoNotOptimize(result);                     \
      benchmark::DoNotOptimize(buffer);                     \
      (void)k;                                              \
    }                                                       \
  }                                                         \
  BENCHMARK(name)

// "0x%02X"
BENCH(hex_snprintf, std::snprintf(buffer, sizeof buffer, "0x%02X", d.bytes[k]));
BENCH(hex_std_format_to, std::format_to(buffer, "0x{:02X}", d.bytes[k]));
BENCH(hex_fmt_compile, fmt::format_to(buffer, FMT_COMPILE("0x{:02X}"), d.bytes[k]));
BENCH(hex_pfmt, "0x%02X"_pfmt.to<bench_policy>(buffer, d.bytes[k]));
BENCH(hex_bfmt, "0x{:02X}"_bfmt.to<bench_policy>(buffer, d.bytes[k]));

// "%8.3f"
BENCH(float_snprintf, std::snprintf(buffer, sizeof buffer, "%8.3f", d.doubles[k]));
BENCH(float_std_format_to, std::format_to(buffer, "{:8.3f}", d.doubles[k]));
BENCH(float_fmt_compile, fmt::format_to(buffer, FMT_COMPILE("{:8.3f}"), d.doubles[k]));
BENCH(float_pfmt, "%8.3f"_pfmt.to<bench_policy>(buffer, d.doubles[k]));
BENCH(float_bfmt, "{:8.3f}"_bfmt.to<bench_policy>(buffer, d.doubles[k]));

// Shortest round-trip form; printf has no equivalent. The sci table has 17-digit values.
BENCH(shortest_std_format_to, std::format_to(buffer, "{}", d.sci[k]));
BENCH(shortest_fmt_compile, fmt::format_to(buffer, FMT_COMPILE("{}"), d.sci[k]));
BENCH(shortest_bfmt, "{}"_bfmt.to<bench_policy>(buffer, d.sci[k]));

// "%g", precision 6 by default.
BENCH(general_snprintf, std::snprintf(buffer, sizeof buffer, "%g", d.sci[k]));
BENCH(general_std_format_to, std::format_to(buffer, "{:g}", d.sci[k]));
BENCH(general_fmt_compile, fmt::format_to(buffer, FMT_COMPILE("{:g}"), d.sci[k]));
BENCH(general_pfmt, "%g"_pfmt.to<bench_policy>(buffer, d.sci[k]));
BENCH(general_bfmt, "{:g}"_bfmt.to<bench_policy>(buffer, d.sci[k]));

// "%e", precision 6 by default.
BENCH(scientific_snprintf, std::snprintf(buffer, sizeof buffer, "%e", d.sci[k]));
BENCH(scientific_std_format_to, std::format_to(buffer, "{:e}", d.sci[k]));
BENCH(scientific_fmt_compile, fmt::format_to(buffer, FMT_COMPILE("{:e}"), d.sci[k]));
BENCH(scientific_pfmt, "%e"_pfmt.to<bench_policy>(buffer, d.sci[k]));
BENCH(scientific_bfmt, "{:e}"_bfmt.to<bench_policy>(buffer, d.sci[k]));

// Scientific output: 16 lines of three float fields each, one line per value of the sci table.
#define BATCH(...)                                                    \
  [&] {                                                               \
    char* out = buffer;                                               \
    for (std::size_t j = 0; j < 16; ++j) {                            \
      double const x = d.sci[k + j];                                  \
      __VA_ARGS__;                                                    \
    }                                                                 \
    return out;                                                       \
  }()

BENCH(float_batch_snprintf,
      BATCH(out += std::snprintf(out, static_cast<std::size_t>(buffer + sizeof buffer - out), "%.6e %g %10.4f\n", x, x, x)));
BENCH(float_batch_std_format_to, BATCH(out = std::format_to(out, "{:.6e} {:g} {:10.4f}\n", x, x, x)));
BENCH(float_batch_fmt_compile, BATCH(out = fmt::format_to(out, FMT_COMPILE("{:.6e} {:g} {:10.4f}\n"), x, x, x)));
BENCH(float_batch_pfmt, BATCH(out = "%.6e %g %10.4f\n"_pfmt.to<bench_policy>(out, x, x, x)));
BENCH(float_batch_bfmt, BATCH(out = "{:.6e} {:g} {:10.4f}\n"_bfmt.to<bench_policy>(out, x, x, x)));

// A short mixed line.
BENCH(mixed_snprintf,
      std::snprintf(buffer, sizeof buffer, "%s: %d of %d done (%5.1f%%)", d.names[k].c_str(), d.ints[k], d.ints[k + 1],
                    d.doubles[k]));
BENCH(mixed_std_format_to,
      std::format_to(buffer, "{}: {} of {} done ({:5.1f}%)", d.views[k], d.ints[k], d.ints[k + 1], d.doubles[k]));
BENCH(mixed_fmt_compile, fmt::format_to(buffer, FMT_COMPILE("{}: {} of {} done ({:5.1f}%)"), d.views[k], d.ints[k],
                                        d.ints[k + 1], d.doubles[k]));
BENCH(mixed_pfmt, "%s: %d of %d done (%5.1f%%)"_pfmt.to<bench_policy>(buffer, d.views[k], d.ints[k], d.ints[k + 1], d.doubles[k]));
BENCH(mixed_bfmt, "{}: {} of {} done ({:5.1f}%)"_bfmt.to<bench_policy>(buffer, d.views[k], d.ints[k], d.ints[k + 1], d.doubles[k]));

// A 30-argument table row: two padded labels and 28 numbers.
#define F4 "%10.4f%10.4f%10.4f%10.4f"
#define PRINTF_ROW "%-12s%-12s" F4 F4 F4 F4 F4 F4 F4 "\n"
#define B4 "{:10.4f}{:10.4f}{:10.4f}{:10.4f}"
#define BRACE_ROW "{:<12}{:<12}" B4 B4 B4 B4 B4 B4 B4 "\n"
#define V4(n) v[n], v[n + 1], v[n + 2], v[n + 3]
#define VALUES V4(0), V4(4), V4(8), V4(12), V4(16), V4(20), V4(24)
#define PFMT(s) eaux::text::static_format::literals::operator""_pfmt<s>()
#define BFMT(s) eaux::text::static_format::literals::operator""_bfmt<s>()

BENCH(row_snprintf, [&] {
  double const* v = &d.doubles[k];
  return std::snprintf(buffer, sizeof buffer, PRINTF_ROW, d.names[k].c_str(), d.names[k + 1].c_str(), VALUES);
}());
BENCH(row_std_format_to, [&] {
  double const* v = &d.doubles[k];
  return std::format_to(buffer, BRACE_ROW, d.views[k], d.views[k + 1], VALUES);
}());
BENCH(row_fmt_compile, [&] {
  double const* v = &d.doubles[k];
  return fmt::format_to(buffer, FMT_COMPILE(BRACE_ROW), d.views[k], d.views[k + 1], VALUES);
}());
BENCH(row_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(PRINTF_ROW).to<bench_policy>(buffer, d.views[k], d.views[k + 1], VALUES);
}());
BENCH(row_bfmt, [&] {
  double const* v = &d.doubles[k];
  return BFMT(BRACE_ROW).to<bench_policy>(buffer, d.views[k], d.views[k + 1], VALUES);
}());
// The same row with ascii_string_view labels, which skip the non-ASCII scan.
BENCH(row_ascii_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(PRINTF_ROW).to<bench_policy>(buffer, d.ascii[k], d.ascii[k + 1], VALUES);
}());
BENCH(row_ascii_bfmt, [&] {
  double const* v = &d.doubles[k];
  return BFMT(BRACE_ROW).to<bench_policy>(buffer, d.ascii[k], d.ascii[k + 1], VALUES);
}());

// The opt-in SIMD path (simd_to) against the scalar path (to) on rows of fixed-precision fields:
// a lone field, a short row, the 30-argument row, and a 128-field row. Without AVX2+FMA or NEON
// simd_to is to(), so the pairs are equal. A `_simd_` case uses the default digit policy,
// simd::scalar_digits, and the `_vector_` case after it uses simd::vector_digits.
BENCH(float_simd_pfmt, "%8.3f"_pfmt.simd_to(buffer, d.doubles[k]));
BENCH(float_vector_pfmt, "%8.3f"_pfmt.simd_to<vector_digits>(buffer, d.doubles[k]));
BENCH(row_simd_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(PRINTF_ROW).simd_to(buffer, d.views[k], d.views[k + 1], VALUES);
}());
BENCH(row_vector_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(PRINTF_ROW).simd_to<vector_digits>(buffer, d.views[k], d.views[k + 1], VALUES);
}());
BENCH(row_ascii_simd_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(PRINTF_ROW).simd_to(buffer, d.ascii[k], d.ascii[k + 1], VALUES);
}());
BENCH(row_ascii_vector_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(PRINTF_ROW).simd_to<vector_digits>(buffer, d.ascii[k], d.ascii[k + 1], VALUES);
}());

#define R4 "%8.3f %8.3f %8.3f %8.3f\n"
BENCH(row4_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(R4).to<bench_policy>(buffer, V4(0));
}());
BENCH(row4_simd_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(R4).simd_to(buffer, V4(0));
}());
BENCH(row4_vector_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(R4).simd_to<vector_digits>(buffer, V4(0));
}());

// Every field overflows its width, so the vector attempt always fails and the scalar path runs
// after it: the worst case for simd_to.
BENCH(row4_wide_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(R4).to<bench_policy>(buffer, v[0] * 1e5, v[1] * 1e5, v[2] * 1e5, v[3] * 1e5);
}());
BENCH(row4_wide_simd_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(R4).simd_to(buffer, v[0] * 1e5, v[1] * 1e5, v[2] * 1e5, v[3] * 1e5);
}());
BENCH(row4_wide_vector_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(R4).simd_to<vector_digits>(buffer, v[0] * 1e5, v[1] * 1e5, v[2] * 1e5, v[3] * 1e5);
}());

#define F8 "%9.3f%9.3f%9.3f%9.3f%9.3f%9.3f%9.3f%9.3f"
#define LONG_ROW F8 F8 F8 F8 F8 F8 F8 F8 F8 F8 F8 F8 F8 F8 F8 F8 "\n"
constexpr std::size_t long_fields = 128;

template <bool Simd, class Digits = scalar_digits>
void long_row(benchmark::State& state) {
  static std::array<double, 256> const values = [] {
    std::array<double, 256> v;
    for (std::size_t i = 0; i < v.size(); ++i) v[i] = data().doubles[i % table_size] * (1.0 + static_cast<double>(i) / 512.0);
    return v;
  }();
  static char buffer[4096];
  std::size_t i = 0;
  for (auto _ : state) {
    double const* v = &values[i++ & 63];
    auto const run = [&]<std::size_t... K>(std::index_sequence<K...>) {
      constexpr auto format = PFMT(LONG_ROW);
      if constexpr (Simd) {
        return format.template simd_to<Digits>(buffer, v[K]...);
      } else {
        return format.template to<bench_policy>(buffer, v[K]...);
      }
    };
    auto result = run(std::make_index_sequence<long_fields>{});
    benchmark::DoNotOptimize(result);
    benchmark::DoNotOptimize(buffer);
  }
}
BENCHMARK(long_row<false>)->Name("row128_pfmt");
BENCHMARK(long_row<true>)->Name("row128_simd_pfmt");
BENCHMARK(long_row<true, vector_digits>)->Name("row128_vector_pfmt");

// A table of three columns and 1024 rows: the table formatter against simd_to row by row.
constexpr std::size_t table_rows = 1024;

// Values stay below 1e5 in magnitude, so every {:10.3f} cell takes the vector path and fits.
struct columns {
  std::vector<double> a, b, c;
};

constexpr auto table_row_format = "{:10.3f} {:10.3f} {:10.3f}\n"_bfmt;
constexpr std::size_t table_row_length = 3 * 10 + 2 + 1;

columns const& table_columns() {
  static columns const cols = [] {
    columns r;
    for (std::size_t i = 0; i < table_rows; ++i) {
      r.a.push_back(data().doubles[i % table_size] * 50.0);
      r.b.push_back(data().doubles[(i + 7) % table_size] * 50.0);
      r.c.push_back(data().doubles[(i + 13) % table_size] * 50.0);
    }
    return r;
  }();
  return cols;
}

template <class Digits>
void table_columns_table(benchmark::State& state) {
  auto const& cols = table_columns();
  static std::vector<char> buffer(table_rows * table_row_length);
  auto const fmt = eaux::text::static_format::table().rows(table_row_format);
  for (auto _ : state) {
    auto result = fmt.row_data(cols.a, cols.b, cols.c).template to<Digits>(buffer.data());
    benchmark::DoNotOptimize(result);
    benchmark::DoNotOptimize(buffer.data());
  }
}
BENCHMARK(table_columns_table<scalar_digits>)->Name("table1024x3_table");
BENCHMARK(table_columns_table<vector_digits>)->Name("table1024x3_table_vector");

template <class Digits>
void table_columns_rows(benchmark::State& state) {
  auto const& cols = table_columns();
  static std::vector<char> buffer(table_rows * table_row_length);
  constexpr auto format = table_row_format;
  for (auto _ : state) {
    char* out = buffer.data();
    for (std::size_t i = 0; i < table_rows; ++i) out = format.template simd_to<Digits>(out, cols.a[i], cols.b[i], cols.c[i]);
    benchmark::DoNotOptimize(out);
    benchmark::DoNotOptimize(buffer.data());
  }
}
BENCHMARK(table_columns_rows<scalar_digits>)->Name("table1024x3_simd_rows");
BENCHMARK(table_columns_rows<vector_digits>)->Name("table1024x3_vector_rows");

// Returning std::string.
BENCH(string_hex_std_format, std::format("0x{:02X}", d.bytes[k]));
BENCH(string_hex_fmt_compile, fmt::format(FMT_COMPILE("0x{:02X}"), d.bytes[k]));
BENCH(string_hex_pfmt, "0x%02X"_pfmt.str<bench_policy>(d.bytes[k]));
BENCH(string_hex_bfmt, "0x{:02X}"_bfmt.str<bench_policy>(d.bytes[k]));
BENCH(string_mixed_std_format,
      std::format("{}: {} of {} done ({:5.1f}%)", d.views[k], d.ints[k], d.ints[k + 1], d.doubles[k]));
BENCH(string_mixed_fmt_compile,
      fmt::format(FMT_COMPILE("{}: {} of {} done ({:5.1f}%)"), d.views[k], d.ints[k], d.ints[k + 1], d.doubles[k]));
BENCH(string_mixed_pfmt, "%s: %d of %d done (%5.1f%%)"_pfmt.str<bench_policy>(d.views[k], d.ints[k], d.ints[k + 1], d.doubles[k]));
BENCH(string_mixed_bfmt, "{}: {} of {} done ({:5.1f}%)"_bfmt.str<bench_policy>(d.views[k], d.ints[k], d.ints[k + 1], d.doubles[k]));
BENCH(string_row_std_format, [&] {
  double const* v = &d.doubles[k];
  return std::format(BRACE_ROW, d.views[k], d.views[k + 1], VALUES);
}());
BENCH(string_row_fmt_compile, [&] {
  double const* v = &d.doubles[k];
  return fmt::format(FMT_COMPILE(BRACE_ROW), d.views[k], d.views[k + 1], VALUES);
}());
BENCH(string_row_pfmt, [&] {
  double const* v = &d.doubles[k];
  return PFMT(PRINTF_ROW).str<bench_policy>(d.views[k], d.views[k + 1], VALUES);
}());
BENCH(string_row_bfmt, [&] {
  double const* v = &d.doubles[k];
  return BFMT(BRACE_ROW).str<bench_policy>(d.views[k], d.views[k + 1], VALUES);
}());

}  // namespace

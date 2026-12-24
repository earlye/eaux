#include <eaux/text/static_format/static_format.hpp>
#include <eaux/text/static_format/table.hpp>

#include <doctest/doctest.h>

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <iterator>
#include <limits>
#include <optional>
#include <random>
#include <ranges>
#include <span>
#include <string>
#include <vector>

// A table must write what formatting each cell with the scalar formatter (to) writes, byte for
// byte, with the sentinels in place of the cells that have no `to` equivalent. The reference
// here formats every cell on its own and every row by concatenation.
using namespace eaux::text::static_format;
using namespace eaux::text::static_format::literals;

namespace {

constexpr double qnan = std::numeric_limits<double>::quiet_NaN();
constexpr double pinf = std::numeric_limits<double>::infinity();

std::vector<double> pool(std::size_t n, std::uint64_t seed) {
  static std::vector<double> const edges = {0.0,        -0.0,     qnan,         -qnan,       pinf,    -pinf,
                                            0.5,        1.5,      2.5,         0.0005,     0.0015, -0.0005,
                                            99999.9995, 99999.99, 1e15,        -1e15,      1e300,  -1e300,
                                            123456.789, -9999.9995, 12345.6785, 0.1,       -0.1,   2.675,
                                            1.005,      9999999.0, 99999999.0, -9999999.0, 1e-300, 4.9e-324};
  std::mt19937_64 rng(seed);
  std::uniform_real_distribution<double> unit(-1.0, 1.0);
  std::vector<double> v;
  for (std::size_t i = 0; i < n; ++i) {
    switch (rng() % 4) {
      case 0: v.push_back(edges[rng() % edges.size()]); break;
      case 1: v.push_back(unit(rng) * 1e4); break;
      case 2: v.push_back(unit(rng) * std::pow(10.0, static_cast<int>(rng() % 12) - 4)); break;
      default: v.push_back(std::round(unit(rng) * 1e6) / 1e3); break;
    }
  }
  return v;
}

// One cell as to() writes it, or the overflow fill when it is wider than the field, or the missing
// fill when there is no value.
template <class Cell, class T>
std::string cell(Cell const& fmt, std::size_t width, std::optional<T> v, char overflow, char missing, std::size_t& overflowed) {
  if (!v) return std::string(width, missing);
  std::string s = fmt(*v);
  if (s.size() == width) return s;
  ++overflowed;
  return std::string(width, overflow);
}

template <class T>
std::optional<T> at(std::vector<T> const& v, std::size_t i, std::size_t limit = SIZE_MAX) {
  if (i < v.size() && i < limit) return v[i];
  return std::nullopt;
}

struct reference {
  std::string text;
  std::size_t overflowed = 0;
};

// Rows of "{:8.3f}|{:10.2f}\n".
template <class A, class B>
reference two_columns(std::vector<A> const& a, std::vector<B> const& b, std::size_t limit = SIZE_MAX, char overflow = '_',
                      char missing = '-') {
  reference r;
  std::size_t const rows = std::min(std::max(a.size(), b.size()), limit);
  for (std::size_t i = 0; i < rows; ++i) {
    r.text += cell("{:8.3f}"_bfmt, 8, at(a, i, limit), overflow, missing, r.overflowed);
    r.text += '|';
    r.text += cell("{:10.2f}"_bfmt, 10, at(b, i, limit), overflow, missing, r.overflowed);
    r.text += '\n';
  }
  return r;
}

auto const two = table().rows("{:8.3f}|{:10.2f}\n"_bfmt);

template <class Bound>
std::string run(Bound const& bound, std::size_t* overflowed = nullptr) {
  std::string out(4096, '\x55');
  std::size_t const n = bound.to(out.data());
  if (overflowed) *overflowed = n;
  auto const end = bound.write(out.data()).out;
  // The vector digit stage writes the same bytes and counts the same overflows.
  std::string vectorized(4096, '\x55');
  auto const result = bound.template write<simd::vector_digits>(vectorized.data());
  CHECK(vectorized == out);
  CHECK(result.overflowed == n);
  std::ranges::fill(vectorized, '\x55');
  CHECK(bound.template to<simd::scalar_digits>(vectorized.data()) == n);
  CHECK(vectorized == out);
  out.resize(static_cast<std::size_t>(end - out.data()));
  return out;
}

}  // namespace

TEST_CASE("table: equal columns match per-cell formatting at every length") {
  for (std::size_t n = 0; n <= 37; ++n) {
    auto const a = pool(n, 100 + n);
    auto const b = pool(n, 200 + n);
    auto const expected = two_columns(a, b);
    std::size_t overflowed = 0;
    CHECK(run(two.row_data(a, b), &overflowed) == expected.text);
    CHECK(overflowed == expected.overflowed);
  }
}

TEST_CASE("table: ragged columns fill the missing cells") {
  for (std::size_t n = 0; n <= 20; ++n) {
    for (std::size_t m = 0; m <= 20; m += 3) {
      // The columns are spans over longer buffers that hold distinctive values past the end, so
      // a read beyond a column shows in the output.
      auto const long_a = pool(40, 300 + n);
      auto const long_b = pool(40, 400 + m);
      std::vector<double> const a(long_a.begin(), long_a.begin() + static_cast<std::ptrdiff_t>(n));
      std::vector<double> const b(long_b.begin(), long_b.begin() + static_cast<std::ptrdiff_t>(m));
      std::span<double const> const span_a(long_a.data(), n);
      std::span<double const> const span_b(long_b.data(), m);
      auto const expected = two_columns(a, b);
      std::size_t overflowed = 0;
      CHECK(run(two.row_data(span_a, span_b), &overflowed) == expected.text);
      CHECK(overflowed == expected.overflowed);
      CHECK(two.row_data(span_a, span_b).row_count() == std::max(n, m));
    }
  }
}

TEST_CASE("table: missing cells fill the whole field and are not counted") {
  std::vector<double> const a = {1.0};
  std::vector<double> const b = {1.0, 2.0, 3.0};
  std::size_t overflowed = 99;
  CHECK(run(two.row_data(a, b), &overflowed) ==
        "   1.000|      1.00\n"
        "--------|      2.00\n"
        "--------|      3.00\n");
  CHECK(overflowed == 0);
  CHECK(run(two.row_data(a, b).missing_fill('.')) ==
        "   1.000|      1.00\n"
        "........|      2.00\n"
        "........|      3.00\n");
}

TEST_CASE("table: a value that does not fit fills the field, and is counted") {
  std::vector<double> const a = {1.0, 123456789.0, 99999.9995, -9999.5, 1e15, 1e300, -1e300, 2.0};
  std::vector<double> const b = {1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 12345678901.0};
  std::size_t overflowed = 0;
  auto const text = run(two.row_data(a, b), &overflowed);
  std::string expected =
      "   1.000|      1.00\n"
      "________|      2.00\n"
      "________|      3.00\n"
      "________|      4.00\n"
      "________|      5.00\n"
      "________|      6.00\n"
      "________|      7.00\n"
      "   2.000|__________\n";
  CHECK(text == expected);
  CHECK(overflowed == 7);
  std::ranges::replace(expected, '_', '#');
  CHECK(run(two.row_data(a, b).overflow_fill('#')) == expected);
}

TEST_CASE("table: NaN and infinity print as text unless the field is too narrow") {
  std::vector<double> const a = {qnan, pinf, -pinf, -qnan, 1.0, 2.0, 3.0};
  auto const wide = table().rows("{:8.3f}\n"_bfmt);
  auto const narrow = table().rows("{:3.1f}\n"_bfmt);
  std::string expected;
  std::size_t wide_overflow = 0;
  for (double const v : a) expected += cell("{:8.3f}"_bfmt, 8, std::optional<double>(v), '_', '-', wide_overflow) + "\n";
  CHECK(wide_overflow == 0);
  CHECK(run(wide.row_data(a)).substr(0, 9) == "     nan\n");
  CHECK(run(wide.row_data(a)) == expected);
  CHECK(run(wide.row_data(a)).substr(9, 9) == "     inf\n");
  CHECK(run(wide.row_data(a)).substr(18, 9) == "    -inf\n");
  std::size_t overflowed = 0;
  std::string const out = run(narrow.row_data(a), &overflowed);
  CHECK(out.substr(0, 4) == "nan\n");
  CHECK(out.substr(4, 4) == "inf\n");
  CHECK(out.substr(8, 4) == "___\n");  // "-inf" is four wide
  CHECK(overflowed == 1 + 1);          // "-inf" and "-nan"
}

TEST_CASE("table: float and double columns") {
  auto const a = pool(23, 7);
  auto const b = pool(23, 8);
  auto const to_float = [](double v) { return static_cast<float>(v); };
  std::vector<float> fa(a.size());
  std::vector<float> fb(b.size());
  std::ranges::transform(a, fa.begin(), to_float);
  std::ranges::transform(b, fb.begin(), to_float);
  std::vector<double> const da(fa.begin(), fa.end());
  std::vector<double> const db(fb.begin(), fb.end());
  // A float formats as its exact value, so float columns match the double columns that hold the
  // same values.
  CHECK(run(two.row_data(fa, fb)) == two_columns(da, db).text);
  CHECK(run(two.row_data(fa, db)) == two_columns(da, db).text);
}

TEST_CASE("table: vector, array, span and C array columns") {
  std::array<double, 5> const arr = {1.5, 2.5, 3.5, 4.5, 5.5};
  double const c_array[5] = {1.5, 2.5, 3.5, 4.5, 5.5};
  std::vector<double> const vec(arr.begin(), arr.end());
  std::span<double const> const view(vec);
  auto const expected = two_columns(vec, vec).text;
  CHECK(run(two.row_data(arr, c_array)) == expected);
  CHECK(run(two.row_data(vec, view)) == expected);
  CHECK(run(two.row_data(view, arr)) == expected);
  CHECK(run(two.row_data(arr, std::span<double const>(c_array))) == expected);
}

TEST_CASE("table: limit caps the rows") {
  auto const a = pool(30, 11);
  auto const b = pool(17, 12);
  for (std::size_t limit : {0u, 1u, 3u, 5u, 17u, 18u, 30u, 100u}) {
    auto const expected = two_columns(a, b, limit);
    std::size_t overflowed = 0;
    CHECK(run(two.row_data(a, b).limit(limit), &overflowed) == expected.text);
    CHECK(overflowed == expected.overflowed);
  }
}

TEST_CASE("table: a column without a size is read up to the limit") {
  // The column holds exactly the nine elements that the limit allows.
  std::vector<double> const a = pool(9, 21);
  std::ranges::subrange<double const*, std::unreachable_sentinel_t> const unsized(a.data(), std::unreachable_sentinel);
  static_assert(std::ranges::contiguous_range<decltype(unsized)>);
  static_assert(!std::ranges::sized_range<decltype(unsized)>);
  auto const one = table().rows("{:8.3f}\n"_bfmt);
  std::string expected;
  std::size_t overflowed = 0;
  for (std::size_t i = 0; i < 9; ++i) expected += cell("{:8.3f}"_bfmt, 8, std::optional<double>(a[i]), '_', '-', overflowed) + "\n";
  CHECK(run(one.row_data(unsized).limit(9)) == expected);
}

TEST_CASE("table: header and footer data, and reuse of the formatter") {
  auto const fmt = table().header("{:>8}|{:>10}\n"_bfmt).rows("{:8.3f}|{:10.2f}\n"_bfmt).footer("{} rows, {}\n"_bfmt);
  for (std::size_t round = 0; round < 3; ++round) {
    auto const a = pool(5 + 4 * round, 50 + round);
    auto const b = pool(7 + round, 60 + round);
    std::string expected = "       x|         y\n" + two_columns(a, b).text;
    std::size_t const rows = std::max(a.size(), b.size());
    expected += std::to_string(rows) + " rows, done\n";
    std::string const name = "done";
    CHECK(run(fmt.header_data("x", "y").row_data(a, b).footer_data(rows, name)) == expected);
    // Any order, and the data calls compose with the setters.
    CHECK(run(fmt.footer_data(rows, name).row_data(a, b).header_data("x", "y").overflow_fill('_')) == expected);
  }
}

TEST_CASE("table: header and footer without arguments need no data") {
  auto const fmt = table().header("Header\n"_pfmt).rows("%6.2f\n"_pfmt).footer("--\n"_pfmt);
  std::vector<double> const a = {1.0, 22.5, -3.25};
  CHECK(run(fmt.row_data(a)) == "Header\n  1.00\n 22.50\n -3.25\n--\n");
  CHECK(run(fmt.header_data().row_data(a).footer_data()) == "Header\n  1.00\n 22.50\n -3.25\n--\n");
}

TEST_CASE("table: fields that take the scalar path") {
  // A zero flag (`08.3f`), left alignment (`<9.2f`), a plus sign (`+9.1f`) and precision zero
  // (`*>7.0f`) keep a field off the vector path.
  auto const fmt = table().rows("{:08.3f}|{:<9.2f}|{:+9.1f}|{:*>7.0f}\n"_bfmt);
  auto const a = pool(19, 31);
  auto const b = pool(19, 32);
  auto const c = pool(19, 33);
  auto const d = pool(19, 34);
  std::string expected;
  std::size_t overflowed = 0;
  for (std::size_t i = 0; i < 19; ++i) {
    expected += cell("{:08.3f}"_bfmt, 8, at(a, i), '_', '-', overflowed) + "|";
    expected += cell("{:<9.2f}"_bfmt, 9, at(b, i), '_', '-', overflowed) + "|";
    expected += cell("{:+9.1f}"_bfmt, 9, at(c, i), '_', '-', overflowed) + "|";
    expected += cell("{:*>7.0f}"_bfmt, 7, at(d, i), '_', '-', overflowed) + "\n";
  }
  std::size_t actual = 0;
  CHECK(run(fmt.row_data(a, b, c, d), &actual) == expected);
  CHECK(actual == overflowed);
}

TEST_CASE("table: a field can repeat a column, and columns can appear out of order") {
  auto const fmt = table().rows("{1:6.1f} {0:6.2f} {1:6.3f}\n"_bfmt);
  std::vector<double> const a = {1.0, 2.0, 3.0, 4.0, 5.0};
  std::vector<double> const b = {10.0, 20.0};
  CHECK(run(fmt.row_data(a, b)) ==
        "  10.0   1.00 10.000\n"
        "  20.0   2.00 20.000\n"
        "------   3.00 ------\n"
        "------   4.00 ------\n"
        "------   5.00 ------\n");
}

TEST_CASE("table: output to a non-contiguous iterator") {
  std::vector<double> const a = pool(9, 41);
  std::string out;
  std::size_t const overflowed = table().header("H\n"_bfmt).rows("{:8.3f}\n"_bfmt).footer("F\n"_bfmt).row_data(a).to(std::back_inserter(out));
  std::string expected = "H\n";
  std::size_t counted = 0;
  for (double const v : a) expected += cell("{:8.3f}"_bfmt, 8, std::optional<double>(v), '_', '-', counted) + "\n";
  expected += "F\n";
  CHECK(out == expected);
  CHECK(overflowed == counted);
  std::string vectorized;
  CHECK(table().header("H\n"_bfmt).rows("{:8.3f}\n"_bfmt).footer("F\n"_bfmt).row_data(a).to<simd::vector_digits>(
            std::back_inserter(vectorized)) == counted);
  CHECK(vectorized == expected);
}

TEST_CASE("table: stays inside the buffer") {
  std::vector<double> const a = pool(13, 71);
  std::vector<double> const b = pool(9, 72);
  std::string out(2048, '\x55');
  auto const result = two.row_data(a, b).write(out.data() + 16);
  std::size_t const written = static_cast<std::size_t>(result.out - (out.data() + 16));
  CHECK(written == 13 * 20);
  for (std::size_t i = 0; i < 16; ++i) CHECK(out[i] == '\x55');
  for (std::size_t i = 16 + written; i < out.size(); ++i) CHECK(out[i] == '\x55');
}

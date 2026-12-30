#include <eaux/text/static_format/static_format.hpp>
#include <eaux/text/static_format/table.hpp>

#include <doctest/doctest.h>

#include <cstddef>
#include <iterator>
#include <string>
#include <string_view>
#include <type_traits>
#include <vector>

using namespace eaux::text::static_format::literals;
namespace static_format = eaux::text::static_format;
namespace inlining = eaux::text::static_format::inlining;

namespace {

constexpr auto printf_format = "%d|%5u|%-6s|%08.3f|%.2e|%x|literal %%"_pfmt;
constexpr auto brace_format = "{}|{:>6}|{:<6}|{:+09.3f}|{:.2e}|{:#x}|literal {{}}"_bfmt;

template <inlining::policy P, class Format, class... Args>
void expect_same(Format const& fmt, Args const&... args) {
  std::string const expected = fmt(args...);
  CHECK(fmt.template str<P>(args...) == expected);
  char buffer[256];
  char* const end = fmt.template to<P>(buffer, args...);
  CHECK(std::string_view(buffer, static_cast<std::size_t>(end - buffer)) == expected);
  std::string appended;
  fmt.template to<P>(std::back_inserter(appended), args...);
  CHECK(appended == expected);
}

template <inlining::policy P>
void check_policy() {
  expect_same<P>(printf_format, -42, 7u, "ab", 3.14159, 12345.678, 255u);
  expect_same<P>(brace_format, -42, 7u, "ab", 3.14159, 12345.678, 255u);
  expect_same<P>(brace_format, 0, 0u, "", -0.0, 1e300, 0u);
  expect_same<P>("{:10.4f}|{:g}|{}"_bfmt, 2.5f, 1e-7, 0.1);
  expect_same<P>("%f %s"_pfmt, 1.0 / 3, std::string_view("view"));
  expect_same<P>("no fields"_bfmt);
}

struct move_only_appender {
  using difference_type = std::ptrdiff_t;
  std::string* out;

  explicit move_only_appender(std::string& s) : out(&s) {}
  move_only_appender(move_only_appender&&) = default;
  move_only_appender& operator=(move_only_appender&&) = default;

  move_only_appender& operator*() { return *this; }
  move_only_appender& operator++() { return *this; }
  move_only_appender& operator++(int) { return *this; }
  void operator=(char c) { out->push_back(c); }
};

template <inlining::policy P>
void check_move_only() {
  std::string appended;
  printf_format.to<P>(move_only_appender(appended), -42, 7u, "ab", 3.14159, 12345.678, 255u);
  CHECK(appended == printf_format(-42, 7u, "ab", 3.14159, 12345.678, 255u));
}

constexpr auto printf_noinline = "%d|%5u|%-6s|%08.3f|%.2e|%x|literal %%"_pfmt_noinline;
constexpr auto brace_noinline = "{}|{:>6}|{:<6}|{:+09.3f}|{:.2e}|{:#x}|literal {{}}"_bfmt_noinline;

// Whether `Format` is the compiled format of `S` whose default policy is `P`.
template <class Format, static_format::detail::syntax Syn, static_format::fixed_string S, inlining::policy P>
constexpr bool has_default =
    std::is_same_v<std::remove_cvref_t<Format>, static_format::compiled_format<Syn, S, P>>;

static_assert(has_default<decltype("{}"_bfmt_noinline), static_format::detail::syntax::brace, "{}", inlining::all_outline>);
static_assert(has_default<decltype("%d"_pfmt_noinline), static_format::detail::syntax::printf, "%d", inlining::all_outline>);
static_assert(has_default<decltype("{}"_bfmt), static_format::detail::syntax::brace, "{}", inlining::all_inline>);
static_assert(has_default<decltype("%d"_pfmt), static_format::detail::syntax::printf, "%d", inlining::all_inline>);

// The checks above see only the type. These check that str and to, called with no policy, are the
// all_outline specializations. operator() takes no template argument, so it cannot be checked this
// way.
template <class Format>
constexpr bool str_and_to_default_to_outline() {
  using str_type = std::string (Format::*)(int const&) const;
  using to_type = char* (Format::*)(char*, int const&) const;
  return static_cast<str_type>(&Format::str) == static_cast<str_type>(&Format::template str<inlining::all_outline, int>) &&
         static_cast<to_type>(&Format::to) == static_cast<to_type>(&Format::template to<inlining::all_outline, char*, int>);
}

static_assert(str_and_to_default_to_outline<std::remove_cvref_t<decltype("{}"_bfmt_noinline)>>());
static_assert(str_and_to_default_to_outline<std::remove_cvref_t<decltype("%d"_pfmt_noinline)>>());

// Every entry point of `noinline` gives the output of `plain`, with and without an override.
template <class Plain, class Noinline, class... Args>
void expect_same_noinline(Plain const& plain, Noinline const& noinline, Args const&... args) {
  std::string const expected = plain(args...);
  CHECK(noinline(args...) == expected);
  CHECK(noinline.str(args...) == expected);
  char buffer[256];
  char* end = noinline.to(buffer, args...);
  CHECK(std::string_view(buffer, static_cast<std::size_t>(end - buffer)) == expected);
  std::string appended;
  noinline.to(std::back_inserter(appended), args...);
  CHECK(appended == expected);
  end = noinline.simd_to(buffer, args...);
  CHECK(std::string_view(buffer, static_cast<std::size_t>(end - buffer)) == expected);
  appended.clear();
  noinline.simd_to(std::back_inserter(appended), args...);
  CHECK(appended == expected);
  auto const prefix = noinline.to_n(buffer, 5, args...);
  CHECK(std::string_view(buffer, static_cast<std::size_t>(prefix.out - buffer)) == expected.substr(0, 5));
  CHECK(static_cast<std::size_t>(prefix.size) == expected.size());
  expect_same<inlining::all_inline>(noinline, args...);
  expect_same<inlining::compiler_decides>(noinline, args...);
}

}  // namespace

TEST_CASE("_noinline formats produce the same output as plain formats") {
  expect_same_noinline(printf_format, printf_noinline, -42, 7u, "ab", 3.14159, 12345.678, 255u);
  expect_same_noinline(brace_format, brace_noinline, -42, 7u, "ab", 3.14159, 12345.678, 255u);
}

// Checks only that table() accepts these formats and what it writes, not which policy it uses.
TEST_CASE("table accepts _noinline formats") {
  auto const fmt = static_format::table()
                       .header("{:>6} {:>6}\n"_bfmt_noinline)
                       .rows("%6.2f %6.2f\n"_pfmt_noinline)
                       .footer("{} rows\n"_bfmt_noinline);
  std::vector<double> const a{1.0, 2.0, 3.0, 4.0, 5.0};
  std::vector<double> const b{6.0, 7.0, 8.0, 9.0, 10.0};
  std::string const expected =
      "     a      b\n"
      "  1.00   6.00\n"
      "  2.00   7.00\n"
      "  3.00   8.00\n"
      "  4.00   9.00\n"
      "  5.00  10.00\n"
      "5 rows\n";
  std::size_t const rows = a.size();  // bound holds a reference to it
  auto const bound = fmt.header_data("a", "b").row_data(a, b).footer_data(rows);
  char buffer[256];
  auto const result = bound.write(buffer);
  CHECK(std::string_view(buffer, static_cast<std::size_t>(result.out - buffer)) == expected);
  std::string appended;
  bound.to(std::back_inserter(appended));
  CHECK(appended == expected);
}

TEST_CASE("presets produce the default output") {
  check_policy<inlining::all_inline>();
  check_policy<inlining::all_outline>();
  check_policy<inlining::compiler_decides>();
}

TEST_CASE("each single flag produces the default output") {
  check_policy<inlining::policy{.inline_render = true}>();
  check_policy<inlining::policy{.outline_render = true}>();
  check_policy<inlining::policy{.inline_float_field = true}>();
  check_policy<inlining::policy{.outline_float_field = true}>();
  check_policy<inlining::policy{.inline_render = true, .outline_float_field = true}>();
  check_policy<inlining::policy{.outline_render = true, .inline_float_field = true}>();
}

static_assert(inlining::default_policy == inlining::all_inline);
static_assert(inlining::all_inline == inlining::policy{.inline_render = true, .inline_float_field = true});
static_assert(inlining::all_outline == inlining::policy{.outline_render = true, .outline_float_field = true});
static_assert(inlining::compiler_decides == inlining::policy{});

// A policy is valid unless a site has both flags.
static_assert(inlining::valid(inlining::all_inline));
static_assert(inlining::valid(inlining::all_outline));
static_assert(inlining::valid(inlining::compiler_decides));
static_assert(!inlining::valid({.inline_render = true, .outline_render = true}));
static_assert(!inlining::valid({.inline_float_field = true, .outline_float_field = true}));

TEST_CASE("to accepts a move-only output iterator") {
  check_move_only<inlining::all_outline>();
  check_move_only<inlining::compiler_decides>();
}

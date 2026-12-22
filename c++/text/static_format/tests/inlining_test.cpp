#include <eaux/text/static_format/static_format.hpp>

#include <doctest/doctest.h>

#include <cstddef>
#include <iterator>
#include <string>
#include <string_view>

using namespace eaux::text::static_format::literals;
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

}  // namespace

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

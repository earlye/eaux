#include <eaux/text/static_format/static_format.hpp>

#include <doctest/doctest.h>

#include <list>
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

TEST_CASE("the default policy is all_inline") {
  static_assert(inlining::all_inline.inline_render && inlining::all_inline.inline_float_field);
  static_assert(!inlining::all_inline.outline_render && !inlining::all_inline.outline_float_field);
  CHECK("{}"_bfmt.str(5) == "{}"_bfmt.str<inlining::all_inline>(5));
}

TEST_CASE("a policy is valid unless a site has both flags") {
  static_assert(inlining::valid(inlining::all_inline));
  static_assert(inlining::valid(inlining::all_outline));
  static_assert(inlining::valid(inlining::compiler_decides));
  static_assert(!inlining::valid({.inline_render = true, .outline_render = true}));
  static_assert(!inlining::valid({.inline_float_field = true, .outline_float_field = true}));
}

#pragma once

// A policy chooses what the compiler may inline. A call chooses it with to<P> or str<P>; an
// operator(), str or to call that names none gets its format's default. A policy never changes the
// output.
namespace eaux::text::static_format::inlining {

// For each site, the inline flag forces it inline, the outline flag forces it out of line, and
// neither leaves it to the compiler. Both flags of one site are rejected at compile time.
//   render:      the body of to, render and emit_all
//   float_field: write_float, the glue around the float conversion
struct policy {
  bool inline_render = false;
  bool outline_render = false;
  bool inline_float_field = false;
  bool outline_float_field = false;
  friend constexpr bool operator==(policy const&, policy const&) = default;
};

inline constexpr policy all_inline{.inline_render = true, .inline_float_field = true};
inline constexpr policy all_outline{.outline_render = true, .outline_float_field = true};
inline constexpr policy compiler_decides{};

// The default of a _bfmt or _pfmt format; _bfmt_noinline and _pfmt_noinline default to
// all_outline. to_n, simd_to and table() always use all_inline, whatever the format's default.
inline constexpr policy default_policy = all_inline;

constexpr bool valid(policy p) noexcept {
  return !(p.inline_render && p.outline_render) && !(p.inline_float_field && p.outline_float_field);
}

}  // namespace eaux::text::static_format::inlining

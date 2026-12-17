#pragma once

// Per-call choice of what the compiler may inline. A policy never changes the output.
namespace eaux::text::static_format::inlining {

// For each site, the inline flag forces it inline, the outline flag forces it out of line, and
// neither leaves it to the compiler. Both flags of one site are rejected at compile time.
//   render:      to (where used), render and emit_all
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

// What a call gets when it names no policy.
inline constexpr policy default_policy = all_inline;

constexpr bool valid(policy p) noexcept {
  return !(p.inline_render && p.outline_render) && !(p.inline_float_field && p.outline_float_field);
}

}  // namespace eaux::text::static_format::inlining

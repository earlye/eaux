#pragma once

// Compile-time-parsed formatting:
//
//   using namespace eaux::text::static_format::literals;
//   std::string s = "0x%02X"_pfmt(255);          // printf syntax, plus boost's %N%
//   std::string t = "{:>8.3f}|{}"_bfmt(x, name);  // std::format syntax
//   char* end = "%d-%02d"_pfmt.to(buffer, y, m);
//   auto [out, size] = "%s"_pfmt.to_n(buffer, n, label);
//   std::string u = "{}"_bfmt_noinline(x);        // out of line by default (see inlining.hpp)
//
// The format string is a template argument, parsed once by the compiler into an array of
// segments; each call expands that array over the arguments with a fold, so no parsing happens
// at run time and neither long strings nor many arguments recurse.

#include <eaux/text/static_format/detail/argument.hpp>
#include <eaux/text/static_format/detail/diagnostics.hpp>
#include <eaux/text/static_format/detail/fixed_string.hpp>
#include <eaux/text/static_format/detail/parse.hpp>
#include <eaux/text/static_format/detail/segment.hpp>
#include <eaux/text/static_format/detail/simd_float.hpp>
#include <eaux/text/static_format/detail/sink.hpp>
#include <eaux/text/static_format/detail/types.hpp>
#include <eaux/text/static_format/inlining.hpp>
#include <eaux/text/unicode/unicode.hpp>

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstring>
#include <format>
#include <iterator>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>

namespace eaux::text::static_format {

namespace detail {

// The lowest argument index below `given` that no segment uses, or `given` when all are used.
template <class Segments>
constexpr std::size_t first_unused_argument(Segments const& segments, std::size_t given) noexcept {
  for (std::size_t arg = 0; arg < given; ++arg) {
    bool used = false;
    for (auto const& seg : segments) used = used || (seg.kind == segment_kind::argument && seg.arg == arg);
    if (!used) return arg;
  }
  return given;
}

}  // namespace detail

// `Default` is the inlining policy of operator(), str and to when the call names none.
template <detail::syntax Syn, fixed_string S, inlining::policy Default = inlining::default_policy>
class compiled_format {
  static_assert(inlining::valid(Default), "inlining policy: render or float_field has both its inline and its outline flag set");
  static constexpr auto info = detail::scan<Syn>(S.view());
  static constexpr auto parsed = detail::build<Syn, info.text_size, info.segments>(S.view());

 public:
  // The number of arguments the format string uses.
  static constexpr std::size_t arguments = info.arguments;

  static constexpr std::string_view source() noexcept { return S.view(); }

  // The parsed form, for table.hpp: the segments, the literal text they index, and whether a
  // field can take the vector path (simd_spec: a %f field with a one-byte fill, no `0` or `#`
  // flag, no `+` or space, no left alignment, precision 1-12 and width >= precision + 2).
  static constexpr std::size_t segment_count = info.segments;
  static constexpr auto const& parsed_format() noexcept { return parsed; }
  static constexpr bool simd_field(detail::field_spec const& spec) noexcept { return simd_spec(spec); }
  static constexpr std::size_t simd_field_precision(detail::field_spec const& spec) noexcept { return simd_precision(spec); }

  template <class... Args>
  std::string operator()(Args const&... args) const {
    detail::string_sink sink;
    render<Default>(sink, args...);
    return std::move(sink).take();
  }

  // Like operator(), with inlining policy `P` (see inlining.hpp).
  template <inlining::policy P = Default, class... Args>
  std::string str(Args const&... args) const {
    static_assert(inlining::valid(P), "inlining policy: render or float_field has both its inline and its outline flag set");
    detail::string_sink sink;
    render<P>(sink, args...);
    return std::move(sink).take();
  }

  // Writes to `out` and returns the iterator past the output.
  // `P` is the inlining policy (see inlining.hpp).
  template <inlining::policy P = Default, std::output_iterator<char const&> Out, class... Args>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE Out to(Out out, Args const&... args) const {
    static_assert(inlining::valid(P), "inlining policy: render or float_field has both its inline and its outline flag set");
    if constexpr (P.inline_render) {
      return to_body<P>(std::move(out), args...);
    } else if constexpr (P.outline_render) {
      return to_outlined<P>(std::move(out), args...);
    } else {
      return to_plain<P>(std::move(out), args...);
    }
  }

  // Writes the longest prefix of the output that fits in `n` bytes and ends on a grapheme
  // cluster boundary, and returns the iterator past it with the size the whole output would have
  // had. The output is formatted in full first: a cluster can span a literal and an argument, so
  // only the complete text shows where the boundaries are.
  template <std::output_iterator<char const&> Out, class... Args>
  std::format_to_n_result<Out> to_n(Out out, std::iter_difference_t<Out> n, Args const&... args) const {
    detail::string_sink sink;
    render<inlining::default_policy>(sink, args...);
    std::string_view const all = sink.view();
    std::string_view const fits = all.substr(0, unicode::byte_prefix(all, n > 0 ? static_cast<std::size_t>(n) : 0));
    if constexpr (detail::char_contiguous<Out>) {
      if (!fits.empty()) std::memcpy(std::to_address(out), fits.data(), fits.size());
      return {out + static_cast<std::iter_difference_t<Out>>(fits.size()), static_cast<std::iter_difference_t<Out>>(all.size())};
    } else {
      return {std::copy(fits.begin(), fits.end(), std::move(out)), static_cast<std::iter_difference_t<Out>>(all.size())};
    }
  }

  // The opt-in SIMD entry point: like to(), but fields of the form %<width>.<precision>f that
  // are next to each other are rounded together in vector lanes (see detail/simd_float.hpp). The
  // output is byte-identical to to(); a group of fields that the vector path cannot decide is
  // formatted by the scalar path. Without AVX2+FMA or NEON, or with a non-contiguous `out`, this
  // is to<inlining::default_policy>(). `Digits` chooses how the digits of those fields are
  // converted: simd::scalar_digits (the default) or simd::vector_digits.
  template <simd::digit_policy Digits = simd::scalar_digits, std::output_iterator<char const&> Out, class... Args>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE Out simd_to(Out out, Args const&... args) const {
    if constexpr (detail::simd::available && detail::char_contiguous<Out>) {
      auto* const first = std::to_address(out);
      detail::pointer_sink sink{first};
      render_simd<Digits>(sink, args...);
      return out + (sink.out - first);
    } else {
      return to<inlining::default_policy>(std::move(out), args...);
    }
  }

 private:
  template <inlining::policy P, class Out, class... Args>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE Out to_body(Out out, Args const&... args) const {
    if constexpr (detail::char_contiguous<Out>) {
      auto* const first = std::to_address(out);
      detail::pointer_sink sink{first};
      render<P>(sink, args...);
      return out + (sink.out - first);
    } else {
      detail::iterator_sink<Out> sink{std::move(out)};
      render<P>(sink, args...);
      return std::move(sink.out);
    }
  }

  template <inlining::policy P, class Out, class... Args>
  EAUX_STATIC_FORMAT_NOINLINE Out to_outlined(Out out, Args const&... args) const {
    return to_body<P>(std::move(out), args...);
  }

  template <inlining::policy P, class Out, class... Args>
  Out to_plain(Out out, Args const&... args) const {
    return to_body<P>(std::move(out), args...);
  }

  // One step of a SIMD plan: segments [first, last], formatted together when `count` > 0.
  struct simd_step {
    std::size_t first = 0;
    std::size_t last = 0;
    std::size_t count = 0;
  };

  template <std::size_t N>
  struct simd_chunk_layout {
    std::array<std::size_t, N> arg{};
    std::array<std::size_t, N> offset{};
    std::array<std::size_t, info.segments> literal_offset{};
    std::size_t total = 0;
  };

  static constexpr std::size_t simd_precision(detail::field_spec const& spec) noexcept {
    return spec.precision == detail::no_precision ? 6 : spec.precision;
  }

  static constexpr bool simd_spec(detail::field_spec const& spec) noexcept {
    return (spec.conversion == 'f' || spec.conversion == 'F') && !spec.alternate && !spec.zero &&
           (spec.sign_mode == detail::sign::none || spec.sign_mode == detail::sign::minus) &&
           (spec.alignment == detail::align::none || spec.alignment == detail::align::right) && spec.fill.size == 1 &&
           detail::simd::supports(spec.width, simd_precision(spec));
  }

  static constexpr bool simd_same(detail::field_spec const& a, detail::field_spec const& b) noexcept {
    return a.width == b.width && simd_precision(a) == simd_precision(b) && a.fill.bytes[0] == b.fill.bytes[0];
  }

  // Groups runs of up to detail::simd::lanes adjacent fields (only literals between them) that
  // take a float or double and have the same SIMD-capable spec.
  template <class... Args>
  static constexpr auto make_simd_plan() {
    constexpr std::array<bool, sizeof...(Args)> floating{(std::is_same_v<Args, float> || std::is_same_v<Args, double>)...};
    struct plan_type {
      std::array<simd_step, info.segments> steps{};
      std::size_t size = 0;
    } plan;
    auto const eligible = [&](std::size_t i) {
      auto const& seg = parsed.segments[i];
      return seg.kind == detail::segment_kind::argument && seg.arg < floating.size() && floating[seg.arg] && simd_spec(seg.spec);
    };
    std::size_t i = 0;
    while (i < info.segments) {
      if (!eligible(i)) {
        plan.steps[plan.size++] = {i, i, 0};
        ++i;
        continue;
      }
      std::size_t last = i;
      std::size_t fields = 1;
      while (fields < detail::simd::lanes) {
        std::size_t k = last + 1;
        while (k < info.segments && parsed.segments[k].kind == detail::segment_kind::literal) ++k;
        if (k >= info.segments || !eligible(k) || !simd_same(parsed.segments[k].spec, parsed.segments[i].spec)) break;
        last = k;
        ++fields;
      }
      plan.steps[plan.size++] = {i, last, fields};
      i = last + 1;
    }
    return plan;
  }

  template <class... Args>
  static constexpr auto simd_plan = make_simd_plan<Args...>();

  template <simd_step Step>
  static constexpr auto make_simd_layout() {
    simd_chunk_layout<Step.count> layout;
    std::size_t field = 0;
    std::size_t at = 0;
    for (std::size_t i = Step.first; i <= Step.last; ++i) {
      auto const& seg = parsed.segments[i];
      layout.literal_offset[i] = at;
      if (seg.kind == detail::segment_kind::literal) {
        at += seg.size;
      } else {
        layout.arg[field] = seg.arg;
        layout.offset[field++] = at;
        at += seg.spec.width;
      }
    }
    layout.total = at;
    return layout;
  }

  template <simd_step Step>
  static constexpr auto simd_layout = make_simd_layout<Step>();

  template <simd_step Step, class Digits, class Pack>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE static void emit_chunk(detail::pointer_sink& sink, Pack const& pack) {
    constexpr detail::field_spec spec = parsed.segments[Step.first].spec;
    constexpr auto& layout = simd_layout<Step>;
    double values[Step.count];
    [&]<std::size_t... K>(std::index_sequence<K...>) EAUX_STATIC_FORMAT_ALWAYS_INLINE_LAMBDA {
      ((values[K] = static_cast<double>(detail::pick<layout.arg[K]>(pack))), ...);
    }(std::make_index_sequence<Step.count>{});
    if (detail::simd::format_fixed<spec.width, simd_precision(spec), spec.fill.bytes[0], Step.count, layout.offset,
                                   Digits>(values, sink.out))
        [[likely]] {
      [&]<std::size_t... I>(std::index_sequence<I...>) EAUX_STATIC_FORMAT_ALWAYS_INLINE_LAMBDA {
        (copy_literal<Step.first + I>(sink.out + layout.literal_offset[Step.first + I]), ...);
      }(std::make_index_sequence<Step.last - Step.first + 1>{});
      sink.out += layout.total;
    } else {
      [&]<std::size_t... I>(std::index_sequence<I...>) EAUX_STATIC_FORMAT_ALWAYS_INLINE_LAMBDA {
        (emit<Step.first + I, inlining::default_policy>(sink, pack), ...);
      }(std::make_index_sequence<Step.last - Step.first + 1>{});
    }
  }

  template <std::size_t I>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE static void copy_literal([[maybe_unused]] char* at) {
    constexpr detail::segment seg = parsed.segments[I];
    if constexpr (seg.kind == detail::segment_kind::literal) std::memcpy(at, parsed.text + seg.begin, seg.size);
  }

  template <class Digits, class... Args>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE static void render_simd(detail::pointer_sink& sink, Args const&... args) {
    constexpr std::size_t unused = detail::first_unused_argument(parsed.segments, sizeof...(Args));
    constexpr bool all_used = detail::every_argument_used<Syn, unused, sizeof...(Args)>();
    if constexpr (detail::argument_count<Syn, arguments, sizeof...(Args)>() && all_used) {
      detail::argument_pack<std::index_sequence_for<Args...>, Args...> const pack{{args}...};
      constexpr auto& plan = simd_plan<Args...>;
      [&]<std::size_t... P>(std::index_sequence<P...>) EAUX_STATIC_FORMAT_ALWAYS_INLINE_LAMBDA {
        (simd_run<plan.steps[P], Digits>(sink, pack), ...);
      }(std::make_index_sequence<plan.size>{});
    }
  }

  template <simd_step Step, class Digits, class Pack>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE static void simd_run(detail::pointer_sink& sink, Pack const& pack) {
    if constexpr (Step.count > 0) {
      emit_chunk<Step, Digits>(sink, pack);
    } else {
      emit<Step.first, inlining::default_policy>(sink, pack);
    }
  }

  template <inlining::policy P, class Sink, class... Args>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE static void render_body(Sink& sink, Args const&... args) {
    constexpr std::size_t unused = detail::first_unused_argument(parsed.segments, sizeof...(Args));
    constexpr bool all_used = detail::every_argument_used<Syn, unused, sizeof...(Args)>();
    if constexpr (detail::argument_count<Syn, arguments, sizeof...(Args)>() && all_used) {
      detail::argument_pack<std::index_sequence_for<Args...>, Args...> const pack{{args}...};
      emit_all<P>(sink, pack, std::make_index_sequence<info.segments>{});
    }
  }

  template <inlining::policy P, class Sink, class... Args>
  EAUX_STATIC_FORMAT_NOINLINE static void render_outlined(Sink& sink, Args const&... args) {
    render_body<P>(sink, args...);
  }

  template <inlining::policy P, class Sink, class... Args>
  static void render_plain(Sink& sink, Args const&... args) {
    render_body<P>(sink, args...);
  }

  template <inlining::policy P, class Sink, class... Args>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE static void render(Sink& sink, Args const&... args) {
    if constexpr (P.inline_render) {
      render_body<P>(sink, args...);
    } else if constexpr (P.outline_render) {
      render_outlined<P>(sink, args...);
    } else {
      render_plain<P>(sink, args...);
    }
  }

  template <inlining::policy P, class Sink, class Pack, std::size_t... I>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE static void emit_all_body(Sink& sink, Pack const& pack, std::index_sequence<I...>) {
    (emit<I, P>(sink, pack), ...);
  }

  template <inlining::policy P, class Sink, class Pack, std::size_t... I>
  EAUX_STATIC_FORMAT_NOINLINE static void emit_all_outlined(Sink& sink, Pack const& pack,
                                                            std::index_sequence<I...> seq) {
    emit_all_body<P>(sink, pack, seq);
  }

  template <inlining::policy P, class Sink, class Pack, std::size_t... I>
  static void emit_all_plain(Sink& sink, Pack const& pack, std::index_sequence<I...> seq) {
    emit_all_body<P>(sink, pack, seq);
  }

  template <inlining::policy P, class Sink, class Pack, std::size_t... I>
  EAUX_STATIC_FORMAT_ALWAYS_INLINE static void emit_all(Sink& sink, Pack const& pack, std::index_sequence<I...> seq) {
    if constexpr (P.inline_render) {
      emit_all_body<P>(sink, pack, seq);
    } else if constexpr (P.outline_render) {
      emit_all_outlined<P>(sink, pack, seq);
    } else {
      emit_all_plain<P>(sink, pack, seq);
    }
  }

  template <std::size_t I, inlining::policy P, class Sink, class Pack>
  static void emit(Sink& sink, [[maybe_unused]] Pack const& pack) {
    constexpr detail::segment seg = parsed.segments[I];
    if constexpr (seg.kind == detail::segment_kind::literal) {
      sink.put(std::string_view(parsed.text + seg.begin, seg.size));
    } else {
      detail::write_argument<detail::without_offsets(seg.spec), seg.arg,
                             detail::substring<S, seg.spec.raw_begin, seg.spec.raw_size>(), P>(
          sink, detail::pick<seg.arg>(pack));
    }
  }
};

namespace detail {

// Stands in for a rejected format string so the error is reported once, at the literal.
struct invalid_format {
  template <class... Args>
  std::string operator()(Args const&...) const {
    return {};
  }
  template <inlining::policy = inlining::default_policy, class... Args>
  std::string str(Args const&...) const {
    return {};
  }
  template <inlining::policy = inlining::default_policy, class Out, class... Args>
  Out to(Out out, Args const&...) const {
    return out;
  }
  template <static_format::simd::digit_policy Digits = static_format::simd::scalar_digits, class Out, class... Args>
  Out simd_to(Out out, Args const&...) const {
    return out;
  }
  template <class Out, class... Args>
  std::format_to_n_result<Out> to_n(Out out, std::iter_difference_t<Out>, Args const&...) const {
    return {out, 0};
  }
};

template <syntax Syn, fixed_string S, inlining::policy Default = inlining::default_policy>
constexpr auto make_format() {
  constexpr auto info = scan<Syn>(S.view());
  if constexpr (format_string_error<info.error, info.offset>()) {
    return compiled_format<Syn, S, Default>{};
  } else {
    return invalid_format{};
  }
}

}  // namespace detail

inline namespace literals {

template <fixed_string S>
constexpr auto operator""_pfmt() {
  return detail::make_format<detail::syntax::printf, S>();
}

template <fixed_string S>
constexpr auto operator""_bfmt() {
  return detail::make_format<detail::syntax::brace, S>();
}

// Like _pfmt and _bfmt, but operator(), str and to default to inlining::all_outline.
template <fixed_string S>
constexpr auto operator""_pfmt_noinline() {
  return detail::make_format<detail::syntax::printf, S, inlining::all_outline>();
}

template <fixed_string S>
constexpr auto operator""_bfmt_noinline() {
  return detail::make_format<detail::syntax::brace, S, inlining::all_outline>();
}

}  // namespace literals

}  // namespace eaux::text::static_format

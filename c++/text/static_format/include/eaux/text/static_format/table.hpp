#pragma once

// Tables from columns: one container per column (structure of arrays), a header, a line per row
// and a footer, in one call.
//
//   auto const fmt = table().header("{:>8} {:>8}\n"_bfmt).rows("{:8.3f} {:8.3f}\n"_bfmt).footer("{} rows\n"_bfmt);
//   std::size_t overflowed = fmt.header_data("x", "y").row_data(xs, ys).footer_data(n).to(buffer);
//
// The formats are compile-time constants, so `table()` and its `header`, `rows` and `footer`
// calls build a formatter that holds nothing but the formats. `header_data`, `row_data` and
// `footer_data` bind data to it and return a short-lived object that holds references, meant
// for one expression. See README.md ("Tables").

#include <eaux/text/static_format/static_format.hpp>

#include <algorithm>
#include <array>
#include <cmath>
#include <concepts>
#include <cstddef>
#include <cstring>
#include <iterator>
#include <ranges>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>

namespace eaux::text::static_format {

namespace detail::table_impl {

struct none {
  static constexpr std::size_t arguments = 0;
};
struct unset {};

template <class F>
concept row_format = requires {
  F::parsed_format();
  F::segment_count;
  F::arguments;
};

template <class F>
concept section_format = std::same_as<F, none> || requires { F::arguments; };

// The layout of one row: where each segment starts, and the row with its literals filled in and
// every field blank.
template <class Row>
struct layout {
  static constexpr auto const& parsed = Row::parsed_format();
  static constexpr std::size_t count = Row::segment_count;

  static constexpr std::size_t length = [] {
    std::size_t n = 0;
    for (std::size_t i = 0; i < count; ++i) {
      auto const& seg = parsed.segments[i];
      n += seg.kind == segment_kind::literal ? seg.size : seg.spec.width;
    }
    return n;
  }();

  static constexpr std::array<std::size_t, count> offset = [] {
    std::array<std::size_t, count> o{};
    std::size_t n = 0;
    for (std::size_t i = 0; i < count; ++i) {
      auto const& seg = parsed.segments[i];
      o[i] = n;
      n += seg.kind == segment_kind::literal ? seg.size : seg.spec.width;
    }
    return o;
  }();

  static constexpr std::array<char, length> row_template = [] {
    std::array<char, length> t{};
    for (std::size_t i = 0; i < count; ++i) {
      auto const& seg = parsed.segments[i];
      if (seg.kind == segment_kind::literal) {
        for (std::size_t k = 0; k < seg.size; ++k) t[offset[i] + k] = parsed.text[seg.begin + k];
      } else {
        for (std::size_t k = 0; k < seg.spec.width; ++k) t[offset[i] + k] = ' ';
      }
    }
    return t;
  }();
};

// Whether every field of the row format has a width.
template <class Row>
constexpr bool fields_fixed() {
  for (std::size_t i = 0; i < Row::segment_count; ++i) {
    auto const& seg = Row::parsed_format().segments[i];
    if (seg.kind == segment_kind::argument && seg.spec.width == 0) return false;
  }
  return true;
}

// Whether every field of the row format is a %f field with a one-byte fill.
template <class Row>
constexpr bool fields_float() {
  for (std::size_t i = 0; i < Row::segment_count; ++i) {
    auto const& seg = Row::parsed_format().segments[i];
    if (seg.kind != segment_kind::argument) continue;
    if (seg.spec.conversion != 'f' && seg.spec.conversion != 'F') return false;
    if (seg.spec.fill.size != 1) return false;
  }
  return true;
}

template <class C>
using column_value = std::remove_cv_t<std::ranges::range_value_t<C>>;

template <class C>
concept float_column = std::ranges::contiguous_range<C> &&
                       (std::same_as<column_value<C>, float> || std::same_as<column_value<C>, double>);

// Receives the text of one cell. Bytes past the field width are dropped, but size still counts
// them, so size == width means the text fit exactly.
struct cell_sink {
  char* out;
  std::size_t width;
  std::size_t size = 0;

  void put(std::string_view s) noexcept {
    if (size < width) std::memcpy(out + size, s.data(), std::min(s.size(), width - size));
    size += s.size();
  }
  void put(char c) noexcept { put(std::string_view(&c, 1)); }
  void fill(char c, std::size_t n) noexcept {
    if (size < width) std::memset(out + size, c, std::min(n, width - size));
    size += n;
  }
};

// Formats one value into its field with the scalar writer. Returns false, with the field filled
// with `overflow`, when the text is not exactly as wide as the field.
template <field_spec Spec, std::floating_point F>
bool scalar_cell(char* field, F value, char overflow) {
  constexpr std::size_t width = Spec.width;
  // A finite value of 10^width or more has more integral digits than the field is wide.
  if (std::isfinite(value) && static_cast<double>(std::fabs(value)) >= simd::pow10(width)) {
    std::memset(field, overflow, width);
    return false;
  }
  cell_sink sink{field, width};
  write_float<Spec, inlining::default_policy>(sink, value);
  if (sink.size != width) {
    std::memset(field, overflow, width);
    return false;
  }
  return true;
}

template <class... Ts>
using args_tuple = std::tuple<Ts const&...>;

template <class T>
constexpr auto section_args(T const& t) {
  if constexpr (std::same_as<T, unset>) {
    return std::tuple<>{};
  } else {
    return t;
  }
}

template <class Header, class Rows, class Footer, class H, class R, class F, bool HasLimit>
class bound_table;

}  // namespace detail::table_impl

// What `write` returns: the iterator past the output, and the number of cells that overflowed.
template <class Out>
struct table_result {
  Out out;
  std::size_t overflowed;
};

template <class Header, class Rows, class Footer>
class table_formats {
 public:
  template <class F>
  constexpr auto header(F) const noexcept {
    static_assert(detail::table_impl::section_format<F>, "static_format table: header() takes a format built with _bfmt or _pfmt (or their _noinline forms)");
    return table_formats<F, Rows, Footer>{};
  }
  template <class F>
  constexpr auto rows(F) const noexcept {
    static_assert(detail::table_impl::row_format<F>, "static_format table: rows() takes a format built with _bfmt or _pfmt (or their _noinline forms)");
    return table_formats<Header, F, Footer>{};
  }
  template <class F>
  constexpr auto footer(F) const noexcept {
    static_assert(detail::table_impl::section_format<F>, "static_format table: footer() takes a format built with _bfmt or _pfmt (or their _noinline forms)");
    return table_formats<Header, Rows, F>{};
  }

  template <class... Args>
  auto header_data(Args const&... args) const {
    using namespace detail::table_impl;
    return bound_table<Header, Rows, Footer, args_tuple<Args...>, unset, unset, false>{args_tuple<Args...>{args...}, unset{}, unset{}};
  }
  template <class... Cols>
  auto row_data(Cols const&... cols) const {
    using namespace detail::table_impl;
    return bound_table<Header, Rows, Footer, unset, args_tuple<Cols...>, unset, false>{unset{}, args_tuple<Cols...>{cols...}, unset{}};
  }
  template <class... Args>
  auto footer_data(Args const&... args) const {
    using namespace detail::table_impl;
    return bound_table<Header, Rows, Footer, unset, unset, args_tuple<Args...>, false>{unset{}, unset{}, args_tuple<Args...>{args...}};
  }
};

// Starts a table formatter: `table().header(...).rows(...).footer(...)`.
constexpr auto table() noexcept {
  return table_formats<detail::table_impl::none, detail::table_impl::none, detail::table_impl::none>{};
}

namespace detail::table_impl {

template <class Header, class Rows, class Footer, class H, class R, class F, bool HasLimit>
class bound_table {
 public:
  constexpr bound_table(H h, R r, F f) : header_(std::move(h)), rows_(std::move(r)), footer_(std::move(f)) {}

  template <class... Args>
  auto header_data(Args const&... args) const {
    static_assert(std::same_as<H, unset>, "static_format table: header_data was already given");
    return rebind<args_tuple<Args...>, R, F, HasLimit>(args_tuple<Args...>{args...}, rows_, footer_);
  }
  template <class... Cols>
  auto row_data(Cols const&... cols) const {
    static_assert(std::same_as<R, unset>, "static_format table: row_data was already given");
    return rebind<H, args_tuple<Cols...>, F, HasLimit>(header_, args_tuple<Cols...>{cols...}, footer_);
  }
  template <class... Args>
  auto footer_data(Args const&... args) const {
    static_assert(std::same_as<F, unset>, "static_format table: footer_data was already given");
    return rebind<H, R, args_tuple<Args...>, HasLimit>(header_, rows_, args_tuple<Args...>{args...});
  }

  // Caps the number of rows. Required when a column is not a std::ranges::sized_range; such a
  // column is read up to `n` elements.
  auto limit(std::size_t n) const {
    auto result = rebind<H, R, F, true>(header_, rows_, footer_);
    result.limit_ = n;
    return result;
  }
  // The character that fills a cell whose value does not fit (default '_').
  constexpr bound_table overflow_fill(char c) const {
    auto result = *this;
    result.overflow_ = c;
    return result;
  }
  // The character that fills a cell below the end of its column (default '-').
  constexpr bound_table missing_fill(char c) const {
    auto result = *this;
    result.missing_ = c;
    return result;
  }

  // The number of rows that `to` and `write` produce.
  std::size_t row_count() const {
    static_assert(!std::same_as<R, unset>, "static_format table: row_data is required");
    return count_rows(rows_);
  }

  // Writes the table and returns the number of cells that overflowed (0 means clean). `out` must
  // have room for the header, `row_count()` times the row length in bytes and the footer.
  // `Digits` chooses the digit stage of the vector path, as it does for simd_to:
  // simd::scalar_digits (the default) or simd::vector_digits.
  template <static_format::simd::digit_policy Digits = static_format::simd::scalar_digits, std::output_iterator<char const&> Out>
  std::size_t to(Out out) const {
    return write<Digits>(std::move(out)).overflowed;
  }

  // Like `to`, and also returns the iterator past the output.
  template <static_format::simd::digit_policy Digits = static_format::simd::scalar_digits, std::output_iterator<char const&> Out>
  table_result<Out> write(Out out) const {
    check();
    if constexpr (is_valid) {
      if constexpr (char_contiguous<Out>) {
        char* const first = std::to_address(out);
        char* p = first;
        if constexpr (!std::same_as<Header, none>) p = put_section<Header>(p, section_args(header_));
        std::size_t const n = row_count();
        std::size_t const overflowed = write_rows<Digits>(p, n);
        p += n * layout<Rows>::length;
        if constexpr (!std::same_as<Footer, none>) p = put_section<Footer>(p, section_args(footer_));
        return {out + (p - first), overflowed};
      } else {
        std::string text;
        if constexpr (!std::same_as<Header, none>) text = string_section<Header>(section_args(header_));
        std::size_t const n = row_count();
        std::size_t const start = text.size();
        text.resize(start + n * layout<Rows>::length);
        std::size_t const overflowed = write_rows<Digits>(text.data() + start, n);
        if constexpr (!std::same_as<Footer, none>) text += string_section<Footer>(section_args(footer_));
        return {std::copy(text.begin(), text.end(), std::move(out)), overflowed};
      }
    } else {
      return {std::move(out), 0};
    }
  }

 private:
  template <class, class, class, class, class, class, bool>
  friend class bound_table;

  template <class H2, class R2, class F2, bool L2>
  auto rebind(H2 h, R2 r, F2 f) const {
    bound_table<Header, Rows, Footer, H2, R2, F2, L2> result{std::move(h), std::move(r), std::move(f)};
    result.limit_ = limit_;
    result.overflow_ = overflow_;
    result.missing_ = missing_;
    return result;
  }

  template <class Fmt, class Tuple>
  static char* put_section(char* p, Tuple const& args) {
    return std::apply([&](auto const&... a) { return Fmt{}.template to<inlining::default_policy>(p, a...); }, args);
  }
  template <class Fmt, class Tuple>
  static std::string string_section(Tuple const& args) {
    return std::apply([&](auto const&... a) { return Fmt{}.template str<inlining::default_policy>(a...); }, args);
  }

  template <class... Cols>
  static constexpr void check_columns(std::tuple<Cols const&...> const*) {
    static_assert((std::ranges::contiguous_range<Cols const> && ...),
                  "static_format table: a column must be a std::ranges::contiguous_range (std::vector, std::array, std::span or a C array)");
    static_assert((float_column<Cols const> && ...), "static_format table: a column must hold float or double");
    static_assert(HasLimit || (std::ranges::sized_range<Cols const> && ...),
                  "static_format table: a column that is not a std::ranges::sized_range needs limit(n)");
    static_assert(Rows::arguments == sizeof...(Cols),
                  "static_format table: the number of columns given to row_data must equal the arguments of the row format");
  }

  static constexpr bool is_valid = [] {
    if constexpr (row_format<Rows> && !std::same_as<R, unset>) {
      return fields_fixed<Rows>() && fields_float<Rows>() && Rows::arguments > 0;
    } else {
      return false;
    }
  }();

  static constexpr void check() {
    static_assert(!std::same_as<Rows, none>, "static_format table: rows() is required");
    static_assert(!std::same_as<R, unset>, "static_format table: row_data is required");
    static_assert(std::same_as<H, unset> || !std::same_as<Header, none>,
                  "static_format table: header_data given but the table has no header()");
    static_assert(std::same_as<F, unset> || !std::same_as<Footer, none>,
                  "static_format table: footer_data given but the table has no footer()");
    static_assert(!std::same_as<H, unset> || Header::arguments == 0,
                  "static_format table: the header format takes arguments, so header_data is required");
    static_assert(!std::same_as<F, unset> || Footer::arguments == 0,
                  "static_format table: the footer format takes arguments, so footer_data is required");
    if constexpr (row_format<Rows> && !std::same_as<R, unset>) {
      static_assert(Rows::arguments > 0, "static_format table: the row format must have at least one field");
      static_assert(fields_fixed<Rows>(), "static_format table: every field of the row format must have a fixed width, such as {:8.3f} or %8.3f");
      static_assert(fields_float<Rows>(), "static_format table: every field of the row format must be a %f field (float or double) with a one-byte fill");
      check_columns(static_cast<R const*>(nullptr));
    }
  }

  template <class... Cols>
  std::size_t count_rows(std::tuple<Cols const&...> const& cols) const {
    std::size_t n = 0;
    std::apply([&](auto const&... c) { ((n = std::max(n, column_size(c))), ...); }, cols);
    if constexpr (HasLimit) n = std::min(n, limit_);
    return n;
  }
  std::size_t count_rows(unset const&) const { return 0; }

  template <class C>
  std::size_t column_size(C const& c) const {
    if constexpr (std::ranges::sized_range<C>) {
      return static_cast<std::size_t>(std::ranges::size(c));
    } else {
      return limit_;
    }
  }

  template <class Digits>
  std::size_t write_rows(char* out, std::size_t n) const {
    using L = layout<Rows>;
    constexpr std::size_t lanes = simd::lanes;
    std::size_t overflowed = 0;
    for (std::size_t i = 0; i < n; i += lanes) {
      std::size_t const m = std::min(lanes, n - i);
      for (std::size_t r = 0; r < m; ++r) std::memcpy(out + (i + r) * L::length, L::row_template.data(), L::length);
      [&]<std::size_t... I>(std::index_sequence<I...>) { (field<Digits, I>(out, i, m, overflowed), ...); }(std::make_index_sequence<L::count>{});
    }
    return overflowed;
  }

  // MSVC warns (C4268) that this array is filled with zeros, although the lambda computes it.
#if defined(_MSC_VER)
#pragma warning(push)
#pragma warning(disable : 4268)
#endif
  template <std::size_t RowLength, std::size_t FieldOffset>
  static constexpr std::array<std::size_t, simd::lanes> batch_offsets = [] {
    std::array<std::size_t, simd::lanes> o{};
    for (std::size_t k = 0; k < simd::lanes; ++k) o[k] = k * RowLength + FieldOffset;
    return o;
  }();
#if defined(_MSC_VER)
#pragma warning(pop)
#endif

  template <class Digits, std::size_t I>
  void field(char* out, std::size_t i, std::size_t m, std::size_t& overflowed) const {
    using L = layout<Rows>;
    constexpr segment seg = L::parsed.segments[I];
    if constexpr (seg.kind == segment_kind::argument) {
      constexpr field_spec spec = without_offsets(seg.spec);
      constexpr std::size_t width = spec.width;
      auto const& col = std::get<seg.arg>(rows_);
      using T = column_value<std::remove_cvref_t<decltype(col)>>;
      std::size_t const size = column_size(col);
      auto const* const data = std::ranges::data(col);
      if constexpr (simd::available && Rows::simd_field(seg.spec)) {
        if (m == simd::lanes && i + simd::lanes <= size) {
          double converted[simd::lanes];
          double const* values;
          if constexpr (std::same_as<T, double>) {
            values = data + i;
          } else {
            for (std::size_t k = 0; k < simd::lanes; ++k) converted[k] = static_cast<double>(data[i + k]);
            values = converted;
          }
          if (simd::format_fixed<width, Rows::simd_field_precision(seg.spec), spec.fill.bytes[0], simd::lanes,
                                 batch_offsets<L::length, L::offset[I]>, Digits>(values, out + i * L::length)) [[likely]] {
            return;
          }
        }
      }
      for (std::size_t r = 0; r < m; ++r) {
        char* const cell = out + (i + r) * L::length + L::offset[I];
        if (i + r >= size) {
          std::memset(cell, missing_, width);
        } else if (!scalar_cell<spec>(cell, data[i + r], overflow_)) {
          ++overflowed;
        }
      }
    }
  }

  H header_;
  R rows_;
  F footer_;
  std::size_t limit_ = 0;
  char overflow_ = '_';
  char missing_ = '-';
};

}  // namespace detail::table_impl

}  // namespace eaux::text::static_format

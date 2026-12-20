// expect: needs limit\(n\)
#include <eaux/text/static_format/table.hpp>

#include <iterator>
#include <ranges>

using namespace eaux::text::static_format;
using namespace eaux::text::static_format::literals;

std::size_t f(char* out, double const* p) {
  std::ranges::subrange<double const*, std::unreachable_sentinel_t> const a(p, std::unreachable_sentinel);
  return table().rows("{:8.3f}\n"_bfmt).row_data(a).to(out);
}

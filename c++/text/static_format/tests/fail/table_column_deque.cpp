// expect: a column must be a std::ranges::contiguous_range
#include <eaux/text/static_format/table.hpp>

#include <deque>

using namespace eaux::text::static_format;
using namespace eaux::text::static_format::literals;

std::size_t f(char* out, std::deque<double> const& a) {
  return table().rows("{:8.3f}\n"_bfmt).row_data(a).to(out);
}

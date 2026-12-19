// expect: a column must be a std::ranges::contiguous_range
#include <eaux/text/static_format/table.hpp>

#include <list>

using namespace eaux::text::static_format;
using namespace eaux::text::static_format::literals;

std::size_t f(char* out, std::list<double> const& a) {
  return table().rows("{:8.3f}\n"_bfmt).row_data(a).to(out);
}

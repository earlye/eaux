// expect: header_data given but the table has no header\(\)
#include <eaux/text/static_format/table.hpp>

#include <vector>

using namespace eaux::text::static_format;
using namespace eaux::text::static_format::literals;

std::size_t f(char* out, std::vector<double> const& a) {
  return table().rows("{:8.3f}\n"_bfmt).header_data(1).row_data(a).to(out);
}

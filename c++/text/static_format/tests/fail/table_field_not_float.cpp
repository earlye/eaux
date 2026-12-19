// expect: every field of the row format must be a %f field
#include <eaux/text/static_format/table.hpp>

#include <vector>

using namespace eaux::text::static_format;
using namespace eaux::text::static_format::literals;

std::size_t f(char* out, std::vector<double> const& a) {
  return table().rows("{:8d}\n"_bfmt).row_data(a).to(out);
}

// expect: the header format takes arguments, so header_data is required
#include <eaux/text/static_format/table.hpp>

#include <vector>

using namespace eaux::text::static_format;
using namespace eaux::text::static_format::literals;

std::size_t f(char* out, std::vector<double> const& a) {
  return table().header("{}\n"_bfmt).rows("{:8.3f}\n"_bfmt).row_data(a).to(out);
}

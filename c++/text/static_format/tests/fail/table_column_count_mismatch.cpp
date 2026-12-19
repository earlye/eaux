// expect: the number of columns given to row_data must equal the arguments of the row format
#include <eaux/text/static_format/table.hpp>

#include <vector>

using namespace eaux::text::static_format;
using namespace eaux::text::static_format::literals;

std::size_t f(char* out, std::vector<double> const& a) {
  return table().rows("{:8.3f} {:8.3f}\n"_bfmt).row_data(a).to(out);
}

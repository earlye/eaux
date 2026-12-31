// expect: replacement field has no closing
#include <eaux/text/static_format/static_format.hpp>

using namespace eaux::text::static_format::literals;

char* f(char* out) { return "{0"_bfmt_noinline.to(out, 1); }

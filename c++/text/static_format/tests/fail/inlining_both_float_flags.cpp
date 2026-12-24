// expect: render or float_field has both its inline and its outline flag set
#include <eaux/text/static_format/static_format.hpp>

using namespace eaux::text::static_format::literals;

namespace inlining = eaux::text::static_format::inlining;

auto s = "x"_bfmt.str<inlining::policy{.inline_float_field = true, .outline_float_field = true}>();

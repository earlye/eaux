// expect: render or float_field has both its inline and its outline flag set
#include <eaux/text/static_format/static_format.hpp>

using namespace eaux::text::static_format::literals;

char buffer[8];
auto end = "x"_bfmt.to<eaux::text::static_format::inlining::policy{.inline_render = true, .outline_render = true}>(buffer);

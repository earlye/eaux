// expect: a site is set to both inline and outline
#include <eaux/text/static_format/static_format.hpp>

using namespace eaux::text::static_format::literals;

namespace inlining = eaux::text::static_format::inlining;

auto s = "x"_bfmt.str<inlining::policy{.inline_float_field = true, .outline_float_field = true}>();

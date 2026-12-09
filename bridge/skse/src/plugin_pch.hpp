#pragma once
#include <SKSE/Impl/PCH.h>
#include <string_view>

// CommonLib 7.5.4 generates unqualified "..."sv in plugin metadata.
// Import only this literal operator, not the entire std namespace.
using std::string_view_literals::operator""sv;

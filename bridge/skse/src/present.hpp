#pragma once
#include <cstdint>
namespace mstya::present {
using Tick = void (*)() noexcept;
using Visible = std::uint32_t (*)() noexcept;
// 0 not ready, 1 installed/already installed, 2 permanent failure, 3 changed chain.
int observe(void* swap, Tick tick, Visible visible) noexcept;
struct Stats { std::uint64_t presents, draws, skips, errors; std::uint32_t last_error; std::int32_t render_hresult; std::uint64_t thread_switches, overlaps; std::uint32_t thread_id; };
Stats stats() noexcept;
}

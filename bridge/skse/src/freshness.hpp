#pragma once
#include <atomic>
#include <cstdint>
namespace mstya {
// Monotonic milliseconds; zero means no usable snapshot. Separate visibility
// from Session phase so temporary menus do not require a generation change.
class Freshness {
public:
    static constexpr std::uint64_t max_age_ms = 500;
    static constexpr std::uint64_t sample_ms = 50;
    void hide() noexcept { stamp_.store(0, std::memory_order_release); }
    void publish(std::uint64_t now) noexcept { stamp_.store(now, std::memory_order_release); }
    bool visible(std::uint64_t now) const noexcept {
        const auto s = stamp_.load(std::memory_order_acquire);
        return s && now >= s && now - s <= max_age_ms;
    }
    bool due(std::uint64_t now) noexcept {
        auto prev = last_request_.load(std::memory_order_relaxed);
        if (now < prev || now - prev < sample_ms) return false;
        return last_request_.compare_exchange_strong(prev, now, std::memory_order_relaxed);
    }
private:
    std::atomic<std::uint64_t> stamp_{0}, last_request_{0};
};
}

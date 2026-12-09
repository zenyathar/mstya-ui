#pragma once
#include <atomic>
namespace mstya::present {
// Single nonblocking admission to our overlay and its downstream Present.
// Does not serialize or suppress the host's own Present calls.
class PresentGate {
    std::atomic_flag busy_ = ATOMIC_FLAG_INIT;
public:
    class Lease {
        PresentGate* owner_;
    public:
        explicit Lease(PresentGate& gate) noexcept
            : owner_(gate.busy_.test_and_set(std::memory_order_acquire) ? nullptr : &gate) {}
        ~Lease() { if (owner_) owner_->busy_.clear(std::memory_order_release); }
        Lease(const Lease&) = delete;
        Lease& operator=(const Lease&) = delete;
        explicit operator bool() const noexcept { return owner_ != nullptr; }
    };
};
}

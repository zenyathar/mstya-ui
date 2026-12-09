#pragma once
#include "mstya/ffi.h"
#include <cstdint>
#include <limits>
#include <optional>

namespace mstya {
// No RE types here. Caller serializes access (including queued-task tickets).
class Session {
public:
    enum class Phase { boot, loading, ready, main_menu, suspended, fault };
    struct Ticket { std::uint64_t generation; };

    Phase phase() const noexcept { return phase_; }
    std::uint64_t generation() const noexcept { return generation_; }
    std::uint32_t transition(std::uint32_t event) noexcept {
        if (phase_ == Phase::fault) return MSTYA_INTERNAL;
        if ((event == MSTYA_LOAD_SUCCEEDED || event == MSTYA_LOAD_FAILED) && phase_ != Phase::loading)
            return MSTYA_WRONG_PHASE;
        Phase next;
        switch (event) {
        case MSTYA_BEGIN_LOAD: next = Phase::loading; break;
        case MSTYA_LOAD_SUCCEEDED: case MSTYA_NEW_GAME: next = Phase::ready; break;
        case MSTYA_MAIN_MENU: next = Phase::main_menu; break;
        case MSTYA_LOAD_FAILED: case MSTYA_SUSPEND: next = Phase::suspended; break;
        default: return MSTYA_BAD_VALUE;
        }
        std::uint64_t g{};
        auto rc = mstya_transition(MSTYA_ABI_VERSION, event, &g);
        if (rc != MSTYA_OK) {
            phase_ = Phase::fault;
            requested_.reset();
            return rc;
        }
        generation_ = g;
        sequence_ = 0;
        phase_ = next;
        requested_.reset(); // A pending task may still exist but owns no old snapshot.
        return rc;
    }
    // Coalesce triggers into at most one queued task, even across a reload.
    bool request() noexcept {
        if (phase_ != Phase::ready) return false;
        requested_ = Ticket{generation_};
        if (queued_) return false;
        queued_ = true;
        return true;
    }
    void enqueue_failed() noexcept { queued_ = false; requested_.reset(); }
    std::optional<Ticket> take() noexcept {
        queued_ = false;
        auto result = requested_;
        requested_.reset();
        if (!result || !current(*result)) return std::nullopt;
        return result;
    }
    bool current(Ticket t) const noexcept {
        return phase_ == Phase::ready && generation_ == t.generation;
    }
    std::uint32_t publish(Ticket t, MstyaSnapshot value) noexcept {
        if (!current(t)) return MSTYA_STALE;
        if (sequence_ == (std::numeric_limits<std::uint64_t>::max)()) {
            transition(MSTYA_SUSPEND);
            return MSTYA_EXHAUSTED;
        }
        value.generation = t.generation;
        value.sequence = sequence_ + 1;
        const auto rc = mstya_publish(MSTYA_ABI_VERSION, &value, sizeof(value));
        if (rc == MSTYA_OK) ++sequence_;
        else transition(MSTYA_SUSPEND); // Never keep a known-invalid snapshot active.
        return rc;
    }
private:
    Phase phase_{Phase::boot};
    std::uint64_t generation_{0}, sequence_{0};
    bool queued_{false};
    std::optional<Ticket> requested_;
};
}

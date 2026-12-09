#include "mstya/ffi.h"
#include <atomic>
#include <cmath>
#include <cstdlib>
#include <iostream>
#include <limits>
#include <thread>

#define CHECK(expr) do { if (!(expr)) { std::cerr << "FAIL line " << __LINE__ << ": " << #expr << '\n'; std::abort(); } } while (false)

constexpr uint32_t abi = MSTYA_ABI_VERSION;
static MstyaSnapshot sample(uint64_t generation, uint64_t sequence) {
    return {generation, sequence, 75.0f, 100.0f, 100.0f, 100.0f,
            50.0f, 100.0f, MSTYA_ALIVE | MSTYA_IN_COMBAT, 0};
}
static uint64_t transition(uint32_t event) {
    uint64_t generation = 0;
    CHECK(mstya_transition(abi, event, &generation) == MSTYA_OK);
    CHECK(generation != 0);
    return generation;
}
static uint32_t publish(const MstyaSnapshot& s) {
    return mstya_publish(abi, &s, sizeof(s));
}
static uint32_t frame(MstyaFrame& f) {
    return mstya_get_frame(abi, 1920, 1080, &f, sizeof(f));
}
int main() {
    CHECK(mstya_abi_version() == abi);
    MstyaFrame f{};
    CHECK(frame(f) == MSTYA_OK && f.count == 0);
    uint64_t g = transition(MSTYA_NEW_GAME);
    CHECK(frame(f) == MSTYA_OK && f.count == 0);
    auto s = sample(g, 1);
    CHECK(mstya_publish(abi + 1, &s, sizeof(s)) == MSTYA_BAD_ABI);
    CHECK(mstya_publish(abi, &s, sizeof(s) - 1) == MSTYA_BAD_SIZE);
    CHECK(mstya_publish(abi, nullptr, sizeof(s)) == MSTYA_BAD_POINTER);
    CHECK(publish(s) == MSTYA_OK);
    CHECK(publish(s) == MSTYA_OUT_OF_ORDER);
    CHECK(frame(f) == MSTYA_OK && f.count == 9);
    CHECK(f.generation == g && f.revision != 0);
    CHECK(mstya_frame_is_current(abi, f.generation, f.revision) == MSTYA_OK);
    CHECK(f.quads[2].rgba[0] == 61 && f.quads[2].rgba[3] == 245);
    auto invalid = sample(g, 2);
    invalid.health_max = std::numeric_limits<float>::quiet_NaN();
    CHECK(publish(invalid) == MSTYA_INVALID_VITALS);
    invalid = sample(g, 2); invalid.reserved = 1;
    CHECK(publish(invalid) == MSTYA_BAD_VALUE);
    invalid = sample(g, 2); invalid.flags |= 128;
    CHECK(publish(invalid) == MSTYA_BAD_VALUE);
    CHECK(mstya_frame_is_current(abi, f.generation, f.revision) == MSTYA_OK);
    constexpr char theme[] = "version=1\nwidth=400\nanchor=top-left\noffset_y=20\nmagicka=#01020380";
    constexpr char bad_theme[] = "version=1\nwidth=NaN";
    uint32_t line = 0;
    CHECK(mstya_set_theme(abi, reinterpret_cast<const uint8_t*>(bad_theme), sizeof(bad_theme)-1, &line) == MSTYA_BAD_VALUE);
    CHECK(line == 2 && mstya_frame_is_current(abi, f.generation, f.revision) == MSTYA_OK);
    CHECK(mstya_set_theme(abi, reinterpret_cast<const uint8_t*>(theme), sizeof(theme)-1, &line) == MSTYA_OK);
    CHECK(line == 0 && mstya_frame_is_current(abi, f.generation, f.revision) == MSTYA_STALE);
    CHECK(frame(f) == MSTYA_OK && f.count == 9);
    CHECK(f.quads[0].x == 0 && f.quads[0].y == 20 && f.quads[0].width == 400);
    CHECK(f.quads[2].rgba[0] == 1 && f.quads[2].rgba[3] == 128);
    const auto old = f.generation, revision = f.revision;
    transition(MSTYA_BEGIN_LOAD);
    CHECK(mstya_frame_is_current(abi, old, revision) == MSTYA_STALE);
    CHECK(frame(f) == MSTYA_OK && f.count == 0);
    CHECK(publish(sample(old, 2)) == MSTYA_WRONG_PHASE);
    g = transition(MSTYA_LOAD_SUCCEEDED);
    CHECK(frame(f) == MSTYA_OK && f.count == 0);
    CHECK(publish(sample(old, 2)) == MSTYA_WRONG_GENERATION);
    CHECK(publish(sample(g, 1)) == MSTYA_OK);
    CHECK(frame(f) == MSTYA_OK && f.count == 9);
    CHECK(f.quads[0].width == 400); // theme is process-wide, not save-specific
    CHECK(mstya_get_frame(abi, 0, 1080, &f, sizeof(f)) == MSTYA_BAD_VALUE);
    CHECK(f.count == 0);
    s = sample(g, 2); s.flags = 0;
    CHECK(publish(s) == MSTYA_OK);
    CHECK(frame(f) == MSTYA_OK && f.count == 0);
    transition(MSTYA_BEGIN_LOAD); transition(MSTYA_LOAD_FAILED);
    CHECK(frame(f) == MSTYA_OK && f.count == 0);
    // Concurrent producer and consumer; no assumption about scheduling order.
    std::atomic<bool> start{false};
    std::atomic<bool> done{false};
    std::thread producer([&] {
        while (!start.load(std::memory_order_acquire)) { std::this_thread::yield(); }
        for (int reload = 0; reload < 300; ++reload) {
            transition(MSTYA_BEGIN_LOAD);
            auto generation = transition(MSTYA_LOAD_SUCCEEDED);
            for (uint64_t seq = 1; seq <= 20; ++seq) {
                CHECK(publish(sample(generation, seq)) == MSTYA_OK);
            }
        }
        transition(MSTYA_MAIN_MENU);
        done.store(true, std::memory_order_release);
    });
    uint64_t reads = 0, busy = 0;
    start.store(true, std::memory_order_release);
    do {
        auto rc = frame(f);
        if (rc == MSTYA_BUSY) { ++busy; CHECK(f.count == 0); continue; }
        CHECK(rc == MSTYA_OK);
        ++reads;
        CHECK(f.count == 0 || f.count == 9);
        for (uint32_t i = 0; i < f.count; ++i) {
            auto q = f.quads[i];
            CHECK(std::isfinite(q.x) && std::isfinite(q.y));
            CHECK(q.width > 0 && q.height > 0);
            CHECK(q.x >= 0 && q.y >= 0 && q.x + q.width <= 1920 && q.y + q.height <= 1080);
        }
        rc = mstya_frame_is_current(abi, f.generation, f.revision);
        CHECK(rc == MSTYA_OK || rc == MSTYA_STALE || rc == MSTYA_BUSY);
        std::this_thread::yield();
    } while (!done.load(std::memory_order_acquire));
    producer.join();
    CHECK(frame(f) == MSTYA_OK && f.count == 0);
    std::cout << "MSTYA FFI smoke PASS; reads=" << reads << ", busy=" << busy << '\n';
}

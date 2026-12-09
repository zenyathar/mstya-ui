#include "session.hpp"
#include <cstdlib>
#include <iostream>
#include <limits>

namespace {
void require(bool ok, const char* message) {
    if (!ok) { std::cerr << "FAIL: " << message << '\n'; std::exit(1); }
}
MstyaSnapshot valid() {
    MstyaSnapshot s{};
    s.health = 60; s.health_max = 100;
    s.magicka = 100; s.magicka_max = 100;
    s.stamina = 70; s.stamina_max = 100;
    s.flags = MSTYA_ALIVE;
    return s;
}
MstyaFrame frame() {
    MstyaFrame f{};
    require(mstya_get_frame(MSTYA_ABI_VERSION, 1920, 1080, &f, sizeof(f)) == MSTYA_OK, "get frame");
    return f;
}
}
int main() {
    using mstya::Session;
    Session s;
    require(mstya_abi_version() == MSTYA_ABI_VERSION, "ABI version");
    require(!s.request(), "boot cannot enqueue");
    require(s.transition(MSTYA_LOAD_SUCCEEDED) == MSTYA_WRONG_PHASE, "unmatched postload");
    require(s.transition(MSTYA_NEW_GAME) == MSTYA_OK, "new game");
    require(frame().count == 0, "no HUD before snapshot");
    require(s.request() && !s.request(), "one queued task");
    const auto old = s.take();
    require(old.has_value(), "initial ticket");
    require(s.publish(*old, valid()) == MSTYA_OK, "first publish");
    require(frame().count > 0, "real Rust generates geometry");
    require(s.request(), "queue previous generation");
    require(s.transition(MSTYA_BEGIN_LOAD) == MSTYA_OK, "begin load");
    require(frame().count == 0 && !s.request(), "loading hides and blocks capture");
    require(s.transition(MSTYA_LOAD_SUCCEEDED) == MSTYA_OK, "load succeeded");
    require(!s.request(), "reuse already queued task, new ticket only");
    const auto fresh = s.take();
    require(fresh && fresh->generation != old->generation, "fresh capture ticket");
    require(s.publish(*old, valid()) == MSTYA_STALE, "old captured data rejected");
    require(frame().count == 0, "old data does not activate HUD");
    require(s.publish(*fresh, valid()) == MSTYA_OK, "new capture accepted");
    auto dead = valid(); dead.flags = 0;
    require(s.publish(*fresh, dead) == MSTYA_OK && frame().count == 0, "death hides HUD");
    auto invalid = valid(); invalid.health_max = std::numeric_limits<float>::quiet_NaN();
    require(s.publish(*fresh, invalid) == MSTYA_INVALID_VITALS, "NaN rejected");
    require(s.phase() == Session::Phase::suspended && frame().count == 0, "invalid capture suspends");
    require(!s.request(), "suspended does not capture");
    require(s.transition(MSTYA_BEGIN_LOAD) == MSTYA_OK, "retry load");
    require(s.transition(MSTYA_LOAD_FAILED) == MSTYA_OK && frame().count == 0, "failed load hides");
    for (int i = 0; i < 300; ++i) {
        require(s.transition(MSTYA_BEGIN_LOAD) == MSTYA_OK, "stress begin");
        require(s.transition(MSTYA_LOAD_SUCCEEDED) == MSTYA_OK, "stress post");
        require(s.request() && !s.request(), "stress coalescing");
        auto ticket = s.take(); require(ticket.has_value(), "stress take");
        require(s.publish(*ticket, valid()) == MSTYA_OK, "stress publish");
        require(s.request(), "queue before menu");
        require(s.transition(MSTYA_MAIN_MENU) == MSTYA_OK, "main menu");
        require(!s.take() && frame().count == 0, "cancel queued capture");
        require(s.publish(*ticket, valid()) == MSTYA_STALE, "reject late publication");
    }
    require(s.transition(MSTYA_NEW_GAME) == MSTYA_OK, "new session after stress");
    require(s.request(), "enqueue failure test"); s.enqueue_failed();
    require(s.request(), "can requeue after enqueue failed");
    require(s.take().has_value(), "requeue accepted");
    std::cout << "MSTYA session QA PASS: 300 reloads, real Rust ABI, coalescing, stale capture and invalidation\n";
}

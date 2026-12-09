#include "present_gate.hpp"
#include <atomic>
#include <thread>
#include <cstdlib>
#include <iostream>
using mstya::present::PresentGate;
void check(bool v) { if (!v) std::abort(); }
int main() {
    PresentGate gate;
    for(int i=0;i<100;++i) {
        { PresentGate::Lease first(gate); check(bool(first));
          std::thread other([&] { PresentGate::Lease second(gate); check(!second); });
          other.join(); }
        std::thread other([&] { PresentGate::Lease next(gate); check(bool(next)); });
        other.join();
    }
    std::atomic<int> active{0}, entered{0};
    auto stress=[&] { for(int i=0;i<10000;++i) {
        PresentGate::Lease lease(gate); if (!lease) continue;
        check(active.fetch_add(1)==0); ++entered;
        check(active.fetch_sub(1)==1);
    }};
    std::thread a(stress),b(stress),c(stress); a.join();b.join();c.join();
    check(entered>0 && active==0);
    std::cout << "MSTYA Present gate QA PASS: 100 handoffs, overlap rejection, 30000 attempts\n";
}

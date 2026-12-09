#include "freshness.hpp"
#include <cassert>
#include <iostream>
#include <thread>
#include <vector>
int main() {
    mstya::Freshness f;
    assert(!f.visible(1000));
    f.publish(1000);
    assert(f.visible(1000) && f.visible(1500));
    assert(!f.visible(1501) && !f.visible(999));
    f.hide(); assert(!f.visible(1000));
    f.publish(2000); assert(f.visible(2000));
    assert(f.due(2000)); assert(!f.due(2049)); assert(f.due(2050));
    std::atomic<unsigned> winners{0};
    std::vector<std::thread> threads;
    for (int i=0;i<32;++i) threads.emplace_back([&]{ if(f.due(2100)) ++winners; });
    for(auto& t:threads)t.join();
    assert(winners == 1);
    std::cout << "MSTYA freshness QA PASS: hide, timeout, cadence, concurrent coalescing\n";
}

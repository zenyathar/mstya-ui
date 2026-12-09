#include "theme_watch.hpp"
#include <cassert>
#include <fstream>
#include <iostream>
using mstya::ThemeFile;
using mstya::ThemeWatch;
using Kind = ThemeFile::Kind;
int main(int argc, char** argv) {
    assert(argc == 2);
    const std::filesystem::path p = argv[1];
    auto write = [&](const std::string& bytes) { std::ofstream out(p, std::ios::binary); out << bytes; assert(out.good()); };
    ThemeWatch w;
    auto poll = [&](std::uint64_t time) { return w.poll(time, mstya::read_theme_file(p, 8192)); };
    auto result = poll(0);
    assert(result && result->kind == Kind::missing);
    write("version=1\nwidth=340\n");
    assert(!w.due(499));
    assert(!poll(500));
    result = poll(1000);
    assert(result && result->bytes == "version=1\nwidth=340\n");
    assert(!poll(1500));
    // Save with same length and unchanged timestamp: content comparison wins.
    const auto timestamp = std::filesystem::last_write_time(p);
    write("version=1\nwidth=350\n");
    std::filesystem::last_write_time(p, timestamp);
    assert(!poll(2000));
    write("version=1\nwidth=360\n");
    assert(!poll(2500));
    result = poll(3000);
    assert(result && result->bytes.find("360") != std::string::npos);
    write("version=1\nwidth=NaN\n"); // Rust, not watcher, validates syntax.
    assert(!poll(3500));
    assert(poll(4000));
    assert(!poll(4500));
    std::filesystem::remove(p);
    assert(!poll(5000));
    result = poll(5500);
    assert(result && result->kind == Kind::missing);
    write(std::string(8193, 'x'));
    assert(!poll(6000));
    result = poll(6500);
    assert(result && result->kind == Kind::oversized);
    assert(!poll(7000));
    write("");
    assert(!poll(7500));
    result = poll(8000);
    assert(result && result->kind == Kind::content && result->bytes.empty());
    write("version=1\nwidth=340\n");
    assert(!poll(8500));
    result = poll(9000);
    assert(result && result->bytes.find("340") != std::string::npos);
    std::filesystem::remove(p);
    std::filesystem::create_directory(p);
    assert(!poll(9500));
    result = poll(10000);
    assert(result && result->kind == Kind::unreadable);
    std::filesystem::remove(p);
    std::cout << "MSTYA theme watch QA PASS: startup, debounce, same timestamp, malformed bytes, deletion, oversized, recovery\n";
}

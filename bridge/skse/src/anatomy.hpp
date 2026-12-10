#pragma once
#include "RE/Skyrim.h"
#include "SKSE/SKSE.h"
#include "anatomy_deep.hpp"
#include <chrono>
#include <filesystem>
#include <mutex>
#include <optional>
#include <sstream>

namespace mstya::anatomy {
// Existing SKSE capture task only. No engine object survives this call.
inline constexpr auto enable_path = "Data/SKSE/Plugins/MSTYAUI.enable-anatomy";
inline constexpr auto request_path = "Data/SKSE/Plugins/MSTYAUI.anatomy-request";
inline constexpr auto periodic_path = "Data/SKSE/Plugins/MSTYAUI.anatomy-periodic";
inline bool enabled = false; // configured before listener registration
inline bool periodic = false;
inline std::mutex scan_gate;
inline std::uint64_t next_poll = 0;
inline ChangeTracker tracker;
inline bool request_warned = false;
inline void configure() {
    std::error_code ec;
    enabled = std::filesystem::is_regular_file(enable_path, ec);
    ec.clear();
    periodic = enabled && std::filesystem::is_regular_file(periodic_path, ec);
    SKSE::log::info("Portrait Lab P01.2 Deep Anatomy: {} (2s scans, auto change reports, periodic={})", enabled ? "ON" : "OFF", periodic);
}
inline std::optional<std::string> poll(std::uint64_t now, std::uint64_t generation, std::uint32_t flags) noexcept {
    if (!enabled) return std::nullopt;
    try {
        std::unique_lock lock(scan_gate, std::try_to_lock);
        if (!lock || now < next_poll) return std::nullopt;
        next_poll = now + 2000;
        auto* player = RE::PlayerCharacter::GetSingleton();
        if (!player || !player->GetParentCell()) { tracker.reset(); return std::nullopt; }
        auto* root = third_person<RE::NiAVObject>(player);
        if (!root || !supports_nodes<RE::NiAVObject>) { tracker.reset(); return std::nullopt; }
        std::error_code ec;
        bool force = false;
        if (std::filesystem::is_regular_file(request_path, ec) && !ec) {
            force = std::filesystem::remove(request_path, ec) && !ec;
            if (!force && !request_warned) {
                SKSE::log::warn("Anatomy request not consumed; automatic reports still enabled");
                request_warned = true;
            }
        } else request_warned = false;
        const auto start = std::chrono::steady_clock::now();
        DeepAdapter<RE::NiAVObject, RE::BSShaderProperty> adapter;
        auto report = walk(root, adapter);
        const auto race = race_id(player);
        auto sig = signature(generation, race, report, adapter.details, adapter.ids);
        const auto us = std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now() - start).count();
        const char* reason = tracker.observe(std::move(sig), now, force, periodic);
        if (!reason) return std::nullopt;
        std::ostringstream s;
        s.imbue(std::locale::classic());
        s << "ANATOMY BEGIN version=P01.2 reason=" << reason << " gen=" << generation << " flags=" << flags
          << " race=0x" << std::hex << race << std::dec << " source=Get3D(false)"
          << " nodes=" << report.rows.size() << " branches=" << report.branches
          << " geometry_candidates=" << report.geometries << " slots=" << report.slots
          << " null_slots=" << report.null_slots << " repeated=" << report.repeated
          << " unsupported_branches=" << report.unsupported_branches
          << " truncated=" << (report.truncated() || adapter.ids.capped) << " node_limit=" << report.node_limit
          << " slot_limit=" << report.slot_limit << " depth_limit=" << report.depth_limit
          << " resources=" << adapter.ids.tokens.size() << " resource_limit=" << adapter.ids.capped
          << " scan_us=" << us;
        for (const auto& row : report.rows) {
            const auto& d = adapter.details.at(row.id);
            s << "\nnode=" << row.id << " object=" << d.object << " parent=";
            if (row.parent == no_parent) s << '-'; else s << row.parent;
            s << " depth=" << row.depth << " branch=" << row.info.branch
              << " geometry_candidate=" << row.info.geometry << " skin=" << row.info.skin
              << " type=[" << row.info.type << "] name=[" << row.info.name << ']'
              << d.stable << d.volatile_fields;
        }
        s << "\nANATOMY END gen=" << generation;
        return s.str();
    } catch (const std::exception& e) {
        SKSE::log::warn("Anatomy diagnostic C++ exception: {}", e.what());
    } catch (...) {
        SKSE::log::warn("Anatomy diagnostic unknown C++ exception");
    }
    return std::nullopt;
}
} // namespace mstya::anatomy

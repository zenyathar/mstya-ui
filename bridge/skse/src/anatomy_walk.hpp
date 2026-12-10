#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <unordered_set>
#include <utility>
#include <vector>

namespace mstya::anatomy {
// Value-only result. No engine pointers escape the walk.
struct NodeInfo {
    std::string name, type;
    bool branch{};
    bool geometry{};
    int skin{-1}; // -1 unknown, 0 absent, 1 present
};
struct Row {
    std::size_t id, parent, depth;
    NodeInfo info;
};
struct Limits {
    std::size_t nodes{2048}, slots{8192}, depth{64};
};
struct Report {
    std::vector<Row> rows;
    std::size_t slots{}, null_slots{}, repeated{}, branches{}, geometries{}, unsupported_branches{};
    bool node_limit{}, slot_limit{}, depth_limit{};
    bool truncated() const noexcept { return node_limit || slot_limit || depth_limit || unsupported_branches; }
};
inline constexpr std::size_t no_parent = static_cast<std::size_t>(-1);

// Adapter::describe(Node*) -> NodeInfo; Adapter::children(Node*, callback) -> bool
// (false means child enumeration unavailable, not an empty child list).
// callback returns false to stop enumeration. No callbacks may retain pointers.
template<class Node, class Adapter>
Report walk(Node* root, Adapter& adapter, Limits limits = {}) {
    Report out;
    std::unordered_set<Node*> seen;
    const auto visit = [&](auto&& self, Node* node, std::size_t parent, std::size_t depth) -> void {
        if (!node) return;
        if (depth > limits.depth) { out.depth_limit = true; return; }
        if (seen.contains(node)) { ++out.repeated; return; }
        if (out.rows.size() >= limits.nodes) { out.node_limit = true; return; }
        seen.insert(node);
        const auto id = out.rows.size();
        auto info = adapter.describe(node);
        const bool branch = info.branch;
        if (branch) ++out.branches;
        if (info.geometry) ++out.geometries;
        out.rows.push_back({id, parent, depth, std::move(info)});
        if (!branch) return;
        const bool supported = adapter.children(node, [&](Node* child) {
            if (out.slots >= limits.slots) { out.slot_limit = true; return false; }
            ++out.slots;
            if (!child) ++out.null_slots;
            else self(self, child, id, depth + 1);
            return !out.node_limit && !out.slot_limit;
        });
        if (!supported) ++out.unsupported_branches;
    };
    visit(visit, root, no_parent, 0);
    return out;
}
} // namespace mstya::anatomy

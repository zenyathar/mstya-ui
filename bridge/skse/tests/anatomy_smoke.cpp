#include "anatomy_adapter.hpp"
#include <cassert>
#include <iostream>
#include <vector>
using namespace mstya::anatomy;

struct Node;
struct RTTI { const char* name; const char* GetName() const { return name; } };
struct Ptr { Node* p; Node* get() const { return p; } };
struct Geo { struct Data { bool skinInstance; } data{true}; Data& GetGeometryRuntimeData() { return data; } };
struct Node {
    const char* name;
    RTTI rtti;
    bool branch;
    Geo* geo{};
    std::vector<Ptr> children{};
    Node* AsNode() { return branch ? this : nullptr; }
    Geo* AsGeometry() { return geo; }
    const RTTI* GetRTTI() const { return &rtti; }
    auto& GetChildren() { return children; }
};
struct Player {
    Node* root;
    Node* Get3D(bool first) { assert(!first); return root; }
};
struct Unknown {};
struct UnsupportedAdapter {
    NodeInfo describe(Node*) { return {"root", "NiNode", true, false, -1}; }
    template<class V> bool children(Node*, V&&) { return false; }
};
int main() {
    Geo g;
    Node root{"root", {"NiNode"}, true};
    Node child{"head\nname", {"BSFaceGenNiNode"}, true};
    Node mesh{"headmesh", {"BSTriShape"}, false, &g};
    Node unknown_mesh{"custom", {"BSDynamicTriShape"}, false};
    root.children = {{&child}, {nullptr}, {&mesh}, {&unknown_mesh}};
    child.children = {{&root}, {&mesh}};
    Player p{&root};
    assert(third_person<Node>(&p) == &root);
    Unknown unknown;
    assert(third_person<Node>(&unknown) == nullptr);
    assert(race_id(&unknown) == 0);
    Adapter<Node> adapter;
    auto r = walk(&root, adapter);
    assert(r.rows.size() == 4 && r.branches == 2 && r.geometries == 2);
    assert(r.slots == 6 && r.null_slots == 1 && r.repeated == 2 && !r.truncated());
    assert(r.rows[0].parent == no_parent && r.rows[1].parent == 0 && r.rows[2].parent == 1);
    assert(r.rows[1].info.name == "head?name" && r.rows[1].info.type == "BSFaceGenNiNode");
    assert(r.rows[2].info.skin == 1 && r.rows[3].info.skin == -1);
    r = walk(&root, adapter, {2, 8192, 64});
    assert(r.rows.size() == 2 && r.node_limit && r.truncated());
    r = walk(&root, adapter, {2048, 1, 64});
    assert(r.slots == 1 && r.slot_limit && r.truncated());
    r = walk(&root, adapter, {2048, 8192, 0});
    assert(r.rows.size() == 1 && r.depth_limit && r.truncated());
    r = walk(static_cast<Node*>(nullptr), adapter);
    assert(r.rows.empty() && !r.truncated());
    UnsupportedAdapter bad;
    r = walk(&root, bad);
    assert(r.unsupported_branches == 1 && r.truncated());
    std::vector<int> invalid_children{42};
    assert(!enumerate<Node>(invalid_children, [](Node*) { return true; }));
    assert(safe_text(std::string(500, 'x').c_str()).size() == 160);
    // Stress caps and cycle protection with a synthetic large graph.
    std::vector<Node> large(10000, Node{"node", {"NiNode"}, true});
    for (auto& n : large) root.children.push_back({&n});
    r = walk(&root, adapter);
    assert(r.rows.size() == 2048 && r.node_limit && r.slots <= 8192);
    std::cout << "MSTYA Anatomy QA PASS: graph, cycles, nulls, parent IDs, optional APIs, caps, 10000 nodes\n";
}

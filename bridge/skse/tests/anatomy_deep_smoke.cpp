#include "anatomy_deep.hpp"
#include <cassert>
#include <iostream>
#include <limits>
using namespace mstya::anatomy;

namespace mock {
struct Node;
struct RTTI { const char* name; const char* GetName() const { return name; } };
template<class T> struct Ptr { T* p{}; T* get() const { return p; } explicit operator bool() const { return p != nullptr; } };
struct Bound { struct Point { float x{}, y{}, z{}; } center; float radius{1}; };
struct SkinData { unsigned bones{12}; void* boneData{}; };
struct Skin { Ptr<SkinData> skinData; Node* rootParent{}; void* skinPartition{}; Node** bones{}; const void** boneWorldTransforms{}; };
struct Property { RTTI rtti{"BSLightingShaderProperty"}; const RTTI* GetRTTI() const { return &rtti; } void* material{}; };
template<class T> T netimmerse_cast(Property* p) { return p; }
struct VertexDesc { unsigned GetSize() const { return 32; } unsigned GetFlags() const { return 7; } };
struct Geo {
    struct Data { Ptr<Skin> skinInstance; void* rendererData{}; Ptr<Property> properties[2]; VertexDesc vertexDesc; } data;
    struct Model { Bound modelBound; } model;
    Data& GetGeometryRuntimeData() { return data; }
    Model& GetModelData() { return model; }
};
struct Tri { struct Data { unsigned numVertices{400}, numTriangles{600}; } data; Data& GetTrishapeRuntimeData() { return data; } };
struct Dynamic { struct Data { void* dynamicData{}; unsigned dynamicDataSize{6400}; } data; Data& GetDynamicTrishapeRuntimeData() { return data; } };
struct Node {
    const char* name; RTTI rtti; bool branch;
    Geo* geo{}; Tri* tri{}; Dynamic* dyn{};
    Bound worldBound{};
    std::vector<Ptr<Node>> children{};
    Node* AsNode() { return branch ? this : nullptr; }
    Geo* AsGeometry() { return geo; }
    Tri* AsTriShape() { return tri; }
    Dynamic* AsDynamicTriShape() { return dyn; }
    const RTTI* GetRTTI() const { return &rtti; }
    auto& GetChildren() { return children; }
};
}
int main() {
    using namespace mock;
    Node root{"root", {"NiNode"}, true};
    SkinData sd;
    Skin sk; sk.skinData.p = &sd; sk.rootParent = &root;
    Node* bones[] = {&root}; // deliberately shorter than skinData count; never read!
    sk.bones = bones;
    int renderer{}, material{}, dynbuf{}, replacement{};
    Property prop; prop.material = &material;
    Geo g; g.data.skinInstance.p = &sk; g.data.rendererData = &renderer; g.data.properties[1].p = &prop;
    Tri t; Dynamic d; d.data.dynamicData = &dynbuf;
    Node mesh{"head", {"BSDynamicTriShape"}, false, &g, &t, &d};
    Node mesh2{"mouth", {"BSTriShape"}, false, &g, &t};
    root.children = {{&mesh}, {&mesh2}, {nullptr}, {&root}};
    auto scan = [&](std::uint64_t gen, std::uint32_t race) {
        DeepAdapter<Node, Property> a;
        auto r = walk(&root, a);
        assert(r.rows.size() == 3 && a.details.size() == 3 && r.repeated == 1);
        assert(a.details[1].stable.find("skin_root=1") != std::string::npos);
        assert(a.details[1].stable.find("skin_bones=12") != std::string::npos);
        assert(a.details[1].stable.find("vertices=400 triangles=600") != std::string::npos);
        assert(a.details[1].stable.find("dynamic_data_size_raw=6400") != std::string::npos);
        assert(a.details[1].stable.find("prop1_material=") != std::string::npos);
        assert(a.details[1].stable.find("prop1_type=[BSLightingShaderProperty]") != std::string::npos);
        auto alias = a.ids.ids.at(reinterpret_cast<std::uintptr_t>(g.data.rendererData));
        assert(a.details[1].stable.find("renderer_data=" + std::to_string(alias)) != std::string::npos);
        assert(a.details[2].stable.find("renderer_data=" + std::to_string(alias)) != std::string::npos);
        assert(a.details[1].volatile_fields.find("world_bound=") != std::string::npos);
        return signature(gen, race, r, a.details, a.ids);
    };
    auto first = scan(2, 1);
    mesh.worldBound.center.x = 50;
    assert(scan(2, 1) == first);
    mesh.worldBound.radius = std::numeric_limits<float>::quiet_NaN();
    assert(scan(2, 1) == first);
    g.data.rendererData = &replacement;
    auto second = scan(2, 1);
    assert(second != first);
    assert(scan(2, 2) != second);
    ChangeTracker tracker;
    assert(std::string(tracker.observe(first, 0, false, false)) == "initial");
    assert(!tracker.observe(first, 2000, false, false));
    assert(!tracker.observe(second, 4000, false, false));
    assert(!tracker.observe(first, 6000, false, false));
    assert(!tracker.observe(second, 8000, false, false));
    assert(std::string(tracker.observe(second, 10000, false, false)) == "changed");
    assert(!tracker.observe(second, 12000, false, true));
    assert(std::string(tracker.observe(second, 40000, false, true)) == "periodic");
    assert(std::string(tracker.observe(second, 42000, true, false)) == "request");
    assert(std::string(tracker.observe(scan(4, 1), 44000, false, false)) == "initial");
    tracker.reset();
    assert(std::string(tracker.observe(second, 46000, false, false)) == "initial");
    // Missing accessors and null resources are supported.
    struct Empty {} e;
    IdentityTable ids;
    assert(ids.id(&e) == 1 && ids.id(&e) == 1 && ids.id(static_cast<void*>(nullptr)) == 0);
    std::ostringstream s, v;
    geometry<void>(s, v, ids, &e);
    assert(s.str().empty() && v.str().empty());
    std::vector<int> many(IdentityTable::limit + 1);
    IdentityTable bounded;
    for (std::size_t i = 0; i < IdentityTable::limit; ++i) assert(bounded.id(&many[i]) == i + 1);
    assert(bounded.id(&many.back()) == UINT32_MAX && bounded.capped);
    std::cout << "MSTYA Deep Anatomy QA PASS: resource aliases, bounds, dynamic metadata, debounce, reload, caps\n";
}

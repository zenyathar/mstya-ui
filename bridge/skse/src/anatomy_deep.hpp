#pragma once
#include "anatomy_adapter.hpp"
#include <cmath>
#include <iomanip>
#include <locale>
#include <optional>
#include <sstream>
#include <unordered_map>

namespace mstya::anatomy {
// IDs are local to one scan. Address tokens are compared as integers only;
// no engine object, pointer or reference is kept alive by this inspector.
struct IdentityTable {
    static constexpr std::size_t limit = 32768;
    std::unordered_map<std::uintptr_t, std::uint32_t> ids;
    std::vector<std::uintptr_t> tokens;
    bool capped{};
    template<class P> std::uint32_t id(const P& p) {
        if constexpr (requires { static_cast<const void*>(raw(p)); }) {
            auto v = reinterpret_cast<std::uintptr_t>(static_cast<const void*>(raw(p)));
            if (!v) return 0;
            if (auto it = ids.find(v); it != ids.end()) return it->second;
            if (tokens.size() >= limit) { capped = true; return UINT32_MAX; }
            const auto next = static_cast<std::uint32_t>(tokens.size() + 1);
            ids.emplace(v, next);
            tokens.push_back(v);
            return next;
        } else return UINT32_MAX;
    }
};
struct DeepRow {
    std::uint32_t object{};
    std::string stable, volatile_fields;
};
struct Signature {
    std::uint64_t generation{};
    std::uint32_t race{};
    std::string topology;
    std::vector<std::uintptr_t> tokens;
    bool operator==(const Signature&) const = default;
};
// Debounce changes across two consecutive scans; initial scan and explicit
// request are immediate. A generation change never inherits the old baseline.
class ChangeTracker {
    std::optional<Signature> last_, pending_;
    std::uint64_t last_emit_{};
public:
    void reset() { last_.reset(); pending_.reset(); last_emit_ = 0; }
    const char* observe(Signature value, std::uint64_t now, bool force, bool periodic) {
        const char* reason = nullptr;
        if (!last_ || last_->generation != value.generation) reason = "initial";
        else if (force) reason = "request";
        else if (value == *last_) pending_.reset();
        else if (pending_ && value == *pending_) reason = "changed";
        else pending_ = value;
        if (!reason && periodic && now >= last_emit_ && now - last_emit_ >= 30000)
            reason = "periodic";
        if (reason) { last_ = std::move(value); pending_.reset(); last_emit_ = now; }
        return reason;
    }
};

template<class P> void resource(std::ostream& s, IdentityTable& ids, const char* name, const P& p) {
    s << ' ' << name << '=' << ids.id(p);
}
template<class B> void bound(std::ostream& s, const char* name, const B& b) {
    if constexpr (requires { static_cast<float>(b.center.x); static_cast<float>(b.center.y); static_cast<float>(b.center.z); static_cast<float>(b.radius); }) {
        const float x = b.center.x, y = b.center.y, z = b.center.z, r = b.radius;
        s << ' ' << name << '=';
        if (std::isfinite(x) && std::isfinite(y) && std::isfinite(z) && std::isfinite(r) && r >= 0)
            s << x << ',' << y << ',' << z << ',' << r;
        else s << "invalid";
    }
}
template<class T> void counts(std::ostream& s, const T& d) {
    if constexpr (requires { static_cast<std::uint64_t>(d.numVertices); }) s << " vertices=" << static_cast<std::uint64_t>(d.numVertices);
    if constexpr (requires { static_cast<std::uint64_t>(d.numTriangles); }) s << " triangles=" << static_cast<std::uint64_t>(d.numTriangles);
}
template<class T> void tri(std::ostream& s, T* t) {
    if constexpr (requires { t->GetTrishapeRuntimeData(); }) counts(s, t->GetTrishapeRuntimeData());
    else if constexpr (requires { t->GetTriShapeRuntimeData(); }) counts(s, t->GetTriShapeRuntimeData());
    else counts(s, *t);
}
template<class D> void dynamic_fields(std::ostream& s, IdentityTable& ids, const D& d) {
    if constexpr (requires { d.dynamicData; }) resource(s, ids, "dynamic_data", d.dynamicData);
    if constexpr (requires { static_cast<std::uint64_t>(d.dynamicDataSize); }) s << " dynamic_data_size_raw=" << static_cast<std::uint64_t>(d.dynamicDataSize);
    else if constexpr (requires { static_cast<std::uint64_t>(d.dataSize); }) s << " dynamic_data_size_raw=" << static_cast<std::uint64_t>(d.dataSize);
}
template<class D> void dynamic(std::ostream& s, IdentityTable& ids, D* d) {
    s << " dynamic=1";
    if constexpr (requires { d->GetDynamicTrishapeRuntimeData(); }) dynamic_fields(s, ids, d->GetDynamicTrishapeRuntimeData());
    else if constexpr (requires { d->GetDynamicTriShapeRuntimeData(); }) dynamic_fields(s, ids, d->GetDynamicTriShapeRuntimeData());
    else dynamic_fields(s, ids, *d);
}
template<class S> void skin(std::ostream& s, IdentityTable& ids, S* p) {
    if (!p) return;
    if constexpr (requires { p->rootParent; }) resource(s, ids, "skin_root", p->rootParent);
    if constexpr (requires { p->skinPartition; }) resource(s, ids, "partition", p->skinPartition);
    if constexpr (requires { p->bones; }) resource(s, ids, "bone_array", p->bones);
    if constexpr (requires { p->boneWorldTransforms; }) resource(s, ids, "bone_world_array", p->boneWorldTransforms);
    // Matrix buffers can be swapped by the renderer. Do not dereference or use
    // their identity as a structural change signal.
    if constexpr (requires { p->skinData; }) {
        resource(s, ids, "skin_data", p->skinData);
        if constexpr (std::is_pointer_v<decltype(raw(p->skinData))>) {
            if (auto* data = raw(p->skinData)) {
                if constexpr (requires { static_cast<std::uint64_t>(data->bones); }) s << " skin_bones=" << static_cast<std::uint64_t>(data->bones);
                if constexpr (requires { data->boneData; }) resource(s, ids, "bone_data", data->boneData);
            }
        }
    }
}
// Shader is a dependent type. Only a checked engine RTTI cast is permitted.
// A missing cast API leaves the material unreported, never a reinterpret_cast.
template<class Shader, class P> void property(std::ostream& s, IdentityTable& ids, P* p, unsigned slot) {
    if (!p) return;
    if constexpr (requires { p->GetRTTI(); }) s << " prop" << slot << "_type=[" << type_name(p->GetRTTI()) << ']';
    if constexpr (!std::is_void_v<Shader> && requires { static_cast<Shader*>(netimmerse_cast<Shader*>(p)); }) {
        if (auto* shader = netimmerse_cast<Shader*>(p)) {
            if constexpr (requires { shader->material; }) s << " prop" << slot << "_material=" << ids.id(shader->material);
        }
    }
}
template<class Shader, class G> void geometry(std::ostream& s, std::ostream& v, IdentityTable& ids, G* g) {
    if constexpr (requires { g->GetGeometryRuntimeData(); }) {
        auto&& d = g->GetGeometryRuntimeData();
        if constexpr (requires { d.rendererData; }) resource(s, ids, "renderer_data", d.rendererData);
        if constexpr (requires { d.skinInstance; }) {
            resource(s, ids, "skin_instance", d.skinInstance);
            if constexpr (std::is_pointer_v<decltype(raw(d.skinInstance))>) skin(s, ids, raw(d.skinInstance));
        }
        if constexpr (requires { static_cast<std::uint64_t>(d.vertexDesc.GetSize()); }) s << " vertex_size_raw=" << static_cast<std::uint64_t>(d.vertexDesc.GetSize());
        if constexpr (requires { static_cast<std::uint64_t>(d.vertexDesc.GetFlags()); }) s << " vertex_flags=" << static_cast<std::uint64_t>(d.vertexDesc.GetFlags());
        // Only statically sized property arrays; never guess a pointer's length.
        if constexpr (requires { d.properties; }) {
            using Props = std::remove_reference_t<decltype(d.properties)>;
            if constexpr (std::is_array_v<Props>) {
                constexpr auto n = std::extent_v<Props>;
                for (unsigned i = 0; i < n && i < 8; ++i) {
                    s << " prop" << i << '=' << ids.id(d.properties[i]);
                    if constexpr (std::is_pointer_v<decltype(raw(d.properties[i]))>) property<Shader>(s, ids, raw(d.properties[i]), i);
                }
            }
        }
    }
    if constexpr (requires { g->GetModelData().modelBound; }) bound(v, "model_bound", g->GetModelData().modelBound);
    else if constexpr (requires { g->modelBound; }) bound(v, "model_bound", g->modelBound);
}
template<class N, class Shader = void> struct DeepAdapter : Adapter<N> {
    IdentityTable ids;
    std::vector<DeepRow> details;
    NodeInfo describe(N* n) {
        auto info = anatomy::describe(n);
        DeepRow row;
        row.object = ids.id(n);
        std::ostringstream s, v;
        s.imbue(std::locale::classic()); v.imbue(std::locale::classic());
        if constexpr (requires { n->AsGeometry(); }) {
            if (auto* g = n->AsGeometry()) geometry<Shader>(s, v, ids, g);
        }
        if constexpr (requires { n->AsTriShape(); }) {
            if (auto* t = n->AsTriShape()) tri(s, t);
        }
        if constexpr (requires { n->AsDynamicTriShape(); }) {
            if (auto* d = n->AsDynamicTriShape()) dynamic(s, ids, d);
        }
        if constexpr (requires { n->worldBound; }) bound(v, "world_bound", n->worldBound);
        else if constexpr (requires { n->GetWorldBound(); }) bound(v, "world_bound", n->GetWorldBound());
        row.stable = s.str(); row.volatile_fields = v.str();
        details.push_back(std::move(row));
        return info;
    }
};
// No transforms, current pose, vitals, or bounds in the change signature.
// Exact comparison (not a hash) avoids collisions in the serialized metadata.
inline Signature signature(std::uint64_t generation, std::uint32_t race, const Report& report,
    const std::vector<DeepRow>& details, const IdentityTable& ids) {
    std::ostringstream s;
    s.imbue(std::locale::classic());
    s << report.slots << ':' << report.null_slots << ':' << report.repeated << ':' << report.truncated() << ':' << ids.capped << ';';
    for (const auto& row : report.rows) {
        const auto& d = details.at(row.id);
        s << row.id << ':' << row.parent << ':' << row.depth << ':' << row.info.branch << ':' << row.info.geometry << ':' << row.info.skin << ':'
          << row.info.name.size() << ':' << row.info.name << row.info.type.size() << ':' << row.info.type
          << ':' << d.object << ':' << d.stable.size() << ':' << d.stable << ';';
    }
    return {generation, race, s.str(), ids.tokens};
}
} // namespace mstya::anatomy

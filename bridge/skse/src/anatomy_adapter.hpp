#pragma once
#include "anatomy_walk.hpp"
#include <string_view>
#include <type_traits>

namespace mstya::anatomy {
// Compile-time probes against the actual CommonLib headers. Unknown optional
// accessors are reported as unknown, not guessed via offsets or relocations.
inline std::string safe_text(const char* p) {
    if (!p) return {};
    std::string s;
    for (std::size_t i = 0; i < 160 && p[i]; ++i) {
        const auto c = static_cast<unsigned char>(p[i]);
        s.push_back(c < 32 || c == 127 ? '?' : static_cast<char>(c));
    }
    return s;
}
template<class T> std::string text_of(const T& value) {
    if constexpr (requires { static_cast<const char*>(value.c_str()); })
        return safe_text(static_cast<const char*>(value.c_str()));
    else if constexpr (std::is_convertible_v<T, const char*>)
        return safe_text(static_cast<const char*>(value));
    else return {};
}
template<class T> auto raw(const T& value) {
    if constexpr (std::is_pointer_v<T>) return value;
    else if constexpr (requires { value.get(); }) return value.get();
    else return nullptr;
}
template<class RTTI> std::string type_name(const RTTI* rtti) {
    if (!rtti) return {};
    if constexpr (requires { rtti->GetName(); }) return text_of(rtti->GetName());
    else if constexpr (requires { rtti->name; }) return text_of(rtti->name);
    else return {};
}
template<class G> int skin_present(G* g) {
    if (!g) return -1;
    if constexpr (requires { static_cast<bool>(g->GetGeometryRuntimeData().skinInstance); })
        return static_cast<bool>(g->GetGeometryRuntimeData().skinInstance) ? 1 : 0;
    else if constexpr (requires { static_cast<bool>(g->skinInstance); })
        return static_cast<bool>(g->skinInstance) ? 1 : 0;
    else return -1;
}
template<class N> NodeInfo describe(N* n) {
    NodeInfo out;
    if constexpr (requires { n->name; }) out.name = text_of(n->name);
    if constexpr (requires { n->GetRTTI(); }) out.type = type_name(n->GetRTTI());
    if constexpr (requires { n->AsNode(); }) out.branch = n->AsNode() != nullptr;
    if constexpr (requires { n->AsGeometry(); }) {
        if (auto* g = n->AsGeometry()) { out.geometry = true; out.skin = skin_present(g); }
    }
    if constexpr (requires { n->AsBSGeometry(); }) {
        if (auto* g = n->AsBSGeometry()) { out.geometry = true; out.skin = skin_present(g); }
    }
    // Class-name hints only; no unchecked downcasts. Do not infer skinning.
    if (!out.geometry) {
        const std::string_view t = out.type;
        out.geometry = t.find("TriShape") != t.npos || t.find("TriStrips") != t.npos ||
            t.find("Geometry") != t.npos || t == "BSSubIndexLandTriShape";
    }
    return out;
}
template<class N, class C, class Visitor> bool enumerate(C&& children, Visitor&& visitor) {
    if constexpr (requires { children.begin(); children.end(); }) {
        for (const auto& entry : children) {
            if constexpr (std::is_pointer_v<decltype(raw(entry))> && requires { static_cast<N*>(raw(entry)); }) {
                if (!visitor(static_cast<N*>(raw(entry)))) break;
            } else return false;
        }
        return true;
    } else return false;
}
template<class N> struct Adapter {
    NodeInfo describe(N* n) const { return anatomy::describe(n); }
    template<class Visitor> bool children(N* n, Visitor&& visitor) const {
        if constexpr (requires { n->AsNode(); }) {
            auto* branch = n->AsNode();
            if (!branch) return true;
            if constexpr (requires { branch->GetChildren(); })
                return enumerate<N>(branch->GetChildren(), std::forward<Visitor>(visitor));
            else if constexpr (requires { branch->children; })
                return enumerate<N>(branch->children, std::forward<Visitor>(visitor));
        }
        return false;
    }
};
template<class N> constexpr bool supports_nodes = requires(N* n) { n->AsNode(); };
template<class N, class P> N* third_person(P* player) {
    if constexpr (requires { static_cast<N*>(player->Get3D(false)); })
        return static_cast<N*>(player->Get3D(false));
    else return nullptr; // Never silently substitute the first-person model.
}
template<class P> std::uint32_t race_id(P* player) {
    if constexpr (requires { player->GetRace()->GetFormID(); }) {
        if (auto* race = player->GetRace()) return race->GetFormID();
    }
    return 0;
}
} // namespace mstya::anatomy

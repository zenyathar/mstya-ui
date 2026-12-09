// Standalone Windows SDK translation unit: no RE types or game calls.
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <dxgi.h>
#include <atomic>
#include "present.hpp"
#include "present_gate.hpp"

extern "C" std::uint32_t mstya_render_swapchain(void*, std::uint32_t (*)() noexcept);
extern "C" std::int32_t mstya_render_last_hresult();
namespace mstya::present {
namespace {
using Present = HRESULT (STDMETHODCALLTYPE*)(IDXGISwapChain*, UINT, UINT);
std::atomic<Present> original{nullptr};
std::atomic<void*> primary{nullptr};
std::atomic<Tick> tick_fn{nullptr};
std::atomic<Visible> visible_fn{nullptr};
std::atomic<bool> disabled{false};
std::atomic<std::uint64_t> presents{0}, draws{0}, skips{0}, errors{0};
std::atomic<std::uint32_t> last_error{0};
std::atomic<DWORD> render_thread{0};
std::atomic<std::uint64_t> thread_switches{0}, overlaps{0};
PresentGate present_gate;
// observe() is serialized by caller (game task); never reinstall in alpha.3.
void** installed_slot = nullptr;
thread_local bool in_present = false;
HRESULT STDMETHODCALLTYPE hook(IDXGISwapChain* chain, UINT sync, UINT flags) noexcept {
    const auto next = original.load(std::memory_order_acquire);
    // Original is published BEFORE the slot changes. Never skip native Present.
    if (!next) return E_UNEXPECTED; // invariant violation, not normal operation
    if (!in_present && !disabled.load(std::memory_order_acquire) &&
        chain == primary.load(std::memory_order_acquire) && !(flags & DXGI_PRESENT_TEST)) {
        // A load may temporarily move Present to another thread. Never wait
        // for an overlay on a different thread; forward native Present as-is.
        PresentGate::Lease lease(present_gate);
        if (!lease) { ++overlaps; return next(chain, sync, flags); }
        in_present = true;
        ++presents;
        const auto tid = GetCurrentThreadId();
        const auto previous_tid = render_thread.exchange(tid);
        if (previous_tid && previous_tid != tid) ++thread_switches;
        if (const auto tick = tick_fn.load()) tick();
        if (const auto visible = visible_fn.load(); visible && visible() && !disabled.load()) {
            const auto status = mstya_render_swapchain(chain, visible);
            if (status == 1) ++draws;
            else if (status >= 3) { ++errors; last_error.store(status); disabled.store(true); }
            else ++skips;
        } else ++skips;
        // Keep recursion guard across the downstream Present, including other overlays.
        const auto result = next(chain, sync, flags);
        in_present = false;
        return result;
    }
    return next(chain, sync, flags);
}
bool executable(void* p) noexcept {
    MEMORY_BASIC_INFORMATION mbi{};
    if (!p || !VirtualQuery(p, &mbi, sizeof(mbi)) || mbi.State != MEM_COMMIT ||
        (mbi.Protect & (PAGE_GUARD | PAGE_NOACCESS))) return false;
    const auto prot = mbi.Protect & 0xff;
    return prot == PAGE_EXECUTE || prot == PAGE_EXECUTE_READ || prot == PAGE_EXECUTE_READWRITE || prot == PAGE_EXECUTE_WRITECOPY;
}
}
int observe(void* swap, Tick tick, Visible visible) noexcept {
    if (disabled.load()) return 2;
    if (!swap || !tick || !visible) return 0;
    if (installed_slot) {
        if (primary.load() != swap) { disabled.store(true); last_error.store(6); return 3; }
        return 1;
    }
    // IDXGISwapChain inherits IUnknown, IDXGIObject and IDXGIDeviceSubObject;
    // Present is slot 8 in the public COM ABI. This is not a Skyrim RVA.
    auto** table = *reinterpret_cast<void***>(swap);
    if (!table) { disabled.store(true); last_error.store(9); ++errors; return 2; }
    auto** slot = table + 8;
    void* previous = *slot;
    if (!executable(previous) || previous == reinterpret_cast<void*>(&hook)) { disabled.store(true); last_error.store(10); ++errors; return 2; }
    // Do not knowingly chain a foreign vtable replacement in this alpha.
    // DXVK and Wine's built-in DXGI expose the same module names. This is
    // only a conservative module check, not detection of inline detours.
    HMODULE owner{};
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            reinterpret_cast<LPCWSTR>(previous), &owner) ||
        (owner != GetModuleHandleW(L"dxgi.dll") && owner != GetModuleHandleW(L"d3d11.dll"))) {
        disabled.store(true); last_error.store(8); ++errors; return 2;
    }
    DWORD protection{};
    if (!VirtualProtect(slot, sizeof(*slot), PAGE_READWRITE, &protection)) { disabled.store(true); last_error.store(11); ++errors; return 2; }
    original.store(reinterpret_cast<Present>(previous), std::memory_order_release);
    primary.store(swap, std::memory_order_release);
    tick_fn.store(tick); visible_fn.store(visible);
    const auto actual = InterlockedCompareExchangePointer(reinterpret_cast<void* volatile*>(slot), reinterpret_cast<void*>(&hook), previous);
    DWORD ignored{};
    const bool restored = VirtualProtect(slot, sizeof(*slot), protection, &ignored) != FALSE;
    if (actual != previous || !restored) {
        // If we did install, preserve original and keep forwarding, but disable drawing.
        disabled.store(true); last_error.store(7); ++errors;
        return 2;
    }
    installed_slot = slot;
    return 1;
}
Stats stats() noexcept { return {presents.load(), draws.load(), skips.load(), errors.load(), last_error.load(), mstya_render_last_hresult(), thread_switches.load(), overlaps.load(), render_thread.load()}; }
}

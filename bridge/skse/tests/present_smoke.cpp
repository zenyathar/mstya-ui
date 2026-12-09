#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d11.h>
#include <dxgi.h>
#include <cstdlib>
#include <atomic>
#include <thread>
#include <iostream>
#include "mstya/ffi.h"
#include "present.hpp"

namespace {
void require(bool ok, const char* message) {
    if (!ok) { const auto s = mstya::present::stats();
        std::cerr << "FAIL: " << message << " presents=" << s.presents << " draws=" << s.draws
                  << " errors=" << s.errors << " last_error=" << s.last_error << " hresult=" << s.render_hresult << '\n'; std::exit(1); }
}
template<class T> struct Com { T* p{}; ~Com(){ if(p) p->Release(); } };
std::uint32_t shown = 1;
std::uint64_t ticks = 0;
void tick() noexcept { ++ticks; }
std::uint32_t visible() noexcept { return shown; }
LRESULT CALLBACK window_proc(HWND w, UINT m, WPARAM a, LPARAM b) { return DefWindowProcW(w,m,a,b); }
// The main thread keeps pumping messages while a temporary Present thread
// runs; DXGI may wait on the window-owning thread.
void present_on_worker(IDXGISwapChain* swap) {
    std::atomic<bool> done{false};
    HRESULT result = E_FAIL;
    std::thread worker([&] { result=swap->Present(0,0); done.store(true, std::memory_order_release); });
    while (!done.load(std::memory_order_acquire)) {
        MSG msg{};
        while (PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)) { TranslateMessage(&msg); DispatchMessageW(&msg); }
        Sleep(1);
    }
    worker.join();
    require(SUCCEEDED(result),"worker Present forwards");
}
void publish(std::uint64_t gen, std::uint64_t seq, bool alive) {
    MstyaSnapshot s{}; s.generation=gen; s.sequence=seq;
    s.health=60; s.magicka=80; s.stamina=70; s.health_max=s.magicka_max=s.stamina_max=100;
    s.flags=alive ? MSTYA_ALIVE | MSTYA_IN_COMBAT : 0;
    require(mstya_publish(MSTYA_ABI_VERSION,&s,sizeof(s))==MSTYA_OK,"publish");
}
}
int main() {
    WNDCLASSW wc{}; wc.lpfnWndProc=window_proc; wc.hInstance=GetModuleHandleW(nullptr); wc.lpszClassName=L"MSTYAFirstBloodQA";
    require(RegisterClassW(&wc)!=0,"register QA window");
    const auto window=CreateWindowExW(0,wc.lpszClassName,L"MSTYA First Blood QA",WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT,CW_USEDEFAULT,640,480,nullptr,nullptr,wc.hInstance,nullptr);
    require(window!=nullptr,"create QA window"); ShowWindow(window,SW_SHOW);
    {
        Com<IDXGISwapChain> swap; Com<ID3D11Device> device; Com<ID3D11DeviceContext> context;
        DXGI_SWAP_CHAIN_DESC desc{}; desc.BufferDesc.Width=640; desc.BufferDesc.Height=480;
        desc.BufferDesc.Format=DXGI_FORMAT_R8G8B8A8_UNORM; desc.SampleDesc.Count=1;
        desc.BufferUsage=DXGI_USAGE_RENDER_TARGET_OUTPUT; desc.BufferCount=2; desc.OutputWindow=window;
        desc.Windowed=TRUE; desc.SwapEffect=DXGI_SWAP_EFFECT_DISCARD;
        const D3D_FEATURE_LEVEL level=D3D_FEATURE_LEVEL_11_0;
        require(SUCCEEDED(D3D11CreateDeviceAndSwapChain(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,0,&level,1,
            D3D11_SDK_VERSION,&desc,&swap.p,&device.p,nullptr,&context.p)),"D3D11 device+swap chain");
        std::uint64_t gen{};
        require(mstya_transition(MSTYA_ABI_VERSION,MSTYA_NEW_GAME,&gen)==MSTYA_OK,"new game");
        publish(gen,1,true);
        require(mstya::present::observe(swap.p,tick,visible)==1,"install Present hook");
        require(mstya::present::observe(swap.p,tick,visible)==1,"idempotent observe");
        // Clear our OWN test context, never a game context, before each present.
        for(int i=0;i<8;++i) {
            { Com<ID3D11Texture2D> texture; Com<ID3D11RenderTargetView> target;
              require(SUCCEEDED(swap.p->GetBuffer(0,__uuidof(ID3D11Texture2D),reinterpret_cast<void**>(&texture.p))),"test GetBuffer");
              require(SUCCEEDED(device.p->CreateRenderTargetView(texture.p,nullptr,&target.p)),"test RTV");
              const float c[4]={0.05f,0.07f,0.1f,1.0f}; context.p->ClearRenderTargetView(target.p,c); }
            require(SUCCEEDED(swap.p->Present(0,0)),"hook forwards Present");
        }
        require(mstya::present::stats().draws==8 && ticks==8,"eight real Rust draws and ticks");
        shown=0; require(SUCCEEDED(swap.p->Present(0,0)),"hidden Present");
        require(mstya::present::stats().draws==8,"visibility stops draw");
        shown=1; publish(gen,2,false);
        require(SUCCEEDED(swap.p->Present(0,0)),"dead Present");
        require(mstya::present::stats().draws==8,"death stops draw");
        require(mstya_transition(MSTYA_ABI_VERSION,MSTYA_BEGIN_LOAD,&gen)==MSTYA_OK,"preload");
        present_on_worker(swap.p);
        require(mstya::present::stats().draws==8,"loading stops draw");
        require(mstya_transition(MSTYA_ABI_VERSION,MSTYA_LOAD_SUCCEEDED,&gen)==MSTYA_OK,"postload");
        publish(gen,1,true);
        // Change only theme data, without re-installing the hook or recreating the renderer.
        constexpr char textured[] = "version=1\ntexture=nordic\n";
        std::uint32_t line = 0;
        require(mstya_set_theme(MSTYA_ABI_VERSION,reinterpret_cast<const std::uint8_t*>(textured),sizeof(textured)-1,&line)==MSTYA_OK,"switch to textured theme");
        context.p->ClearState(); // private QA context only
        require(SUCCEEDED(swap.p->ResizeBuffers(0,800,600,DXGI_FORMAT_UNKNOWN,0)),"resize (no retained backbuffer)");
        require(SUCCEEDED(swap.p->Present(0,0)),"Present after resize");
        require(mstya::present::stats().draws==9,"draw after resize");
        const auto before=mstya::present::stats();
        require(SUCCEEDED(swap.p->Present(0,DXGI_PRESENT_TEST)),"Present test forwards");
        require(mstya::present::stats().presents==before.presents && mstya::present::stats().draws==9,"test flag ignored by overlay");
        // Exercise actual renderer cache migration on a fresh game snapshot.
        present_on_worker(swap.p);
        require(mstya::present::stats().draws==10,"draw on migrated thread");
        constexpr char solid[] = "version=1\ntexture=none\n";
        require(mstya_set_theme(MSTYA_ABI_VERSION,reinterpret_cast<const std::uint8_t*>(solid),sizeof(solid)-1,&line)==MSTYA_OK,"switch back to solid theme");
        require(SUCCEEDED(swap.p->Present(0,0)),"return to original thread");
        require(mstya::present::stats().draws==11,"draw after thread returns");
        require(mstya::present::stats().thread_switches>=4,"thread handoffs observed");
        require(mstya::present::stats().overlaps==0,"sequential Present");
        require(mstya::present::stats().errors==0,"no errors");
    }
    DestroyWindow(window); UnregisterClassW(wc.lpszClassName,wc.hInstance);
    std::cout << "MSTYA Present QA PASS: real D3D11 hook, shared Rust ABI, visibility, death/load, resize, test flag, theme switches, thread migration\n";
}

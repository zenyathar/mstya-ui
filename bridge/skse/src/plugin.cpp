#include "RE/Skyrim.h"
#include "SKSE/SKSE.h"
#include "session.hpp"
#include "present.hpp"
#include "freshness.hpp"
#include "theme_watch.hpp"
#include "anatomy.hpp"
#include <chrono>
#include <filesystem>
#include <atomic>
#include <mutex>
#include <optional>
#include <string_view>
#include <exception>

namespace {
using Message = SKSE::MessagingInterface;
using mstya::Session;
std::mutex gate;
Session session;
mstya::Freshness freshness;
bool experimental_present = false; // set once before listener registration
std::atomic<std::uint64_t> last_log{0};
// Separate from the session gate; no file IO or parsing inside Present.
std::mutex theme_gate;
mstya::ThemeWatch theme_watch;
void poll_theme(std::uint64_t now) {
    constexpr auto path = "Data/SKSE/Plugins/MSTYAUI.theme";
    constexpr auto atlas_path = "Data/SKSE/Plugins/MSTYAUI.png";
    try {
        std::unique_lock lock(theme_gate, std::try_to_lock);
        if (!lock || !theme_watch.due(now)) return;
        auto change = theme_watch.poll(now, mstya::read_theme_bundle(path, atlas_path, MSTYA_MAX_THEME_BYTES, MSTYA_MAX_PNG_BYTES));
        if (!change) return;
        using Kind = mstya::ThemeFile::Kind;
        if (change->kind != Kind::content) {
            const char* reason = change->kind == Kind::missing ? "absent" :
                change->kind == Kind::oversized ? "oversized" : "unreadable";
            SKSE::log::info("Theme {}; keeping current appearance", reason);
            return;
        }
        std::uint32_t line = 0;
        const auto rc = mstya_set_theme_bundle(MSTYA_ABI_VERSION,
            reinterpret_cast<const std::uint8_t*>(change->bytes.data()),
            static_cast<std::uint32_t>(change->bytes.size()),
            reinterpret_cast<const std::uint8_t*>(change->atlas_bytes.data()),
            static_cast<std::uint32_t>(change->atlas_bytes.size()), &line);
        if (rc == MSTYA_OK) SKSE::log::info("Theme applied: {} (live reload)", path);
        else SKSE::log::warn("Theme/PNG rejected status={} line={}; keeping current appearance", rc, line);
    } catch (const std::exception& e) {
        SKSE::log::warn("Theme reload exception: {}; keeping current appearance", e.what());
    } catch (...) {
        SKSE::log::warn("Theme reload exception; keeping current appearance");
    }
}
std::uint64_t clock_ms() noexcept {
    return static_cast<std::uint64_t>(std::chrono::duration_cast<std::chrono::milliseconds>(
        std::chrono::steady_clock::now().time_since_epoch()).count());
}
std::uint32_t draw_visible() noexcept { return freshness.visible(clock_ms()) ? 1u : 0u; }
// Compile against the pinned headers, not hardcoded RendererData offsets.
// This helper is called only from the game-task capture path.
template<class R> void* game_swapchain() {
    if constexpr (requires { R::GetRendererData()->renderWindows[0].swapChain; }) {
        auto* data = R::GetRendererData();
        return data ? reinterpret_cast<void*>(data->renderWindows[0].swapChain) : nullptr;
    } else if constexpr (requires { R::GetRendererData().renderWindows[0].swapChain; }) {
        return reinterpret_cast<void*>(R::GetRendererData().renderWindows[0].swapChain);
    } else if constexpr (requires { R::GetSingleton()->GetRuntimeData().renderWindows[0].swapChain; }) {
        auto* r = R::GetSingleton();
        return r ? reinterpret_cast<void*>(r->GetRuntimeData().renderWindows[0].swapChain) : nullptr;
    } else if constexpr (requires { R::GetSingleton()->data.renderWindows[0].swapChain; }) {
        auto* r = R::GetSingleton();
        return r ? reinterpret_cast<void*>(r->data.renderWindows[0].swapChain) : nullptr;
    } else if constexpr (requires { R::GetCurrentRenderWindow()->swapChain; }) {
        auto* window = R::GetCurrentRenderWindow();
        return window ? reinterpret_cast<void*>(window->swapChain) : nullptr;
    } else {
        // Fail closed on an unfamiliar CommonLib API.
        return nullptr;
    }
}
void request_capture(bool nonblocking = false);
void capture_task();
void install_menu_sink();
// Render thread queues work; all RE reads stay in capture_task.
void present_tick() noexcept {
    try { if (freshness.due(clock_ms())) request_capture(true); }
    catch (...) { freshness.hide(); }
}
void observe_renderer() {
    if (!experimental_present) return;
    const int status = mstya::present::observe(game_swapchain<RE::BSGraphics::Renderer>(), present_tick, draw_visible);
    static int logged = -1;
    if (status != logged) {
        logged = status;
        SKSE::log::info("Present installation status={} (0 waiting, 1 installed, 2 disabled, 3 changed chain)", status);
    }
}

// Read-only game access. Called only by SKSE's game-task queue, never by
// a background worker, DX11 callback or the SKSE load notification itself.
std::optional<MstyaSnapshot> read_player()
{
    auto* player = RE::PlayerCharacter::GetSingleton();
    if (!player || !player->GetParentCell()) return std::nullopt;
    auto* owner = player->AsActorValueOwner();
    if (!owner) return std::nullopt;
    MstyaSnapshot s{};
    const auto read = [&](RE::ActorValue av, float& value, float& max) {
        value = owner->GetActorValue(av);
        max = player->GetActorValueMax(av);
    };
    read(RE::ActorValue::kHealth, s.health, s.health_max);
    read(RE::ActorValue::kMagicka, s.magicka, s.magicka_max);
    read(RE::ActorValue::kStamina, s.stamina, s.stamina_max);
    if (!player->IsDead()) s.flags |= MSTYA_ALIVE;
    if (player->IsInCombat()) s.flags |= MSTYA_IN_COMBAT;
    if (player->IsSneaking()) s.flags |= MSTYA_SNEAKING;
    return s;
}

std::uint32_t transition_locked(std::uint32_t event, const char* reason)
{
    freshness.hide();
    const auto rc = session.transition(event);
    SKSE::log::info("lifecycle {} event={} generation={} status={}", reason, event, session.generation(), rc);
    return rc;
}
void transition(std::uint32_t event, const char* reason)
{
    std::scoped_lock lock(gate);
    transition_locked(event, reason);
}

class MenuSink final : public RE::BSTEventSink<RE::MenuOpenCloseEvent> {
public:
    RE::BSEventNotifyControl ProcessEvent(const RE::MenuOpenCloseEvent* ev,
        RE::BSTEventSource<RE::MenuOpenCloseEvent>*) override
    {
        if (!ev) return RE::BSEventNotifyControl::kContinue;
        try {
            const std::string_view name = ev->menuName;
            if (ev->opening && name != "HUD Menu") freshness.hide();
            if (ev->opening && name == "Main Menu") {
                transition(MSTYA_MAIN_MENU, "MainMenu opened");
            } else {
                request_capture();
            }
        } catch (const std::exception& e) {
            SKSE::log::error("menu callback: {}", e.what());
        } catch (...) {
            SKSE::log::error("menu callback: unknown C++ exception");
        }
        return RE::BSEventNotifyControl::kContinue;
    }
};

// Process-lifetime plugin, no live unload. Only accessed from game tasks.
void install_menu_sink()
{
    static MenuSink sink;
    static bool installed = false;
    if (installed) return;
    if (auto* ui = RE::UI::GetSingleton()) {
        ui->AddEventSink(&sink);
        installed = true;
        SKSE::log::info("menu sink installed");
    }
}

void capture_task()
{
    std::optional<Session::Ticket> ticket;
    {
        std::scoped_lock lock(gate);
        ticket = session.take();
    }
    if (!ticket) return;
    try {
        poll_theme(clock_ms());
        install_menu_sink();
        auto* ui = RE::UI::GetSingleton();
        // A successful load notification is not sufficient proof of readiness.
        if (!ui || ui->IsMenuOpen("Main Menu") || ui->IsMenuOpen("Loading Menu") ||
            ui->IsMenuOpen("RaceSex Menu") || !ui->IsMenuOpen("HUD Menu") || ui->GameIsPaused() ||
            ui->IsMenuOpen("Console") || ui->IsMenuOpen("InventoryMenu") || ui->IsMenuOpen("MagicMenu") ||
            ui->IsMenuOpen("MapMenu") || ui->IsMenuOpen("Journal Menu") || ui->IsMenuOpen("ContainerMenu") ||
            ui->IsMenuOpen("BarterMenu") || ui->IsMenuOpen("Crafting Menu") || ui->IsMenuOpen("TweenMenu")) {
            freshness.hide();
            return; // A later menu event can request another capture.
        }
        {
            std::scoped_lock lock(gate);
            if (!session.current(*ticket)) return;
        }
        // No engine calls while holding our mutex. This is only a generation
        // guard, not a proof of engine lifetime if Skyrim changes threading.
        const auto snapshot = read_player();
        observe_renderer();
        if (snapshot && mstya::anatomy::enabled) {
            auto report = mstya::anatomy::poll(clock_ms(), ticket->generation, snapshot->flags);
            if (report) {
                bool current = false;
                { std::scoped_lock lock(gate); current = session.current(*ticket); }
                if (current) SKSE::log::info("{}", *report);
            }
        }
        std::scoped_lock lock(gate);
        if (!session.current(*ticket)) return; // never retag already-read data
        if (!snapshot) {
            freshness.hide(); // transient; keep session ready for later capture
            return;
        }
        const auto rc = session.publish(*ticket, *snapshot);
        if (rc != MSTYA_OK) {
            freshness.hide();
            SKSE::log::error("publish rejected status={} generation={}", rc, session.generation());
            return;
        }
        const auto now = clock_ms();
        if (snapshot->flags & MSTYA_ALIVE) freshness.publish(now);
        else freshness.hide();
        // Avoid per-frame logging and unnecessary duplicate frame construction.
        const auto last = last_log.load();
        if (last && now >= last && now - last < 5000) return;
        last_log.store(now);
        MstyaFrame f{};
        const auto frame_rc = mstya_get_frame(MSTYA_ABI_VERSION, 1920, 1080, &f, sizeof(f));
        SKSE::log::info("snapshot gen={} HP={:.2f}/{:.2f} MP={:.2f}/{:.2f} ST={:.2f}/{:.2f} flags={} frame_status={} quads={} rev={}",
            ticket->generation, snapshot->health, snapshot->health_max, snapshot->magicka, snapshot->magicka_max,
            snapshot->stamina, snapshot->stamina_max, snapshot->flags, frame_rc, f.count, f.revision);
        const auto stats = mstya::present::stats();
        SKSE::log::info("Present QA presents={} draws={} skips={} errors={} last_error={} hresult=0x{:08X} thread={} switches={} overlaps={}",
            stats.presents, stats.draws, stats.skips, stats.errors, stats.last_error, static_cast<std::uint32_t>(stats.render_hresult), stats.thread_id, stats.thread_switches, stats.overlaps);
    } catch (const std::exception& e) {
        SKSE::log::error("capture exception: {}", e.what());
        std::scoped_lock lock(gate);
        if (session.current(*ticket)) transition_locked(MSTYA_SUSPEND, "capture exception");
    } catch (...) {
        SKSE::log::error("capture unknown C++ exception");
        std::scoped_lock lock(gate);
        if (session.current(*ticket)) transition_locked(MSTYA_SUSPEND, "capture exception");
    }
}

void request_capture(bool nonblocking)
{
    const auto* tasks = SKSE::GetTaskInterface();
    if (!tasks) return;
    {
        std::unique_lock lock(gate, std::defer_lock);
        if (nonblocking) { if (!lock.try_lock()) return; }
        else lock.lock();
        if (!session.request()) return;
    }
    try {
        tasks->AddTask(capture_task);
    } catch (...) {
        std::scoped_lock lock(gate);
        session.enqueue_failed();
        transition_locked(MSTYA_SUSPEND, "task enqueue failed");
    }
}

void on_message(Message::Message* msg)
{
    if (!msg) return;
    try {
        switch (msg->type) {
        case Message::kDataLoaded:
            SKSE::log::info("DataLoaded; engine sampling not armed");
            break;
        case Message::kInputLoaded:
            if (const auto* tasks = SKSE::GetTaskInterface()) {
                tasks->AddTask([] {
                    try { install_menu_sink(); }
                    catch (...) { SKSE::log::error("menu registration failed"); }
                });
            }
            break;
        case Message::kPreLoadGame:
            transition(MSTYA_BEGIN_LOAD, "PreLoadGame");
            break;
        case Message::kPostLoadGame: {
            // SKSE dispatches (void*)result, length=1. Do NOT dereference data.
            const auto payload = reinterpret_cast<std::uintptr_t>(msg->data);
            const bool success = msg->dataLen == 1 && payload == 1;
            if (msg->dataLen != 1 || payload > 1)
                SKSE::log::warn("unexpected PostLoadGame payload; treating as failure");
            transition(success ? MSTYA_LOAD_SUCCEEDED : MSTYA_LOAD_FAILED, "PostLoadGame");
            if (success) request_capture();
            break;
        }
        case Message::kNewGame:
            transition(MSTYA_NEW_GAME, "NewGame");
            request_capture();
            break;
        case Message::kSaveGame:
            request_capture();
            break;
        default: break;
        }
    } catch (const std::exception& e) {
        SKSE::log::error("SKSE message exception: {}", e.what());
    } catch (...) {
        SKSE::log::error("SKSE message unknown C++ exception");
    }
}
} // namespace

SKSEPluginLoad(const SKSE::LoadInterface* skse)
{
    if (!skse || skse->IsEditor() || skse->RuntimeVersion() != SKSE::RUNTIME_SSE_1_7_104)
        return false;
    SKSE::Init(skse, {.log = true, .logLevel = REX::ELogLevel::Debug, .logName = "MSTYAUI"});
    SKSE::log::info("MSTYA UI 0.0.5-alpha.3 Nordic Soul / Artisan");
    if (mstya_abi_version() != MSTYA_ABI_VERSION) {
        SKSE::log::error("Rust ABI mismatch");
        return false;
    }
    poll_theme(clock_ms());
    std::error_code ec;
    experimental_present = std::filesystem::is_regular_file("Data/SKSE/Plugins/MSTYAUI.enable-present", ec);
    SKSE::log::info("Experimental Present hook: {} (file flag; restart to change)", experimental_present ? "ON" : "OFF");
    mstya::anatomy::configure();
    const auto* messages = SKSE::GetMessagingInterface();
    if (!messages || !SKSE::GetTaskInterface() || !messages->RegisterListener(on_message)) {
        SKSE::log::error("required SKSE interfaces unavailable");
        return false;
    }
    SKSE::log::info("Rust ABI {} verified; SKSE listener registered", mstya_abi_version());
    return true;
}

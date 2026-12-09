#include "RE/Skyrim.h"
#include "SKSE/SKSE.h"
#include "session.hpp"
#include <mutex>
#include <optional>
#include <string_view>
#include <exception>

namespace {
using Message = SKSE::MessagingInterface;
using mstya::Session;
std::mutex gate;
Session session;
void request_capture();
void capture_task();
void install_menu_sink();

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
            if (ev->opening && name == "Main Menu") {
                transition(MSTYA_MAIN_MENU, "MainMenu opened");
            } else if (!ev->opening || name == "HUD Menu") {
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
        install_menu_sink();
        auto* ui = RE::UI::GetSingleton();
        // A successful load notification is not sufficient proof of readiness.
        if (!ui || ui->IsMenuOpen("Main Menu") || ui->IsMenuOpen("Loading Menu") ||
            ui->IsMenuOpen("RaceSex Menu") || !ui->IsMenuOpen("HUD Menu") || ui->GameIsPaused()) {
            SKSE::log::debug("capture postponed: game/UI not ready");
            return; // A later menu event can request another capture.
        }
        {
            std::scoped_lock lock(gate);
            if (!session.current(*ticket)) return;
        }
        // No engine calls while holding our mutex. This is only a generation
        // guard, not a proof of engine lifetime if Skyrim changes threading.
        const auto snapshot = read_player();
        std::scoped_lock lock(gate);
        if (!session.current(*ticket)) return; // never retag already-read data
        if (!snapshot) {
            transition_locked(MSTYA_SUSPEND, "player/owner/cell unavailable");
            return;
        }
        const auto rc = session.publish(*ticket, *snapshot);
        if (rc != MSTYA_OK) {
            SKSE::log::error("publish rejected status={} generation={}", rc, session.generation());
            return;
        }
        MstyaFrame f{};
        const auto frame_rc = mstya_get_frame(MSTYA_ABI_VERSION, 1920, 1080, &f, sizeof(f));
        SKSE::log::info("snapshot gen={} HP={:.2f}/{:.2f} MP={:.2f}/{:.2f} ST={:.2f}/{:.2f} flags={} frame_status={} quads={} rev={}",
            ticket->generation, snapshot->health, snapshot->health_max, snapshot->magicka, snapshot->magicka_max,
            snapshot->stamina, snapshot->stamina_max, snapshot->flags, frame_rc, f.count, f.revision);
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

void request_capture()
{
    const auto* tasks = SKSE::GetTaskInterface();
    if (!tasks) return;
    {
        std::scoped_lock lock(gate);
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
    SKSE::Init(skse, {.log = true, .logLevel = spdlog::level::debug, .logName = "MSTYAUI"});
    SKSE::log::info("MSTYA UI 0.0.4-alpha.2; diagnostic bridge, no hooks, no renderer");
    if (mstya_abi_version() != MSTYA_ABI_VERSION) {
        SKSE::log::error("Rust ABI mismatch");
        return false;
    }
    const auto* messages = SKSE::GetMessagingInterface();
    if (!messages || !SKSE::GetTaskInterface() || !messages->RegisterListener(on_message)) {
        SKSE::log::error("required SKSE interfaces unavailable");
        return false;
    }
    SKSE::log::info("Rust ABI {} verified; SKSE listener registered", mstya_abi_version());
    return true;
}

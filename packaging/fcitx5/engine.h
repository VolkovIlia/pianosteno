#ifndef PIANOSTENO_FCITX5_ENGINE_H
#define PIANOSTENO_FCITX5_ENGINE_H

// Shared engine declaration and small helpers for the Fcitx adapter. All
// InputContext calls run on the Fcitx event-loop thread.

#include "ipc.h"

#include <fcitx/addonfactory.h>
#include <fcitx/addoninstance.h>
#include <fcitx/addonmanager.h>
#include <fcitx/event.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/inputmethodentry.h>
#include <fcitx/inputpanel.h>
#include <fcitx/instance.h>
#include <fcitx/text.h>
#include <fcitx-utils/capabilityflags.h>
#include <fcitx-utils/event.h>
#include <fcitx-utils/handlertable.h>
#include <fcitx-utils/key.h>
#include <fcitx-utils/keysym.h>
#include <fcitx-utils/log.h>
#include <fcitx-utils/macros.h>

#include <cerrno>
#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <ctime>
#include <memory>
#include <random>
#include <set>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <unistd.h>
#include <utility>

namespace pianosteno_adapter {

using fcitx::CapabilityFlag;
using fcitx::InputContext;
using fcitx::InputContextEvent;
using fcitx::InputMethodEngineV2;
using fcitx::InputMethodEntry;
using fcitx::KeyEvent;

constexpr const char *kStatusSubmitted = "submitted_to_client";
constexpr const char *kStatusRejected = "rejected_before_submit";
constexpr const char *kStatusUnknown = "unknown_delivery";

struct ContextState {
    InputContext *ic = nullptr;
    uint64_t id = 0;
    uint64_t epoch = 0;
    bool active = false;
    bool editable = false;
    bool secure = false;
    bool preeditCapable = false;
    bool armed = false;
    std::string program;
    std::string preeditShown;
    std::set<std::string> heldKeys;
};

inline uint64_t nowMicros() {
    timespec ts{};
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return static_cast<uint64_t>(ts.tv_sec) * 1'000'000ULL +
           static_cast<uint64_t>(ts.tv_nsec) / 1'000ULL;
}

inline uint64_t makeNonce() {
    std::random_device random;
    uint64_t value = static_cast<uint64_t>(random()) << 32;
    value ^= static_cast<uint64_t>(random());
    timespec ts{};
    clock_gettime(CLOCK_REALTIME, &ts);
    value ^= static_cast<uint64_t>(ts.tv_sec);
    value ^= static_cast<uint64_t>(ts.tv_nsec) << 20;
    value ^= static_cast<uint64_t>(::getpid()) << 32;
    return value == 0 ? 1 : value;
}

inline std::string defaultSocketPath() {
    if (const char *overridePath = std::getenv("PIANOSTENO_IME_SOCKET")) {
        if (*overridePath != '\0') {
            return overridePath;
        }
    }
    const char *runtime = std::getenv("XDG_RUNTIME_DIR");
    std::string dir;
    if (runtime != nullptr && *runtime != '\0') {
        dir = runtime;
    } else {
        dir = "/run/user/" + std::to_string(::getuid());
    }
    return dir + "/pianosteno/ime.sock";
}

// Physical keysym -> protocol key name. The names are the physical characters
// consumed by QwertyKey::from_char in crates/midi_io; modifiers and Caps Lock
// do not change the physical piano mapping, so shifted forms are included.
struct KeyName {
    uint32_t sym;
    const char *name;
};

constexpr KeyName KEY_NAMES[] = {
    {FcitxKey_z, "z"},           {FcitxKey_Z, "z"},
    {FcitxKey_s, "s"},           {FcitxKey_S, "s"},
    {FcitxKey_x, "x"},           {FcitxKey_X, "x"},
    {FcitxKey_d, "d"},           {FcitxKey_D, "d"},
    {FcitxKey_c, "c"},           {FcitxKey_C, "c"},
    {FcitxKey_v, "v"},           {FcitxKey_V, "v"},
    {FcitxKey_g, "g"},           {FcitxKey_G, "g"},
    {FcitxKey_b, "b"},           {FcitxKey_B, "b"},
    {FcitxKey_h, "h"},           {FcitxKey_H, "h"},
    {FcitxKey_n, "n"},           {FcitxKey_N, "n"},
    {FcitxKey_j, "j"},           {FcitxKey_J, "j"},
    {FcitxKey_m, "m"},           {FcitxKey_M, "m"},
    {FcitxKey_q, "q"},           {FcitxKey_Q, "q"},
    {FcitxKey_2, "2"},           {FcitxKey_at, "2"},
    {FcitxKey_w, "w"},           {FcitxKey_W, "w"},
    {FcitxKey_3, "3"},           {FcitxKey_numbersign, "3"},
    {FcitxKey_e, "e"},           {FcitxKey_E, "e"},
    {FcitxKey_r, "r"},           {FcitxKey_R, "r"},
    {FcitxKey_5, "5"},           {FcitxKey_percent, "5"},
    {FcitxKey_t, "t"},           {FcitxKey_T, "t"},
    {FcitxKey_6, "6"},           {FcitxKey_asciicircum, "6"},
    {FcitxKey_y, "y"},           {FcitxKey_Y, "y"},
    {FcitxKey_7, "7"},           {FcitxKey_ampersand, "7"},
    {FcitxKey_u, "u"},           {FcitxKey_U, "u"},
    {FcitxKey_bracketleft, "["}, {FcitxKey_braceleft, "["},
    {FcitxKey_bracketright, "]"}, {FcitxKey_braceright, "]"},
    {FcitxKey_space, " "},
};

inline const char *protocolKeyName(uint32_t sym) {
    for (const KeyName &entry : KEY_NAMES) {
        if (entry.sym == sym) {
            return entry.name;
        }
    }
    return nullptr;
}

class PianoStenoEngine : public InputMethodEngineV2, public pianosteno::IpcDelegate {
public:
    explicit PianoStenoEngine(fcitx::Instance *instance);
    ~PianoStenoEngine() override;

    void keyEvent(const InputMethodEntry &entry, KeyEvent &keyEvent) override;
    void activate(const InputMethodEntry &entry,
                  InputContextEvent &event) override;
    void deactivate(const InputMethodEntry &entry,
                    InputContextEvent &event) override;
    void reset(const InputMethodEntry &entry,
               InputContextEvent &event) override;

    void onIpcMessage(const pianosteno::Incoming &message) override;
    void onIpcDisconnected(const std::string &reason) override;

private:
    bool ensureConnected();
    bool canSendKeys(ContextState *ctx);
    void handleEscape(ContextState *ctx, KeyEvent &keyEvent);
    void forwardKey(ContextState *ctx, KeyEvent &keyEvent, uint32_t sym);
    void sendContext(ContextState *ctx, bool active);
    void deactivateContext(ContextState *ctx);
    void handleHelloAck(const pianosteno::Incoming &message);
    void handleContextAck(const pianosteno::Incoming &message);
    void handleCommit(const pianosteno::Incoming &message);
    void handleStatus(const pianosteno::Incoming &message);
    void handleReject(const pianosteno::Incoming &message);
    void sendAck(uint64_t commitId, uint64_t focusEpoch, const char *status);
    void setClientPreedit(ContextState *ctx, const std::string &text);
    void clearPreedit(ContextState *ctx);
    ContextState *validateCommit(const pianosteno::Incoming &message,
                                 std::string &reason);
    void forgetContext(InputContext *ic);
    void handleFocusOut(InputContext *ic);
    void handleCapabilityChange(InputContext *ic);

    fcitx::Instance *instance_;
    uint64_t adapterNonce_;
    std::string socketPath_;
    pianosteno::IpcClient ipc_;

    uint64_t serviceNonce_ = 0;
    uint64_t nextContextId_ = 1;
    uint64_t nextFocusEpoch_ = 1;
    bool helloAcked_ = false;
    bool serviceReady_ = false;
    std::string lastConnectError_;

    std::unordered_map<InputContext *, ContextState> contexts_;
    ContextState *activeCtx_ = nullptr;
    std::unordered_map<uint64_t, std::string> committedAcks_;

    using WatchHandle = fcitx::HandlerTableEntry<fcitx::EventHandler>;
    std::unique_ptr<WatchHandle> focusWatch_;
    std::unique_ptr<WatchHandle> capabilityWatch_;
    std::unique_ptr<WatchHandle> destroyWatch_;
};


} // namespace pianosteno_adapter

#endif // PIANOSTENO_FCITX5_ENGINE_H

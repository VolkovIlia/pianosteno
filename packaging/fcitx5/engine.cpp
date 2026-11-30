// Engine lifecycle: activation, context identity and arm/disarm transitions.

#include "engine.h"

namespace pianosteno_adapter {

PianoStenoEngine::PianoStenoEngine(fcitx::Instance *instance)
    : instance_(instance), adapterNonce_(makeNonce()),
      socketPath_(defaultSocketPath()),
      ipc_(&instance->eventLoop(), socketPath_, adapterNonce_, this) {
    focusWatch_ = instance_->watchEvent(
        fcitx::EventType::InputContextFocusOut,
        fcitx::EventWatcherPhase::PreInputMethod, [this](fcitx::Event &event) {
            auto &icEvent = static_cast<InputContextEvent &>(event);
            handleFocusOut(icEvent.inputContext());
        });
    capabilityWatch_ = instance_->watchEvent(
        fcitx::EventType::InputContextCapabilityChanged,
        fcitx::EventWatcherPhase::PreInputMethod, [this](fcitx::Event &event) {
            auto &icEvent = static_cast<InputContextEvent &>(event);
            handleCapabilityChange(icEvent.inputContext());
        });
    destroyWatch_ = instance_->watchEvent(
        fcitx::EventType::InputContextDestroyed,
        fcitx::EventWatcherPhase::PreInputMethod, [this](fcitx::Event &event) {
            auto &icEvent = static_cast<InputContextEvent &>(event);
            forgetContext(icEvent.inputContext());
        });
}

PianoStenoEngine::~PianoStenoEngine() { ipc_.disconnect(); }

bool PianoStenoEngine::ensureConnected() {
    if (ipc_.connected()) {
        return true;
    }
    std::string error;
    if (!ipc_.connect(&error)) {
        if (error != lastConnectError_) {
            lastConnectError_ = error;
            FCITX_WARN() << "pianosteno: ime service unavailable: " << error;
        }
        return false;
    }
    lastConnectError_.clear();
    serviceNonce_ = 0;
    helloAcked_ = false;
    serviceReady_ = false;
    ipc_.send(pianosteno::makeHello(adapterNonce_,
                                    static_cast<uint32_t>(::getpid())));
    return true;
}

void PianoStenoEngine::sendContext(ContextState *ctx, bool active) {
    if (!ctx || !ctx->ic || !ipc_.connected()) {
        return;
    }
    if (!ipc_.send(pianosteno::makeContext(
            adapterNonce_, ctx->id, ctx->epoch, active, ctx->editable,
            ctx->secure, ctx->preeditCapable, ctx->program))) {
        FCITX_WARN() << "pianosteno: failed to queue context id=" << ctx->id
                     << " epoch=" << ctx->epoch;
    }
}

void PianoStenoEngine::activate(const InputMethodEntry &entry,
                                InputContextEvent &event) {
    FCITX_UNUSED(entry);
    InputContext *ic = event.inputContext();
    if (!ic) {
        return;
    }
    if (activeCtx_ != nullptr && activeCtx_->ic != ic) {
        deactivateContext(activeCtx_);
    }

    ContextState &ctx = contexts_[ic];
    ctx.ic = ic;
    if (ctx.id == 0) {
        ctx.id = nextContextId_++;
    }
    ctx.active = true;
    ctx.armed = false;
    ctx.heldKeys.clear();
    const auto caps = ic->capabilityFlags();
    ctx.secure = caps.testAny(CapabilityFlag::PasswordOrSensitive);
    ctx.editable =
        !ctx.secure && !caps.test(CapabilityFlag::Disable);
    ctx.preeditCapable = caps.test(CapabilityFlag::Preedit);
    ctx.program = ic->program();
    ctx.epoch = nextFocusEpoch_++;
    clearPreedit(&ctx);
    activeCtx_ = &ctx;

    if (ensureConnected()) {
        sendContext(&ctx, true);
        ipc_.send(pianosteno::makeArm(adapterNonce_, ctx.epoch));
    }
    FCITX_INFO() << "pianosteno: activate context=" << ctx.id
                 << " epoch=" << ctx.epoch << " secure=" << ctx.secure
                 << " editable=" << ctx.editable;
}

void PianoStenoEngine::deactivateContext(ContextState *ctx) {
    if (!ctx || !ctx->active) {
        return;
    }
    ctx->active = false;
    ctx->armed = false;
    ctx->heldKeys.clear();
    clearPreedit(ctx);
    ctx->epoch = nextFocusEpoch_++;
    if (ipc_.connected()) {
        sendContext(ctx, false);
        ipc_.send(pianosteno::makeDisarm(adapterNonce_, ctx->epoch));
    }
    if (activeCtx_ == ctx) {
        activeCtx_ = nullptr;
    }
    FCITX_INFO() << "pianosteno: deactivate context=" << ctx->id
                 << " epoch=" << ctx->epoch;
}

void PianoStenoEngine::deactivate(const InputMethodEntry &entry,
                                  InputContextEvent &event) {
    FCITX_UNUSED(entry);
    InputContext *ic = event.inputContext();
    if (!ic) {
        return;
    }
    auto it = contexts_.find(ic);
    if (it != contexts_.end()) {
        deactivateContext(&it->second);
    }
}

void PianoStenoEngine::reset(const InputMethodEntry &entry,
                             InputContextEvent &event) {
    FCITX_UNUSED(entry);
    InputContext *ic = event.inputContext();
    if (!ic) {
        return;
    }
    auto it = contexts_.find(ic);
    if (it == contexts_.end()) {
        return;
    }
    ContextState *ctx = &it->second;
    ctx->armed = false;
    ctx->heldKeys.clear();
    clearPreedit(ctx);
    ctx->epoch = nextFocusEpoch_++;
    if (ipc_.connected()) {
        sendContext(ctx, ctx->active);
        ipc_.send(pianosteno::makeDisarm(adapterNonce_, ctx->epoch));
    }
    FCITX_INFO() << "pianosteno: reset context=" << ctx->id
                 << " epoch=" << ctx->epoch;
}

void PianoStenoEngine::handleFocusOut(InputContext *ic) {
    if (!ic) {
        return;
    }
    auto it = contexts_.find(ic);
    if (it != contexts_.end()) {
        deactivateContext(&it->second);
    }
}

void PianoStenoEngine::handleCapabilityChange(InputContext *ic) {
    if (!ic) {
        return;
    }
    auto it = contexts_.find(ic);
    if (it == contexts_.end()) {
        return;
    }
    ContextState *ctx = &it->second;
    const auto caps = ic->capabilityFlags();
    const bool secure = caps.testAny(CapabilityFlag::PasswordOrSensitive);
    const bool editable = !secure && !caps.test(CapabilityFlag::Disable);
    const bool preeditCapable = caps.test(CapabilityFlag::Preedit);
    const bool securityChanged =
        secure != ctx->secure || editable != ctx->editable;
    ctx->secure = secure;
    ctx->editable = editable;
    ctx->preeditCapable = preeditCapable;
    if (!preeditCapable) {
        ctx->preeditShown.clear();
    }
    if (!securityChanged || !ctx->active) {
        return;
    }
    ctx->armed = false;
    ctx->heldKeys.clear();
    clearPreedit(ctx);
    ctx->epoch = nextFocusEpoch_++;
    if (ipc_.connected()) {
        sendContext(ctx, true);
        ipc_.send(pianosteno::makeDisarm(adapterNonce_, ctx->epoch));
    }
    FCITX_INFO() << "pianosteno: capability change context=" << ctx->id
                 << " epoch=" << ctx->epoch << " secure=" << ctx->secure
                 << " editable=" << ctx->editable;
}

void PianoStenoEngine::forgetContext(InputContext *ic) {
    if (!ic) {
        return;
    }
    auto it = contexts_.find(ic);
    if (it == contexts_.end()) {
        return;
    }
    if (it->second.active && ipc_.connected()) {
        ipc_.send(
            pianosteno::makeDisarm(adapterNonce_, it->second.epoch));
    }
    if (activeCtx_ == &it->second) {
        activeCtx_ = nullptr;
    }
    contexts_.erase(it);
}

bool PianoStenoEngine::canSendKeys(ContextState *ctx) {
    if (!ctx || !ctx->active || !ctx->armed || !ctx->ic ||
        !ipc_.connected()) {
        return false;
    }
    if (!ctx->ic->hasFocus()) {
        return false;
    }
    const auto caps = ctx->ic->capabilityFlags();
    if (caps.testAny(CapabilityFlag::PasswordOrSensitive) ||
        caps.test(CapabilityFlag::Disable)) {
        return false;
    }
    return true;
}

}

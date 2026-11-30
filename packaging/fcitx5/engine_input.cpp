// Engine input and delivery: keys, preedit, commits, acks and status.

#include "engine.h"

namespace pianosteno_adapter {

void PianoStenoEngine::keyEvent(const InputMethodEntry &entry,
                                KeyEvent &keyEvent) {
    FCITX_UNUSED(entry);
    InputContext *ic = keyEvent.inputContext();
    if (!ic) {
        return;
    }
    auto it = contexts_.find(ic);
    if (it == contexts_.end()) {
        return;
    }
    ContextState *ctx = &it->second;
    if (!ctx->armed) {
        return;
    }
    if (!canSendKeys(ctx)) {
        ctx->armed = false;
        clearPreedit(ctx);
        return;
    }

    const uint32_t sym = keyEvent.rawKey().sym();
    if (sym == FcitxKey_Escape) {
        handleEscape(ctx, keyEvent);
        return;
    }
    forwardKey(ctx, keyEvent, sym);
}

void PianoStenoEngine::handleEscape(ContextState *ctx, KeyEvent &keyEvent) {
    const bool queued =
        ipc_.send(pianosteno::makeDisarm(adapterNonce_, ctx->epoch));
    ctx->armed = false;
    ctx->heldKeys.clear();
    clearPreedit(ctx);
    if (queued) {
        keyEvent.filterAndAccept();
    }
}

void PianoStenoEngine::forwardKey(ContextState *ctx, KeyEvent &keyEvent,
                                  uint32_t sym) {
    const char *name = protocolKeyName(sym);
    if (name == nullptr) {
        return;
    }
    const bool release = keyEvent.isRelease();
    bool repeat =
        keyEvent.key().states().test(fcitx::KeyState::Repeat) ||
        keyEvent.rawKey().states().test(fcitx::KeyState::Repeat);
    if (release) {
        ctx->heldKeys.erase(name);
    } else if (!ctx->heldKeys.insert(name).second) {
        repeat = true;
    }
    const bool queued = ipc_.send(pianosteno::makeKey(
        adapterNonce_, ctx->epoch, name, !release, repeat, nowMicros()));
    if (!queued) {
        ctx->armed = false;
        clearPreedit(ctx);
        FCITX_WARN() << "pianosteno: key forwarding failed; local disarm"
                     << " epoch=" << ctx->epoch;
        return;
    }
    keyEvent.filterAndAccept();
}

void PianoStenoEngine::setClientPreedit(ContextState *ctx,
                                        const std::string &text) {
    if (!ctx || !ctx->ic || !ctx->preeditCapable) {
        return;
    }
    if (ctx->preeditShown == text) {
        return;
    }
    try {
        fcitx::Text preedit;
        if (!text.empty()) {
            preedit.append(text);
        }
        ctx->ic->inputPanel().setClientPreedit(preedit);
        ctx->ic->updatePreedit();
        ctx->preeditShown = text;
    } catch (...) {
        FCITX_WARN() << "pianosteno: preedit update failed context="
                     << ctx->id;
    }
}

void PianoStenoEngine::clearPreedit(ContextState *ctx) {
    if (!ctx || ctx->preeditShown.empty()) {
        return;
    }
    setClientPreedit(ctx, std::string());
}

void PianoStenoEngine::sendAck(uint64_t commitId, uint64_t focusEpoch,
                               const char *status) {
    if (!ipc_.connected()) {
        return;
    }
    ipc_.send(
        pianosteno::makeAck(adapterNonce_, focusEpoch, commitId, status));
}

ContextState *PianoStenoEngine::validateCommit(
    const pianosteno::Incoming &message, std::string &reason) {
    if (!ipc_.connected() || !helloAcked_ || !serviceReady_) {
        reason = "service_not_ready";
        return nullptr;
    }
    if (message.nonce != adapterNonce_) {
        reason = "adapter_nonce_mismatch";
        return nullptr;
    }
    ContextState *ctx = activeCtx_;
    if (ctx == nullptr || !ctx->active || ctx->ic == nullptr) {
        reason = "no_focused_context";
        return nullptr;
    }
    if (ctx->epoch != message.focusEpoch) {
        reason = "stale_focus_epoch";
        return nullptr;
    }
    if (instance_->mostRecentInputContext() != ctx->ic) {
        reason = "context_identity_mismatch";
        return nullptr;
    }
    if (!ctx->ic->hasFocus()) {
        reason = "context_not_focused";
        return nullptr;
    }
    const auto caps = ctx->ic->capabilityFlags();
    if (caps.testAny(CapabilityFlag::PasswordOrSensitive) || ctx->secure) {
        reason = "secure_context";
        return nullptr;
    }
    if (caps.test(CapabilityFlag::Disable) || !ctx->editable) {
        reason = "context_not_editable";
        return nullptr;
    }
    return ctx;
}

void PianoStenoEngine::handleCommit(const pianosteno::Incoming &message) {
    if (!message.hasCommitId) {
        return;
    }
    auto known = committedAcks_.find(message.commitId);
    if (known != committedAcks_.end()) {
        sendAck(message.commitId, message.focusEpoch, known->second.c_str());
        FCITX_INFO() << "pianosteno: duplicate commit id="
                     << message.commitId << " status=" << known->second;
        return;
    }

    std::string reason;
    ContextState *ctx = validateCommit(message, reason);
    if (ctx == nullptr) {
        committedAcks_[message.commitId] = kStatusRejected;
        sendAck(message.commitId, message.focusEpoch, kStatusRejected);
        FCITX_WARN() << "pianosteno: commit rejected id=" << message.commitId
                     << " epoch=" << message.focusEpoch
                     << " reason=" << reason;
        return;
    }

    bool submitted = false;
    try {
        ctx->ic->commitString(message.text);
        submitted = true;
    } catch (...) {
        submitted = false;
    }

    const char *status = submitted ? kStatusSubmitted : kStatusUnknown;
    committedAcks_[message.commitId] = status;
    sendAck(message.commitId, message.focusEpoch, status);
    FCITX_INFO() << "pianosteno: commit id=" << message.commitId
                 << " epoch=" << message.focusEpoch << " status=" << status
                 << " kind=" << message.tokenKind;
}

void PianoStenoEngine::handleStatus(const pianosteno::Incoming &message) {
    ContextState *ctx = activeCtx_;
    if (ctx == nullptr || ctx->epoch != message.focusEpoch) {
        return;
    }
    ctx->armed = message.armed && serviceReady_ && ctx->active;
    if (!ctx->preeditCapable) {
        return;
    }
    setClientPreedit(ctx, ctx->armed ? message.pending : std::string());
}

void PianoStenoEngine::handleReject(const pianosteno::Incoming &message) {
    if (activeCtx_ != nullptr) {
        clearPreedit(activeCtx_);
    }
    FCITX_WARN() << "pianosteno: service rejected"
                 << (message.hasCommitId
                         ? " id=" + std::to_string(message.commitId)
                         : std::string(" token"))
                 << " reason=" << message.reason;
}

void PianoStenoEngine::handleHelloAck(const pianosteno::Incoming &message) {
    serviceNonce_ = message.serviceNonce;
    helloAcked_ = message.version == pianosteno::kProtocolVersion;
    serviceReady_ = message.state == "ready";
    if (!helloAcked_) {
        FCITX_WARN() << "pianosteno: unsupported protocol version="
                     << message.version;
    } else if (!serviceReady_) {
        FCITX_WARN() << "pianosteno: service state=" << message.state;
    } else {
        FCITX_INFO() << "pianosteno: service ready nonce=" << message.serviceNonce;
    }
}

void PianoStenoEngine::handleContextAck(const pianosteno::Incoming &message) {
    if (message.accepted) {
        FCITX_INFO() << "pianosteno: context accepted";
        return;
    }
    if (activeCtx_ != nullptr) {
        activeCtx_->armed = false;
        clearPreedit(activeCtx_);
    }
    FCITX_WARN() << "pianosteno: context rejected"
                 << (message.hasReason ? " reason=" + message.reason : "");
}

void PianoStenoEngine::onIpcMessage(const pianosteno::Incoming &message) {
    using Kind = pianosteno::Incoming::Kind;
    switch (message.kind) {
    case Kind::HelloAck:
        handleHelloAck(message);
        break;
    case Kind::ContextAck:
        handleContextAck(message);
        break;
    case Kind::Commit:
        handleCommit(message);
        break;
    case Kind::Preedit:
        // Status.pending is the authoritative outline; a standalone preedit
        // frame is not allowed to invent text.
        break;
    case Kind::Status:
        handleStatus(message);
        break;
    case Kind::Reject:
        handleReject(message);
        break;
    case Kind::Ping:
        ipc_.send(pianosteno::makePong());
        break;
    case Kind::Unknown:
        FCITX_INFO() << "pianosteno: ignoring message type=" << message.type;
        break;
    }
}

void PianoStenoEngine::onIpcDisconnected(const std::string &reason) {
    serviceNonce_ = 0;
    helloAcked_ = false;
    serviceReady_ = false;
    for (auto &entry : contexts_) {
        entry.second.armed = false;
    }
    if (activeCtx_ != nullptr) {
        clearPreedit(activeCtx_);
    }
    FCITX_WARN() << "pianosteno: ime service disconnected: " << reason;
}
}

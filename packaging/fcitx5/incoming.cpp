#include "ipc.h"

#include "json.h"

namespace pianosteno {

using namespace detail;

namespace {

struct FieldReader {
    const JValue &root;
    std::string &error;

    bool u64(const char *name, uint64_t &target) const {
        if (!asU64(root.field(name), target)) {
            error = std::string("missing or invalid field '") + name + "'";
            return false;
        }
        return true;
    }
    bool boolean(const char *name, bool &target) const {
        if (!asBool(root.field(name), target)) {
            error = std::string("missing or invalid field '") + name + "'";
            return false;
        }
        return true;
    }
    bool string(const char *name, std::string &target) const {
        if (!asString(root.field(name), target)) {
            error = std::string("missing or invalid field '") + name + "'";
            return false;
        }
        return true;
    }
};

bool parseHelloAck(FieldReader &fields, Incoming &out) {
    uint64_t version = 0;
    if (!fields.u64("version", version) || version > 0xFFFF) {
        if (fields.error.empty()) {
            fields.error = "invalid field 'version'";
        }
        return false;
    }
    out.version = static_cast<uint16_t>(version);
    return fields.u64("service_nonce", out.serviceNonce) &&
           fields.string("state", out.state);
}

bool parseContextAck(FieldReader &fields, Incoming &out) {
    if (!fields.boolean("accepted", out.accepted)) {
        return false;
    }
    const JValue *reason = fields.root.field("reason");
    if (reason && reason->type != JValue::Type::Null) {
        std::string text;
        if (!asString(reason, text)) {
            fields.error = "invalid field 'reason'";
            return false;
        }
        out.hasReason = true;
        out.reason = std::move(text);
    }
    return true;
}

bool parseCommit(FieldReader &fields, Incoming &out) {
    if (!fields.u64("nonce", out.nonce) ||
        !fields.u64("focus_epoch", out.focusEpoch) ||
        !fields.u64("commit_id", out.commitId) ||
        !fields.string("text", out.text) ||
        !fields.string("token_kind", out.tokenKind)) {
        return false;
    }
    out.hasCommitId = true;
    return true;
}

bool parseStatus(FieldReader &fields, Incoming &out) {
    uint64_t phase = 0;
    if (!fields.boolean("armed", out.armed) ||
        !fields.u64("focus_epoch", out.focusEpoch) ||
        !fields.string("pending", out.pending) ||
        !fields.u64("phase", phase) || phase > 0xFF ||
        !fields.string("source", out.source) ||
        !fields.string("delivery", out.delivery) ||
        !fields.string("message", out.message)) {
        if (fields.error.empty()) {
            fields.error = "invalid field 'phase'";
        }
        return false;
    }
    out.phase = static_cast<uint32_t>(phase);
    return true;
}

bool parseReject(FieldReader &fields, Incoming &out) {
    const JValue *commitId = fields.root.field("commit_id");
    if (commitId && commitId->type != JValue::Type::Null) {
        if (!asU64(commitId, out.commitId)) {
            fields.error = "invalid field 'commit_id'";
            return false;
        }
        out.hasCommitId = true;
    }
    return fields.string("reason", out.reason);
}

bool parseKnown(const std::string &typeName, FieldReader &fields,
                Incoming &out) {
    if (typeName == "hello_ack") {
        out.kind = Incoming::Kind::HelloAck;
        return parseHelloAck(fields, out);
    }
    if (typeName == "context_ack") {
        out.kind = Incoming::Kind::ContextAck;
        return parseContextAck(fields, out);
    }
    if (typeName == "commit") {
        out.kind = Incoming::Kind::Commit;
        return parseCommit(fields, out);
    }
    if (typeName == "preedit") {
        out.kind = Incoming::Kind::Preedit;
        return fields.string("text", out.preedit);
    }
    if (typeName == "status") {
        out.kind = Incoming::Kind::Status;
        return parseStatus(fields, out);
    }
    if (typeName == "reject") {
        out.kind = Incoming::Kind::Reject;
        return parseReject(fields, out);
    }
    if (typeName == "ping") {
        out.kind = Incoming::Kind::Ping;
        return true;
    }
    return false;
}

} // namespace
bool parseIncoming(const std::string &payload, Incoming &out,
                   std::string &error) {
    JValue root;
    JsonParser parser(payload);
    if (!parser.parse(root, error)) {
        return false;
    }
    if (root.type != JValue::Type::Object) {
        error = "message is not a JSON object";
        return false;
    }
    std::string typeName;
    if (!asString(root.field("type"), typeName)) {
        error = "missing or non-string message type";
        return false;
    }
    out = Incoming{};
    out.type = typeName;
    FieldReader fields{root, error};
    if (parseKnown(typeName, fields, out)) {
        return true;
    }
    if (!error.empty()) {
        return false;
    }
    // Forward-compatible: a newer service may send messages this adapter does
    // not understand. They are ignored, never treated as commits.
    out.kind = Incoming::Kind::Unknown;
    return true;
}

} // namespace pianosteno

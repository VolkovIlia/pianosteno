#ifndef PIANOSTENO_FCITX5_IPC_H
#define PIANOSTENO_FCITX5_IPC_H

// Framing and transport for the PianoSteno IME protocol. The wire format is
// defined by crates/ime_proto/src/lib.rs: magic 0x50534D45 (big endian), a
// u32 big-endian JSON length, then one serde-tagged JSON object.
//
// The adapter never parses or stores committed text beyond handing it to the
// Fcitx event-loop thread. The reader thread only frames, parses and enqueues;
// all InputContext calls happen on the event loop.

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <memory>
#include <mutex>
#include <string>
#include <thread>

#include <poll.h>

#include <fcitx-utils/event.h>

namespace pianosteno {

constexpr uint32_t kMagic = 0x50534D45u;
constexpr uint16_t kProtocolVersion = 1;
constexpr size_t kMaxFrame = 65'536;

struct Incoming {
    enum class Kind {
        HelloAck,
        ContextAck,
        Commit,
        Preedit,
        Status,
        Reject,
        Ping,
        Unknown,
    };

    Kind kind = Kind::Unknown;
    std::string type;

    // hello_ack
    uint16_t version = 0;
    uint64_t serviceNonce = 0;
    std::string state;

    // context_ack
    bool accepted = false;

    // reject / context_ack
    bool hasReason = false;
    std::string reason;

    // commit / ack / status shared epoch identity
    uint64_t nonce = 0;
    uint64_t focusEpoch = 0;

    // commit / ack
    uint64_t commitId = 0;
    bool hasCommitId = false;
    std::string text;
    std::string tokenKind;

    // status
    bool armed = false;
    std::string pending;
    uint32_t phase = 0;
    std::string source;
    std::string delivery;
    std::string message;

    // preedit
    std::string preedit;
};

class IpcDelegate {
public:
    virtual ~IpcDelegate() = default;
    virtual void onIpcMessage(const Incoming &message) = 0;
    virtual void onIpcDisconnected(const std::string &reason) = 0;
};

// Parse one JSON payload into an Incoming message. Returns false with a
// human-readable reason when the payload is malformed or a field has the wrong
// type. Unknown message types are accepted as Kind::Unknown so that a newer
// service can add messages without breaking an older adapter.
bool parseIncoming(const std::string &payload, Incoming &out, std::string &error);

std::string makeHello(uint64_t adapterNonce, uint32_t pid);
std::string makeContext(uint64_t adapterNonce, uint64_t contextId,
                        uint64_t focusEpoch, bool active, bool editable,
                        bool secure, bool preeditCapable,
                        const std::string &program);
std::string makeArm(uint64_t adapterNonce, uint64_t focusEpoch);
std::string makeDisarm(uint64_t adapterNonce, uint64_t focusEpoch);
std::string makeKey(uint64_t adapterNonce, uint64_t focusEpoch,
                    const std::string &key, bool pressed, bool repeat,
                    uint64_t tUs);
std::string makeAck(uint64_t adapterNonce, uint64_t focusEpoch,
                    uint64_t commitId, const char *status);
std::string makePong();

// Non-blocking Unix-socket client for $XDG_RUNTIME_DIR/pianosteno/ime.sock.
// Outgoing frames are queued and written by the dedicated I/O thread; incoming
// frames are queued and signalled to the Fcitx event loop through a self-pipe.
class IpcClient {
public:
    IpcClient(fcitx::EventLoop *loop, std::string socketPath,
              uint64_t adapterNonce, IpcDelegate *delegate);
    ~IpcClient();

    IpcClient(const IpcClient &) = delete;
    IpcClient &operator=(const IpcClient &) = delete;

    // Connect without blocking the event loop for more than a short bounded
    // local-socket window. On failure returns false and fills *error.
    bool connect(std::string *error);
    void disconnect();

    bool connected() const { return connected_.load(std::memory_order_acquire); }
    bool send(const std::string &json);
    const std::string &lastError() const { return lastError_; }

private:
    void readerLoop();
    bool hasOutgoing();
    void takeOutgoing(std::string &buffer);
    int waitForActivity(bool pendingOut, bool bufferedOut, pollfd *fds);
    bool fail(std::string *error, std::string message);
    bool openSocket(std::string *error);
    bool waitForConnect(int fd, std::string *error);
    bool openWakePipes(std::string *error);
    bool startReader(std::string *error);
    bool flushOutgoing(std::string &buffer);
    bool readFrames(std::string &buffer);
    bool consumeFrames(std::string &buffer);
    void pushIncoming(Incoming message);
    void drainIncoming();
    void drainPipe(int fd);
    void markBroken(const std::string &reason);

    fcitx::EventLoop *loop_;
    std::string socketPath_;
    uint64_t adapterNonce_;
    IpcDelegate *delegate_;

    int fd_ = -1;
    int inWake_[2] = {-1, -1};
    int outWake_[2] = {-1, -1};
    std::unique_ptr<fcitx::EventSourceIO> wakeEvent_;
    std::thread reader_;
    std::atomic<bool> stop_{false};
    std::atomic<bool> connected_{false};
    std::atomic<bool> broken_{false};

    std::mutex queueMutex_;
    std::deque<Incoming> incoming_;
    std::deque<std::string> outgoing_;

    std::mutex brokenMutex_;
    std::string brokenReason_;

    std::string lastError_;
};

} // namespace pianosteno

#endif // PIANOSTENO_FCITX5_IPC_H

#include "ipc.h"

#include "json.h"

#include <fcitx-utils/log.h>

#include <algorithm>
#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <poll.h>
#include <string_view>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>
#include <utility>
#include <vector>


namespace pianosteno {

using namespace detail;

std::string makeHello(uint64_t adapterNonce, uint32_t pid) {
    return "{\"type\":\"hello\",\"version\":" +
           std::to_string(kProtocolVersion) +
           ",\"role\":\"adapter\",\"adapter_nonce\":" +
           std::to_string(adapterNonce) + ",\"pid\":" + std::to_string(pid) +
           ",\"platform\":\"linux_fcitx5\"}";
}

std::string makeContext(uint64_t adapterNonce, uint64_t contextId,
                        uint64_t focusEpoch, bool active, bool editable,
                        bool secure, bool preeditCapable,
                        const std::string &program) {
    return "{\"type\":\"context\",\"nonce\":" + std::to_string(adapterNonce) +
           ",\"context_id\":" + std::to_string(contextId) +
           ",\"focus_epoch\":" + std::to_string(focusEpoch) +
           ",\"active\":" + (active ? "true" : "false") +
           ",\"editable\":" + (editable ? "true" : "false") +
           ",\"secure\":" + (secure ? "true" : "false") +
           ",\"program\":" + quote(program) + ",\"caps\":{\"preedit\":" +
           (preeditCapable ? "true" : "false") +
           ",\"surrounding_text\":false,\"commit_with_cursor\":false,"
           "\"secure\":true}}";
}

std::string makeArm(uint64_t adapterNonce, uint64_t focusEpoch) {
    return "{\"type\":\"arm\",\"nonce\":" + std::to_string(adapterNonce) +
           ",\"focus_epoch\":" + std::to_string(focusEpoch) + "}";
}

std::string makeDisarm(uint64_t adapterNonce, uint64_t focusEpoch) {
    return "{\"type\":\"disarm\",\"nonce\":" + std::to_string(adapterNonce) +
           ",\"focus_epoch\":" + std::to_string(focusEpoch) + "}";
}

std::string makeKey(uint64_t adapterNonce, uint64_t focusEpoch,
                    const std::string &key, bool pressed, bool repeat,
                    uint64_t tUs) {
    return "{\"type\":\"key\",\"nonce\":" + std::to_string(adapterNonce) +
           ",\"focus_epoch\":" + std::to_string(focusEpoch) +
           ",\"key\":" + quote(key) + ",\"pressed\":" +
           (pressed ? "true" : "false") + ",\"repeat\":" +
           (repeat ? "true" : "false") + ",\"t_us\":" + std::to_string(tUs) +
           "}";
}

std::string makeAck(uint64_t adapterNonce, uint64_t focusEpoch,
                    uint64_t commitId, const char *status) {
    return "{\"type\":\"ack\",\"nonce\":" + std::to_string(adapterNonce) +
           ",\"focus_epoch\":" + std::to_string(focusEpoch) +
           ",\"commit_id\":" + std::to_string(commitId) + ",\"status\":" +
           quote(status) + "}";
}

std::string makePong() { return "{\"type\":\"pong\"}"; }

IpcClient::IpcClient(fcitx::EventLoop *loop, std::string socketPath,
                     uint64_t adapterNonce, IpcDelegate *delegate)
    : loop_(loop), socketPath_(std::move(socketPath)),
      adapterNonce_(adapterNonce), delegate_(delegate) {}

IpcClient::~IpcClient() { disconnect(); }

bool IpcClient::connect(std::string *error) {
    disconnect();
    lastError_.clear();
    if (!openSocket(error)) {
        return false;
    }
    if (!openWakePipes(error)) {
        ::close(fd_);
        fd_ = -1;
        return false;
    }
    if (!startReader(error)) {
        disconnect();
        return false;
    }
    return true;
}

bool IpcClient::fail(std::string *error, std::string message) {
    lastError_ = std::move(message);
    if (error) {
        *error = lastError_;
    }
    return false;
}

bool IpcClient::openSocket(std::string *error) {
    const int fd =
        ::socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
    if (fd < 0) {
        return fail(error, std::string("socket: ") + std::strerror(errno));
    }
    sockaddr_un address{};
    address.sun_family = AF_UNIX;
    if (socketPath_.empty() ||
        socketPath_.size() >= sizeof(address.sun_path)) {
        ::close(fd);
        return fail(error, "socket path is empty or too long");
    }
    std::memcpy(address.sun_path, socketPath_.data(), socketPath_.size());
    if (::connect(fd, reinterpret_cast<sockaddr *>(&address),
                  sizeof(address)) != 0) {
        if (!waitForConnect(fd, error)) {
            ::close(fd);
            return false;
        }
    }
    fd_ = fd;
    return true;
}

bool IpcClient::waitForConnect(int fd, std::string *error) {
    if (errno != EINPROGRESS) {
        return fail(error, std::string("connect: ") + std::strerror(errno));
    }
    pollfd pollFd{fd, POLLOUT, 0};
    const int ready = ::poll(&pollFd, 1, 250);
    if (ready <= 0) {
        return fail(error, ready == 0 ? "connect: timed out"
                                      : std::string("connect: ") +
                                            std::strerror(errno));
    }
    int socketError = 0;
    socklen_t length = sizeof(socketError);
    if (::getsockopt(fd, SOL_SOCKET, SO_ERROR, &socketError, &length) != 0 ||
        socketError != 0) {
        return fail(error, std::string("connect: ") +
                               std::strerror(socketError != 0 ? socketError
                                                              : errno));
    }
    return true;
}

bool IpcClient::openWakePipes(std::string *error) {
    if (::pipe2(inWake_, O_CLOEXEC | O_NONBLOCK) == 0 &&
        ::pipe2(outWake_, O_CLOEXEC | O_NONBLOCK) == 0) {
        return true;
    }
    for (int &desc : inWake_) {
        if (desc >= 0) {
            ::close(desc);
            desc = -1;
        }
    }
    for (int &desc : outWake_) {
        if (desc >= 0) {
            ::close(desc);
            desc = -1;
        }
    }
    return fail(error, std::string("pipe: ") + std::strerror(errno));
}

bool IpcClient::startReader(std::string *error) {
    stop_.store(false, std::memory_order_relaxed);
    broken_.store(false, std::memory_order_relaxed);
    {
        std::lock_guard<std::mutex> lock(brokenMutex_);
        brokenReason_.clear();
    }
    connected_.store(true, std::memory_order_release);
    wakeEvent_ = loop_->addIOEvent(
        inWake_[0], fcitx::IOEventFlag::In,
        [this](fcitx::EventSourceIO *, int, fcitx::IOEventFlags) {
            drainPipe(inWake_[0]);
            drainIncoming();
            return true;
        });
    try {
        reader_ = std::thread([this] { readerLoop(); });
    } catch (const std::exception &e) {
        connected_.store(false, std::memory_order_release);
        return fail(error, std::string("reader thread: ") + e.what());
    }
    return true;
}

void IpcClient::disconnect() {
    stop_.store(true, std::memory_order_relaxed);
    connected_.store(false, std::memory_order_release);

    if (fd_ >= 0) {
        ::shutdown(fd_, SHUT_RDWR);
    }
    for (const int wake : {outWake_[1], inWake_[1]}) {
        if (wake >= 0) {
            const char byte = 1;
            const ssize_t written = ::write(wake, &byte, 1);
            (void)written;
        }
    }
    if (reader_.joinable()) {
        reader_.join();
    }
    if (wakeEvent_) {
        wakeEvent_.reset();
    }
    if (fd_ >= 0) {
        ::close(fd_);
        fd_ = -1;
    }
    for (int &desc : inWake_) {
        if (desc >= 0) {
            ::close(desc);
            desc = -1;
        }
    }
    for (int &desc : outWake_) {
        if (desc >= 0) {
            ::close(desc);
            desc = -1;
        }
    }
    {
        std::lock_guard<std::mutex> lock(queueMutex_);
        incoming_.clear();
        outgoing_.clear();
    }
}

bool IpcClient::send(const std::string &json) {
    if (!connected_.load(std::memory_order_acquire) ||
        broken_.load(std::memory_order_acquire) || fd_ < 0) {
        return false;
    }
    if (json.empty() || json.size() > kMaxFrame) {
        lastError_ = "outgoing frame size outside protocol limit";
        return false;
    }

    std::string frame;
    frame.resize(8 + json.size());
    writeBe32(&frame[0], kMagic);
    writeBe32(&frame[4], static_cast<uint32_t>(json.size()));
    std::memcpy(&frame[8], json.data(), json.size());

    {
        std::lock_guard<std::mutex> lock(queueMutex_);
        size_t queuedBytes = 0;
        for (const auto &queued : outgoing_) {
            queuedBytes += queued.size();
        }
        if (outgoing_.size() >= kMaxQueuedFrames ||
            queuedBytes + frame.size() > kMaxQueuedBytes) {
            lastError_ = "outgoing queue full";
            return false;
        }
        outgoing_.push_back(std::move(frame));
    }
    const char byte = 1;
    const ssize_t written = ::write(outWake_[1], &byte, 1);
    (void)written;
    return true;
}

bool IpcClient::hasOutgoing() {
    std::lock_guard<std::mutex> lock(queueMutex_);
    return !outgoing_.empty();
}

void IpcClient::takeOutgoing(std::string &buffer) {
    std::lock_guard<std::mutex> lock(queueMutex_);
    while (!outgoing_.empty()) {
        buffer += outgoing_.front();
        outgoing_.pop_front();
    }
}

/// Poll the socket and the self-pipe. Returns 1 when ready, 0 on EINTR, -1 on
/// a fatal poll error (already marked broken).
int IpcClient::waitForActivity(bool pendingOut, bool bufferedOut,
                               pollfd *fds) {
    fds[0].fd = fd_;
    fds[0].events = static_cast<short>(
        POLLIN | ((pendingOut || bufferedOut) ? POLLOUT : 0));
    fds[0].revents = 0;
    fds[1].fd = outWake_[0];
    fds[1].events = POLLIN;
    fds[1].revents = 0;
    const int ready = ::poll(fds, 2, -1);
    if (ready >= 0) {
        return 1;
    }
    if (errno == EINTR) {
        return 0;
    }
    markBroken(std::string("poll: ") + std::strerror(errno));
    return -1;
}

void IpcClient::readerLoop() {
    std::string outBuffer;
    std::string inBuffer;
    while (!stop_.load(std::memory_order_relaxed)) {
        pollfd fds[2];
        const int state = waitForActivity(hasOutgoing(), !outBuffer.empty(), fds);
        if (state < 0) {
            return;
        }
        if (state == 0) {
            continue;
        }
        if (fds[1].revents & POLLIN) {
            drainPipe(outWake_[0]);
        }
        takeOutgoing(outBuffer);
        if (!outBuffer.empty() && !flushOutgoing(outBuffer)) {
            return;
        }
        if (fds[0].revents & (POLLIN | POLLHUP | POLLERR | POLLNVAL)) {
            if (!readFrames(inBuffer)) {
                return;
            }
            if (fds[0].revents & (POLLHUP | POLLERR | POLLNVAL)) {
                markBroken("peer closed");
                return;
            }
        }
    }
}

bool IpcClient::flushOutgoing(std::string &buffer) {
    while (!buffer.empty()) {
        const ssize_t written =
            ::send(fd_, buffer.data(), buffer.size(), MSG_NOSIGNAL);
        if (written > 0) {
            buffer.erase(0, static_cast<size_t>(written));
        } else if (written == 0) {
            markBroken("socket closed while writing");
            return false;
        } else if (errno == EINTR) {
            continue;
        } else if (errno == EAGAIN || errno == EWOULDBLOCK) {
            return true;
        } else {
            markBroken(std::string("write: ") + std::strerror(errno));
            return false;
        }
    }
    return true;
}

bool IpcClient::readFrames(std::string &buffer) {
    char chunk[8192];
    for (;;) {
        const ssize_t received = ::recv(fd_, chunk, sizeof(chunk), 0);
        if (received > 0) {
            buffer.append(chunk, static_cast<size_t>(received));
            if (buffer.size() > 4 * (kMaxFrame + 8)) {
                markBroken("incoming frame buffer overflow");
                return false;
            }
            if (!consumeFrames(buffer)) {
                return false;
            }
        } else if (received == 0) {
            markBroken("peer closed");
            return false;
        } else if (errno == EINTR) {
            continue;
        } else if (errno == EAGAIN || errno == EWOULDBLOCK) {
            return true;
        } else {
            markBroken(std::string("read: ") + std::strerror(errno));
            return false;
        }
    }
}

bool IpcClient::consumeFrames(std::string &buffer) {
    while (buffer.size() >= 8) {
        const uint32_t magic = readBe32(buffer.data());
        if (magic != kMagic) {
            markBroken("bad frame magic");
            return false;
        }
        const uint32_t length = readBe32(buffer.data() + 4);
        if (length == 0 || length > kMaxFrame) {
            markBroken("frame length outside protocol limit");
            return false;
        }
        if (buffer.size() < static_cast<size_t>(8) + length) {
            return true;
        }
        const std::string payload = buffer.substr(8, length);
        buffer.erase(0, static_cast<size_t>(8) + length);

        Incoming message;
        std::string parseError;
        if (!parseIncoming(payload, message, parseError)) {
            markBroken("invalid frame: " + parseError);
            return false;
        }
        pushIncoming(std::move(message));
    }
    return true;
}

void IpcClient::pushIncoming(Incoming message) {
    {
        std::lock_guard<std::mutex> lock(queueMutex_);
        if (incoming_.size() >= kMaxQueuedFrames) {
            markBroken("incoming queue overflow");
            return;
        }
        incoming_.push_back(std::move(message));
    }
    const char byte = 1;
    const ssize_t written = ::write(inWake_[1], &byte, 1);
    (void)written;
}

void IpcClient::drainIncoming() {
    std::deque<Incoming> local;
    {
        std::lock_guard<std::mutex> lock(queueMutex_);
        local.swap(incoming_);
    }
    for (const auto &message : local) {
        if (delegate_) {
            delegate_->onIpcMessage(message);
        }
    }
    if (broken_.load(std::memory_order_acquire)) {
        std::string reason;
        {
            std::lock_guard<std::mutex> lock(brokenMutex_);
            reason = brokenReason_;
        }
        const bool wasConnected =
            connected_.exchange(false, std::memory_order_acq_rel);
        if (wasConnected && delegate_) {
            delegate_->onIpcDisconnected(reason.empty() ? "disconnected"
                                                        : reason);
        }
    }
}

void IpcClient::drainPipe(int fd) {
    char buffer[64];
    for (;;) {
        const ssize_t received = ::read(fd, buffer, sizeof(buffer));
        if (received > 0) {
            continue;
        }
        if (received < 0 && errno == EINTR) {
            continue;
        }
        break;
    }
}

void IpcClient::markBroken(const std::string &reason) {
    bool expected = false;
    if (!broken_.compare_exchange_strong(expected, true)) {
        return;
    }
    {
        std::lock_guard<std::mutex> lock(brokenMutex_);
        brokenReason_ = reason;
    }
    const char byte = 1;
    const ssize_t written = ::write(inWake_[1], &byte, 1);
    (void)written;
}

} // namespace pianosteno

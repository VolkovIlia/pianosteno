#ifndef PIANOSTENO_FCITX5_JSON_H
#define PIANOSTENO_FCITX5_JSON_H

// Minimal validating JSON reader plus canonical string quoting. Header-only so
// the protocol parser and the frame builders share exactly one implementation.

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace pianosteno {
namespace detail {


constexpr int kMaxJsonDepth = 16;
constexpr size_t kMaxQueuedFrames = 1024;
constexpr size_t kMaxQueuedBytes = 4 * 1024 * 1024;

struct JValue {
    enum class Type { Null, Bool, Number, String, Object, Array };

    Type type = Type::Null;
    bool boolean = false;
    std::string scalar;
    std::vector<std::pair<std::string, JValue>> object;
    std::vector<JValue> array;

    const JValue *field(const char *name) const {
        if (type != Type::Object) {
            return nullptr;
        }
        for (const auto &entry : object) {
            if (entry.first == name) {
                return &entry.second;
            }
        }
        return nullptr;
    }
};

inline void appendUtf8(std::string &out, uint32_t codePoint) {
    if (codePoint <= 0x7F) {
        out.push_back(static_cast<char>(codePoint));
    } else if (codePoint <= 0x7FF) {
        out.push_back(static_cast<char>(0xC0 | (codePoint >> 6)));
        out.push_back(static_cast<char>(0x80 | (codePoint & 0x3F)));
    } else if (codePoint <= 0xFFFF) {
        out.push_back(static_cast<char>(0xE0 | (codePoint >> 12)));
        out.push_back(static_cast<char>(0x80 | ((codePoint >> 6) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | (codePoint & 0x3F)));
    } else {
        out.push_back(static_cast<char>(0xF0 | (codePoint >> 18)));
        out.push_back(static_cast<char>(0x80 | ((codePoint >> 12) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | ((codePoint >> 6) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | (codePoint & 0x3F)));
    }
}

class JsonParser {
public:
    explicit JsonParser(std::string_view input) : input_(input) {}

    bool parse(JValue &out, std::string &error) {
        skipSpace();
        if (!parseValue(out, 0)) {
            error = error_.empty() ? "invalid JSON" : error_;
            return false;
        }
        skipSpace();
        if (position_ != input_.size()) {
            error = "trailing data after JSON value";
            return false;
        }
        return true;
    }

private:
    bool fail(const char *message) {
        if (error_.empty()) {
            error_ = message;
        }
        return false;
    }

    void skipSpace() {
        while (position_ < input_.size()) {
            const char c = input_[position_];
            if (c != ' ' && c != '\t' && c != '\n' && c != '\r') {
                break;
            }
            ++position_;
        }
    }

    bool parseValue(JValue &out, int depth) {
        if (depth > kMaxJsonDepth) {
            return fail("JSON nesting too deep");
        }
        if (position_ >= input_.size()) {
            return fail("unexpected end of JSON");
        }
        switch (input_[position_]) {
        case '"':
            out.type = JValue::Type::String;
            return parseString(out.scalar);
        case '{':
            return parseObject(out, depth);
        case '[':
            return parseArray(out, depth);
        case 't':
            out.type = JValue::Type::Bool;
            out.boolean = true;
            return parseLiteral("true");
        case 'f':
            out.type = JValue::Type::Bool;
            out.boolean = false;
            return parseLiteral("false");
        case 'n':
            out.type = JValue::Type::Null;
            return parseLiteral("null");
        default:
            return parseNumber(out);
        }
    }

    bool parseObject(JValue &out, int depth) {
        out.type = JValue::Type::Object;
        ++position_;
        skipSpace();
        if (position_ < input_.size() && input_[position_] == '}') {
            ++position_;
            return true;
        }
        for (;;) {
            skipSpace();
            if (position_ >= input_.size() || input_[position_] != '"') {
                return fail("expected object key");
            }
            std::string key;
            if (!parseString(key)) {
                return false;
            }
            skipSpace();
            if (position_ >= input_.size() || input_[position_] != ':') {
                return fail("expected ':' after object key");
            }
            ++position_;
            skipSpace();
            JValue value;
            if (!parseValue(value, depth + 1)) {
                return false;
            }
            out.object.emplace_back(std::move(key), std::move(value));
            skipSpace();
            if (position_ >= input_.size()) {
                return fail("unterminated object");
            }
            if (input_[position_] == ',') {
                ++position_;
                continue;
            }
            if (input_[position_] == '}') {
                ++position_;
                return true;
            }
            return fail("expected ',' or '}' in object");
        }
    }

    bool parseArray(JValue &out, int depth) {
        out.type = JValue::Type::Array;
        ++position_;
        skipSpace();
        if (position_ < input_.size() && input_[position_] == ']') {
            ++position_;
            return true;
        }
        for (;;) {
            skipSpace();
            JValue value;
            if (!parseValue(value, depth + 1)) {
                return false;
            }
            out.array.push_back(std::move(value));
            skipSpace();
            if (position_ >= input_.size()) {
                return fail("unterminated array");
            }
            if (input_[position_] == ',') {
                ++position_;
                continue;
            }
            if (input_[position_] == ']') {
                ++position_;
                return true;
            }
            return fail("expected ',' or ']' in array");
        }
    }

    bool parseHex4(uint32_t &out) {
        uint32_t value = 0;
        for (int i = 0; i < 4; ++i) {
            if (position_ >= input_.size()) {
                return fail("truncated \\u escape");
            }
            const char c = input_[position_++];
            value <<= 4;
            if (c >= '0' && c <= '9') {
                value |= static_cast<uint32_t>(c - '0');
            } else if (c >= 'a' && c <= 'f') {
                value |= static_cast<uint32_t>(c - 'a' + 10);
            } else if (c >= 'A' && c <= 'F') {
                value |= static_cast<uint32_t>(c - 'A' + 10);
            } else {
                return fail("invalid hex digit in \\u escape");
            }
        }
        out = value;
        return true;
    }

    bool parseString(std::string &out) {
        if (position_ >= input_.size() || input_[position_] != '"') {
            return fail("expected string");
        }
        ++position_;
        while (position_ < input_.size()) {
            const unsigned char c =
                static_cast<unsigned char>(input_[position_++]);
            if (c == '"') {
                return true;
            }
            if (c == '\\') {
                if (!parseEscape(out)) {
                    return false;
                }
            } else if (c < 0x20) {
                return fail("unescaped control character in string");
            } else {
                out.push_back(static_cast<char>(c));
            }
        }
        return fail("unterminated string");
    }

    bool parseEscape(std::string &out) {
        if (position_ >= input_.size()) {
            return fail("unterminated escape");
        }
        const char escape = input_[position_++];
        switch (escape) {
        case '"':
        case '\\':
        case '/':
            out.push_back(escape);
            return true;
        case 'b':
            out.push_back('\b');
            return true;
        case 'f':
            out.push_back('\f');
            return true;
        case 'n':
            out.push_back('\n');
            return true;
        case 'r':
            out.push_back('\r');
            return true;
        case 't':
            out.push_back('\t');
            return true;
        case 'u':
            return parseUnicodeEscape(out);
        default:
            return fail("unknown string escape");
        }
    }

    bool parseUnicodeEscape(std::string &out) {
        uint32_t codePoint = 0;
        if (!parseHex4(codePoint)) {
            return false;
        }
        if (codePoint >= 0xD800 && codePoint <= 0xDBFF) {
            if (position_ + 1 >= input_.size() ||
                input_[position_] != '\\' || input_[position_ + 1] != 'u') {
                return fail("high surrogate without low surrogate");
            }
            position_ += 2;
            uint32_t low = 0;
            if (!parseHex4(low)) {
                return false;
            }
            if (low < 0xDC00 || low > 0xDFFF) {
                return fail("invalid low surrogate");
            }
            codePoint = 0x10000 + ((codePoint - 0xD800) << 10) + (low - 0xDC00);
        } else if (codePoint >= 0xDC00 && codePoint <= 0xDFFF) {
            return fail("unpaired low surrogate");
        }
        appendUtf8(out, codePoint);
        return true;
    }

    size_t skipDigits() {
        const size_t begin = position_;
        while (position_ < input_.size() && input_[position_] >= '0' &&
               input_[position_] <= '9') {
            ++position_;
        }
        return position_ - begin;
    }

    bool parseIntegerPart() {
        if (position_ < input_.size() && input_[position_] == '-') {
            ++position_;
        }
        if (position_ >= input_.size()) {
            return fail("truncated number");
        }
        if (input_[position_] == '0') {
            ++position_;
            return true;
        }
        if (input_[position_] >= '1' && input_[position_] <= '9') {
            skipDigits();
            return true;
        }
        return fail("invalid number");
    }

    bool parseFraction() {
        if (position_ >= input_.size() || input_[position_] != '.') {
            return true;
        }
        ++position_;
        return skipDigits() > 0 || fail("fraction without digits");
    }

    bool parseExponent() {
        if (position_ >= input_.size() ||
            (input_[position_] != 'e' && input_[position_] != 'E')) {
            return true;
        }
        ++position_;
        if (position_ < input_.size() &&
            (input_[position_] == '+' || input_[position_] == '-')) {
            ++position_;
        }
        return skipDigits() > 0 || fail("exponent without digits");
    }

    bool parseNumber(JValue &out) {
        const size_t start = position_;
        if (!parseIntegerPart() || !parseFraction() || !parseExponent()) {
            return false;
        }
        out.type = JValue::Type::Number;
        out.scalar = std::string(input_.substr(start, position_ - start));
        return true;
    }

    bool parseLiteral(const char *literal) {
        const size_t length = std::strlen(literal);
        if (input_.size() - position_ < length ||
            input_.compare(position_, length, literal) != 0) {
            return fail("invalid JSON literal");
        }
        position_ += length;
        return true;
    }

    std::string_view input_;
    size_t position_ = 0;
    std::string error_;
};

inline bool asU64(const JValue *value, uint64_t &out) {
    if (!value || value->type != JValue::Type::Number || value->scalar.empty() ||
        value->scalar[0] == '-' ||
        value->scalar.find_first_of(".eE") != std::string::npos) {
        return false;
    }
    errno = 0;
    char *end = nullptr;
    const unsigned long long parsed =
        std::strtoull(value->scalar.c_str(), &end, 10);
    if (errno != 0 || end == nullptr || *end != '\0') {
        return false;
    }
    out = static_cast<uint64_t>(parsed);
    return true;
}

inline bool asBool(const JValue *value, bool &out) {
    if (!value || value->type != JValue::Type::Bool) {
        return false;
    }
    out = value->boolean;
    return true;
}

inline bool asString(const JValue *value, std::string &out) {
    if (!value || value->type != JValue::Type::String) {
        return false;
    }
    out = value->scalar;
    return true;
}

inline std::string quote(const std::string &value) {
    std::string out;
    out.reserve(value.size() + 2);
    out.push_back('"');
    for (const unsigned char c : value) {
        switch (c) {
        case '"':
            out += "\\\"";
            break;
        case '\\':
            out += "\\\\";
            break;
        case '\b':
            out += "\\b";
            break;
        case '\f':
            out += "\\f";
            break;
        case '\n':
            out += "\\n";
            break;
        case '\r':
            out += "\\r";
            break;
        case '\t':
            out += "\\t";
            break;
        default:
            if (c < 0x20) {
                char buffer[7];
                std::snprintf(buffer, sizeof(buffer), "\\u%04x",
                              static_cast<unsigned>(c));
                out += buffer;
            } else {
                out.push_back(static_cast<char>(c));
            }
            break;
        }
    }
    out.push_back('"');
    return out;
}

inline uint32_t readBe32(const char *data) {
    return (static_cast<uint32_t>(static_cast<unsigned char>(data[0])) << 24) |
           (static_cast<uint32_t>(static_cast<unsigned char>(data[1])) << 16) |
           (static_cast<uint32_t>(static_cast<unsigned char>(data[2])) << 8) |
           static_cast<uint32_t>(static_cast<unsigned char>(data[3]));
}

inline void writeBe32(char *data, uint32_t value) {
    data[0] = static_cast<char>((value >> 24) & 0xFF);
    data[1] = static_cast<char>((value >> 16) & 0xFF);
    data[2] = static_cast<char>((value >> 8) & 0xFF);
    data[3] = static_cast<char>(value & 0xFF);
}



} // namespace detail
} // namespace pianosteno

#endif // PIANOSTENO_FCITX5_JSON_H

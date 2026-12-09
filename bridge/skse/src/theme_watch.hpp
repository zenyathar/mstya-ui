#pragma once
#include <cstdint>
#include <filesystem>
#include <fstream>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace mstya {
// No RE or DX11 access. Caller serializes polling and application.
struct ThemeFile {
    enum class Kind { content, missing, unreadable, oversized };
    Kind kind;
    std::string bytes;
    Kind atlas_kind = Kind::missing;
    std::string atlas_bytes = {};
    bool operator==(const ThemeFile&) const = default;
};
inline ThemeFile read_theme_file(const std::filesystem::path& path, std::size_t limit) {
    using Kind = ThemeFile::Kind;
    std::error_code ec;
    const auto st = std::filesystem::status(path, ec);
    if (st.type() == std::filesystem::file_type::not_found) return {Kind::missing, {}};
    if (ec || !std::filesystem::is_regular_file(st)) return {Kind::unreadable, {}};
    std::ifstream in(path, std::ios::binary);
    if (!in) return {Kind::unreadable, {}};
    std::vector<char> buffer(limit + 1);
    in.read(buffer.data(), static_cast<std::streamsize>(buffer.size()));
    if (in.bad() || (in.fail() && !in.eof())) return {Kind::unreadable, {}};
    const auto size = static_cast<std::size_t>(in.gcount());
    if (size > limit) return {Kind::oversized, {}};
    return {Kind::content, std::string(buffer.data(), size)};
}

// One stable observation covers both files. The Rust parser is authoritative;
// the substring check merely avoids reading a PNG for legacy themes.
inline ThemeFile read_theme_bundle(const std::filesystem::path& theme,
                                  const std::filesystem::path& png,
                                  std::size_t theme_limit, std::size_t png_limit) {
    auto file = read_theme_file(theme, theme_limit);
    if (file.kind == ThemeFile::Kind::content && file.bytes.find("artisan") != std::string::npos) {
        auto image = read_theme_file(png, png_limit);
        file.atlas_kind = image.kind;
        file.atlas_bytes = std::move(image.bytes);
    }
    return file;
}

class ThemeWatch {
public:
    static constexpr std::uint64_t interval_ms = 500;
    // Startup is immediate. Later changes require two consecutive identical
    // observations. Compare actual bytes, not timestamps (Wine/VFS/editor saves).
    bool due(std::uint64_t now) const noexcept {
        return !last_poll_ || (now >= *last_poll_ && now - *last_poll_ >= interval_ms);
    }
    std::optional<ThemeFile> poll(std::uint64_t now, ThemeFile file) {
        if (!due(now)) return std::nullopt;
        const bool first = !last_poll_;
        last_poll_ = now;
        if (last_report_ && *last_report_ == file) {
            pending_.reset();
            return std::nullopt;
        }
        if (!first && (!pending_ || *pending_ != file)) {
            pending_ = std::move(file);
            return std::nullopt;
        }
        pending_.reset();
        last_report_ = file;
        return file;
    }
private:
    std::optional<std::uint64_t> last_poll_;
    std::optional<ThemeFile> pending_, last_report_;
};
} // namespace mstya

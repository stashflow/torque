#include "torque/bench/scene_spec.hpp"

#include <cstdint>
#include <limits>
#include <optional>
#include <string>
#include <vector>

namespace torque::bench {

namespace {

void check_range(std::vector<SpecIssue>& issues, const char* field, std::uint32_t value,
                 std::uint32_t max, bool zero_allowed) {
    if (!zero_allowed && value == 0) {
        issues.push_back({field, "must be greater than zero"});
    } else if (value > max) {
        issues.push_back({field, "exceeds limit " + std::to_string(max)});
    }
}

bool valid_name(const std::string& name) {
    if (name.empty() || name.size() > 64) {
        return false;
    }
    for (const char c : name) {
        const bool ok = (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '_';
        if (!ok) {
            return false;
        }
    }
    return true;
}

}  // namespace

std::vector<SpecIssue> validate(const SceneSpec& spec, const SpecLimits& limits) {
    std::vector<SpecIssue> issues;
    if (!valid_name(spec.name)) {
        issues.push_back({"name", "must be 1-64 chars of [a-z0-9_-]"});
    }
    check_range(issues, "draw_calls_per_frame", spec.draw_calls_per_frame,
                limits.max_draw_calls_per_frame, false);
    check_range(issues, "fragment_cost_units", spec.fragment_cost_units,
                limits.max_fragment_cost_units, true);
    check_range(issues, "texture_bandwidth_mib_per_frame", spec.texture_bandwidth_mib_per_frame,
                limits.max_texture_bandwidth_mib_per_frame, true);
    check_range(issues, "vram_footprint_mib", spec.vram_footprint_mib,
                limits.max_vram_footprint_mib, true);
    check_range(issues, "cpu_work_microseconds_per_frame", spec.cpu_work_microseconds_per_frame,
                limits.max_cpu_work_microseconds_per_frame, true);
    check_range(issues, "frames_to_render", spec.frames_to_render, limits.max_frames_to_render,
                false);
    if (spec.texture_bandwidth_mib_per_frame > 0 && spec.vram_footprint_mib == 0) {
        issues.push_back({"vram_footprint_mib", "texture bandwidth needs a non-zero footprint"});
    }
    return issues;
}

std::uint64_t SplitMix64::next() noexcept {
    state_ += 0x9E3779B97F4A7C15ULL;
    std::uint64_t z = state_;
    z = (z ^ (z >> 30U)) * 0xBF58476D1CE4E5B9ULL;
    z = (z ^ (z >> 27U)) * 0x94D049BB133111EBULL;
    return z ^ (z >> 31U);
}

std::uint64_t SplitMix64::below(std::uint64_t bound) noexcept {
    const std::uint64_t max = std::numeric_limits<std::uint64_t>::max();
    const std::uint64_t zone = max - (max % bound);
    for (;;) {
        const std::uint64_t x = next();
        if (x < zone) {
            return x % bound;
        }
    }
}

std::optional<SceneIntent> parse_intent(const std::string& text) {
    if (text == "cpu_bound") return SceneIntent::CpuBound;
    if (text == "gpu_bound") return SceneIntent::GpuBound;
    if (text == "memory_bound") return SceneIntent::MemoryBound;
    if (text == "mixed") return SceneIntent::Mixed;
    return std::nullopt;
}

const char* to_string(SceneIntent intent) noexcept {
    switch (intent) {
        case SceneIntent::CpuBound: return "cpu_bound";
        case SceneIntent::GpuBound: return "gpu_bound";
        case SceneIntent::MemoryBound: return "memory_bound";
        case SceneIntent::Mixed: return "mixed";
    }
    return "invalid";
}

}  // namespace torque::bench

#pragma once

#include <cstdint>
#include <optional>
#include <string>
#include <vector>

namespace torque::bench {

// What a Torque Bench Rig scene is meant to stress. The label is a design
// intent; whether a scene is actually CPU- or GPU-bound on a given machine is
// measured by Bottleneck Radar, never assumed.
enum class SceneIntent : std::uint8_t { CpuBound, GpuBound, MemoryBound, Mixed };

// Knobs of one deterministic synthetic scene (A5 torque-bench). All work
// amounts are abstract units interpreted by the renderer backends (P3).
struct SceneSpec {
    std::string name;
    SceneIntent intent = SceneIntent::Mixed;
    std::uint32_t draw_calls_per_frame = 0;
    std::uint32_t fragment_cost_units = 0;
    std::uint32_t texture_bandwidth_mib_per_frame = 0;
    std::uint32_t vram_footprint_mib = 0;
    std::uint32_t cpu_work_microseconds_per_frame = 0;
    std::uint32_t frames_to_render = 0;
    std::uint64_t seed = 0;
};

struct SpecIssue {
    std::string field;
    std::string problem;
};

// Upper bounds that keep a malformed spec from asking a renderer for absurd
// work. They are sanity limits, not performance targets.
struct SpecLimits {
    std::uint32_t max_draw_calls_per_frame = 1'000'000;
    std::uint32_t max_fragment_cost_units = 10'000;
    std::uint32_t max_texture_bandwidth_mib_per_frame = 1'000'000;
    std::uint32_t max_vram_footprint_mib = 1'048'576;
    std::uint32_t max_cpu_work_microseconds_per_frame = 1'000'000;
    std::uint32_t max_frames_to_render = 10'000'000;
};

// Empty result means valid.
[[nodiscard]] std::vector<SpecIssue> validate(const SceneSpec& spec, const SpecLimits& limits = {});

// Deterministic per-draw parameters derived from the seed, so every run of a
// scene issues identical work.
class SplitMix64 {
public:
    explicit SplitMix64(std::uint64_t seed) noexcept : state_(seed) {}
    [[nodiscard]] std::uint64_t next() noexcept;
    // Uniform in [0, bound); bound must be non-zero. Rejection sampling, no modulo bias.
    [[nodiscard]] std::uint64_t below(std::uint64_t bound) noexcept;

private:
    std::uint64_t state_;
};

[[nodiscard]] std::optional<SceneIntent> parse_intent(const std::string& text);
[[nodiscard]] const char* to_string(SceneIntent intent) noexcept;

}  // namespace torque::bench

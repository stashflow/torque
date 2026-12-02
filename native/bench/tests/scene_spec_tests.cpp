#include "torque/bench/cpu_work.hpp"
#include "torque/bench/scene_spec.hpp"

#include <chrono>

#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

namespace {

int g_failures = 0;

void expect(bool condition, const char* what) {
    if (!condition) {
        std::fprintf(stderr, "FAILED: %s\n", what);
        ++g_failures;
    }
}

torque::bench::SceneSpec valid_spec() {
    torque::bench::SceneSpec s;
    s.name = "gpu-heavy-fill";
    s.intent = torque::bench::SceneIntent::GpuBound;
    s.draw_calls_per_frame = 500;
    s.fragment_cost_units = 64;
    s.texture_bandwidth_mib_per_frame = 256;
    s.vram_footprint_mib = 2048;
    s.cpu_work_microseconds_per_frame = 100;
    s.frames_to_render = 3000;
    s.seed = 42;
    return s;
}

void test_valid_spec_has_no_issues() {
    expect(torque::bench::validate(valid_spec()).empty(), "valid spec reports no issues");
}

void test_invalid_fields_are_reported() {
    auto s = valid_spec();
    s.name = "Bad Name!";
    s.draw_calls_per_frame = 0;
    s.frames_to_render = 20'000'000;
    const auto issues = torque::bench::validate(s);
    expect(issues.size() == 3, "three issues reported");
    auto s2 = valid_spec();
    s2.vram_footprint_mib = 0;
    expect(torque::bench::validate(s2).size() == 1, "bandwidth without footprint rejected");
}

void test_splitmix_known_answer_and_determinism() {
    // Known answer for seed 0 (first output of the published SplitMix64).
    torque::bench::SplitMix64 rng(0);
    expect(rng.next() == 0xE220A8397B1DCDAFULL, "SplitMix64 seed 0 first output");
    torque::bench::SplitMix64 a(1234);
    torque::bench::SplitMix64 b(1234);
    bool same = true;
    for (int i = 0; i < 1000; ++i) {
        same = same && (a.below(17) == b.below(17));
    }
    expect(same, "same seed gives same sequence");
    torque::bench::SplitMix64 c(7);
    bool in_range = true;
    for (int i = 0; i < 10'000; ++i) {
        in_range = in_range && c.below(3) < 3;
    }
    expect(in_range, "below() stays in range");
}

void test_intent_round_trip() {
    using torque::bench::SceneIntent;
    for (const auto intent : {SceneIntent::CpuBound, SceneIntent::GpuBound,
                              SceneIntent::MemoryBound, SceneIntent::Mixed}) {
        const auto parsed = torque::bench::parse_intent(torque::bench::to_string(intent));
        expect(parsed.has_value() && *parsed == intent, "intent round-trips");
    }
    expect(!torque::bench::parse_intent("fast").has_value(), "unknown intent rejected");
}

void test_cpu_work_spends_at_least_the_requested_time() {
    const auto t0 = std::chrono::steady_clock::now();
    const std::uint64_t a = torque::bench::spend_cpu(2000, 7);
    const auto us = std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now() - t0).count();
    expect(us >= 2000, "spend_cpu waits at least the requested microseconds");
    expect(a != 7, "hash is mixed");
    expect(torque::bench::spend_cpu(0, 7) == torque::bench::spend_cpu(0, 7), "zero work is deterministic");
}

}  // namespace

int main() {
    test_cpu_work_spends_at_least_the_requested_time();
    test_valid_spec_has_no_issues();
    test_invalid_fields_are_reported();
    test_splitmix_known_answer_and_determinism();
    test_intent_round_trip();
    if (g_failures == 0) {
        std::printf("torque_bench_model_tests: all passed\n");
        return 0;
    }
    std::fprintf(stderr, "torque_bench_model_tests: %d failure(s)\n", g_failures);
    return 1;
}

#pragma once

#include <cstdint>

namespace torque::bench {

// Deterministic CPU work for a frame: spins on an integer hash until at least
// `microseconds` of steady-clock time has passed. Returns the hash so the
// compiler cannot elide the loop. Used by CPU-bound bench scenes.
std::uint64_t spend_cpu(std::uint32_t microseconds, std::uint64_t seed) noexcept;

}  // namespace torque::bench

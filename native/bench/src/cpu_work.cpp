#include "torque/bench/cpu_work.hpp"

#include <chrono>
#include <cstdint>

namespace torque::bench {

std::uint64_t spend_cpu(std::uint32_t microseconds, std::uint64_t seed) noexcept {
    using clock = std::chrono::steady_clock;
    const auto deadline = clock::now() + std::chrono::microseconds(microseconds);
    std::uint64_t h = seed;
    do {
        for (int i = 0; i < 256; ++i) {
            h ^= h >> 33U;
            h *= 0xFF51AFD7ED558CCDULL;
            h ^= h >> 33U;
        }
    } while (clock::now() < deadline);
    return h;
}

}  // namespace torque::bench

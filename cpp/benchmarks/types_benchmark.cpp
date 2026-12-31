#include "qe/matching/types.hpp"

#include <chrono>
#include <cstdint>
#include <iostream>

int main() {
  constexpr std::uint64_t iterations = 10'000'000;
  std::uint64_t accepted = 0;
  const auto start = std::chrono::steady_clock::now();
  for (std::uint64_t index = 0; index < iterations; ++index) {
    accepted += qe::matching::QuantityLots::positive(index + 1).has_value() ? 1U : 0U;
  }
  const auto elapsed = std::chrono::duration<double, std::nano>(std::chrono::steady_clock::now() - start).count();
  std::cout << "foundation_quantity_validation iterations=" << iterations
            << " accepted=" << accepted << " ns_per_op=" << elapsed / static_cast<double>(iterations) << '\n';
}

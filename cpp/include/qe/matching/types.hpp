#pragma once

#include <cstdint>
#include <optional>

namespace qe::matching {

// Exact instrument-scaled tick and lot counts.
struct PriceTicks {
  std::int64_t value;
  friend constexpr bool operator==(PriceTicks, PriceTicks) = default;
};

struct QuantityLots {
  std::uint64_t value;

  [[nodiscard]] static constexpr std::optional<QuantityLots> positive(std::uint64_t value) {
    if (value == 0) {
      return std::nullopt;
    }
    return QuantityLots{value};
  }

  friend constexpr bool operator==(QuantityLots, QuantityLots) = default;
};

}  // namespace qe::matching

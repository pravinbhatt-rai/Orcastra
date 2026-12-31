#include "qe/matching/types.hpp"

#include <cstdlib>

int main() {
  using qe::matching::PriceTicks;
  using qe::matching::QuantityLots;

  constexpr PriceTicks price{12345};
  static_assert(price.value == 12345);
  if (QuantityLots::positive(7) != QuantityLots{7}) {
    return EXIT_FAILURE;
  }
  if (QuantityLots::positive(0).has_value()) {
    return EXIT_FAILURE;
  }
  return EXIT_SUCCESS;
}

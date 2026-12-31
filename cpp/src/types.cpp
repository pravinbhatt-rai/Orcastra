#include "qe/matching/types.hpp"

namespace qe::matching {

static_assert(sizeof(PriceTicks) == sizeof(std::int64_t));
static_assert(sizeof(QuantityLots) == sizeof(std::uint64_t));

}  // namespace qe::matching

#pragma once

#include "qe/matching/engine.hpp"
#include <stdexcept>
#include <string>

#define CHECK(expr) do { if (!(expr)) throw std::runtime_error(std::string(__FILE__) + ":" + std::to_string(__LINE__) + " " #expr); } while (false)

namespace test {
using namespace qe::matching;
inline Instrument instrument() { return {1, 1, 1, 2, 3}; }
inline OrderRequest limit(OrderId id, Side side, std::int64_t price, std::uint64_t qty,
                          TimeInForce tif = TimeInForce::Gtc, OwnerId owner = 0) {
  return {id, 1, owner == 0 ? id : owner, side, OrderType::Limit, tif, PriceTicks{price},
          QuantityLots{qty}, 1000 - id % 1000};
}
inline OrderRequest market(OrderId id, Side side, std::uint64_t qty, TimeInForce tif = TimeInForce::Ioc,
                           OwnerId owner = 0) {
  return {id, 1, owner == 0 ? id : owner, side, OrderType::Market, tif, std::nullopt,
          QuantityLots{qty}, 1000 - id % 1000};
}
}  // namespace test

#include "test_support.hpp"
#include <algorithm>
#include <iostream>
#include <random>
#include <sstream>
#include <vector>

using namespace test;

// Deliberately simple independent reference using a sorted flat vector.
class Reference {
 public:
  std::vector<Order> orders;
  std::uint64_t sequence = 0;

  std::vector<Order> side(Side wanted) const {
    std::vector<Order> result;
    for (const auto& o : orders) if (o.request.side == wanted) result.push_back(o);
    std::sort(result.begin(), result.end(), [wanted](const Order& a, const Order& b) {
      if (a.request.price->value == b.request.price->value) return a.sequence < b.sequence;
      return wanted == Side::Buy ? a.request.price->value > b.request.price->value
                                 : a.request.price->value < b.request.price->value;
    });
    return result;
  }

  SubmitResult submit(const OrderRequest& r) {
    auto saved = orders;
    SubmitResult result{{r, r.quantity, sequence + 1, OrderStatus::Resting},
                        RejectReason::None, CancelReason::None, {}};
    auto& taker = result.order;
    while (taker.remaining.value > 0) {
      const auto opposite = side(r.side == Side::Buy ? Side::Sell : Side::Buy);
      if (opposite.empty()) break;
      const auto maker = opposite.front();
      const auto price = maker.request.price->value;
      if (r.type == OrderType::Limit &&
          (r.side == Side::Buy ? price > r.price->value : price < r.price->value)) break;
      if (maker.request.owner == r.owner) {
        result.cancellation = CancelReason::SelfTrade;
        break;
      }
      const auto qty = std::min(maker.remaining.value, taker.remaining.value);
      result.fills.push_back({maker.request.id, r.id, PriceTicks{price}, QuantityLots{qty},
                              r.timestamp, taker.sequence, static_cast<std::uint64_t>(result.fills.size())});
      taker.remaining.value -= qty;
      auto it = std::find_if(orders.begin(), orders.end(), [&](const Order& o) { return o.request.id == maker.request.id; });
      CHECK(it != orders.end());
      it->remaining.value -= qty;
      if (it->remaining.value == 0) orders.erase(it);
      else it->status = OrderStatus::PartiallyFilled;
    }
    if (r.tif == TimeInForce::Fok && taker.remaining.value != 0) {
      orders = std::move(saved);
      return {{r, r.quantity, 0, OrderStatus::Rejected}, RejectReason::FokUnfillable, CancelReason::None, {}};
    }
    ++sequence;
    if (taker.remaining.value == 0) taker.status = OrderStatus::Filled;
    else if (result.cancellation == CancelReason::SelfTrade || r.tif == TimeInForce::Ioc) {
      taker.status = OrderStatus::Cancelled;
      if (result.cancellation == CancelReason::None) result.cancellation = CancelReason::IocRemainder;
    } else {
      taker.status = taker.remaining == r.quantity ? OrderStatus::Resting : OrderStatus::PartiallyFilled;
      orders.push_back(taker);
    }
    return result;
  }

  bool cancel(OrderId id) {
    const auto it = std::find_if(orders.begin(), orders.end(), [id](const Order& o) { return o.request.id == id; });
    if (it == orders.end()) return false;
    orders.erase(it); return true;
  }
};

void same_order(const Order& a, const Order& b) {
  CHECK(a.request.id == b.request.id);
  CHECK(a.remaining == b.remaining);
  CHECK(a.sequence == b.sequence);
  CHECK(a.status == b.status);
}

void same_result(const SubmitResult& a, const SubmitResult& b) {
  same_order(a.order, b.order);
  CHECK(a.rejection == b.rejection);
  CHECK(a.cancellation == b.cancellation);
  CHECK(a.fills.size() == b.fills.size());
  for (std::size_t i = 0; i < a.fills.size(); ++i) {
    const auto& x = a.fills[i]; const auto& y = b.fills[i];
    CHECK(x.maker == y.maker && x.taker == y.taker && x.price == y.price);
    CHECK(x.quantity == y.quantity && x.timestamp == y.timestamp);
    CHECK(x.taker_sequence == y.taker_sequence && x.fill_index == y.fill_index);
  }
}

void run(std::uint64_t seed) {
  MatchingEngine engine(instrument()), replay(instrument());
  Reference reference;
  std::mt19937_64 random(seed);
  for (OrderId id = 1; id <= 3000; ++id) {
    if (random() % 5 == 0) {
      const auto target = random() % id;
      const auto a = engine.cancel(target);
      const auto b = replay.cancel(target);
      const bool expected = reference.cancel(target);
      CHECK(a.order.has_value() == expected && b.order.has_value() == expected);
      if (expected) same_order(*a.order, *b.order);
    } else {
      const auto side = random() % 2 == 0 ? Side::Buy : Side::Sell;
      const auto tif = static_cast<TimeInForce>(random() % 3);
      const auto qty = random() % 20 + 1;
      const auto owner = random() % 12 + 1;
      auto r = (tif != TimeInForce::Gtc && random() % 5 == 0)
          ? market(id, side, qty, tif, owner)
          : limit(id, side, static_cast<std::int64_t>(random() % 21 + 90), qty, tif, owner);
      const auto actual = engine.submit(r);
      same_result(actual, replay.submit(r));
      same_result(actual, reference.submit(r));
      std::uint64_t filled = 0;
      for (const auto& fill : actual.fills) {
        CHECK(fill.quantity.value > 0 && fill.price.value > 0);
        filled += fill.quantity.value;
      }
      CHECK(filled + actual.order.remaining.value == r.quantity.value);
      if (actual.rejection != RejectReason::None) CHECK(actual.fills.empty());
      if (r.tif == TimeInForce::Fok && actual.rejection == RejectReason::None)
        CHECK(actual.order.status == OrderStatus::Filled);
    }
    for (const auto side : {Side::Buy, Side::Sell}) {
      const auto actual = engine.resting(side);
      const auto expected = reference.side(side);
      const auto repeated = replay.resting(side);
      CHECK(actual.size() == expected.size() && actual.size() == repeated.size());
      for (std::size_t i = 0; i < actual.size(); ++i) {
        same_order(actual[i], expected[i]); same_order(actual[i], repeated[i]);
        CHECK(actual[i].remaining.value > 0);
      }
    }
    const auto bids = engine.resting(Side::Buy), asks = engine.resting(Side::Sell);
    if (!bids.empty() && !asks.empty())
      CHECK(bids.front().request.price->value < asks.front().request.price->value);
  }
}

int main() {
  try {
    for (const auto seed : {1ULL, 42ULL, 2026ULL, 987654ULL}) run(seed);
    std::cout << "reference, replay and invariants passed for 12000 commands\n";
  } catch (const std::exception& error) {
    std::cerr << error.what() << '\n'; return 1;
  }
}

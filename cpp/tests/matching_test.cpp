#include "test_support.hpp"
#include <iostream>
#include <limits>

using namespace test;

void fifo_example() {
  MatchingEngine engine(instrument());
  CHECK(engine.submit(limit(1, Side::Buy, 100, 5)).order.status == OrderStatus::Resting);
  CHECK(engine.submit(limit(2, Side::Buy, 100, 8)).order.status == OrderStatus::Resting);
  CHECK(engine.submit(limit(3, Side::Buy, 99, 10)).order.status == OrderStatus::Resting);
  const auto result = engine.submit(limit(4, Side::Sell, 100, 6));
  CHECK(result.order.status == OrderStatus::Filled);
  CHECK(result.order.remaining.value == 0);
  CHECK(result.fills.size() == 2);
  CHECK(result.fills[0].maker == 1 && result.fills[0].quantity.value == 5);
  CHECK(result.fills[1].maker == 2 && result.fills[1].quantity.value == 1);
  CHECK(result.fills[0].price.value == 100 && result.fills[1].price.value == 100);
  const auto bids = engine.resting(Side::Buy);
  CHECK(bids.size() == 2);
  CHECK(bids[0].request.id == 2 && bids[0].remaining.value == 7);
  CHECK(bids[0].status == OrderStatus::PartiallyFilled);
  CHECK(bids[1].request.id == 3 && bids[1].remaining.value == 10);
  CHECK(engine.cancel(1).error == CancelError::NotResting);
  const auto cancelled = engine.cancel(2);
  CHECK(cancelled.order->remaining.value == 7);
  CHECK(cancelled.order->status == OrderStatus::Cancelled);
  CHECK(engine.resting(Side::Buy).size() == 1);
}

void policies() {
  MatchingEngine e(instrument());
  CHECK(e.submit(limit(1, Side::Sell, 103, 4)).rejection == RejectReason::None);
  CHECK(e.submit(limit(2, Side::Sell, 101, 2)).rejection == RejectReason::None);
  const auto fok = e.submit(limit(3, Side::Buy, 102, 3, TimeInForce::Fok));
  CHECK(fok.rejection == RejectReason::FokUnfillable && fok.fills.empty());
  CHECK(e.resting(Side::Sell).size() == 2);
  const auto ioc = e.submit(limit(4, Side::Buy, 104, 8, TimeInForce::Ioc));
  CHECK(ioc.fills.size() == 2);
  CHECK(ioc.fills[0].maker == 2 && ioc.fills[0].price.value == 101);
  CHECK(ioc.fills[1].maker == 1 && ioc.fills[1].price.value == 103);
  CHECK(ioc.order.status == OrderStatus::Cancelled && ioc.order.remaining.value == 2);
  CHECK(ioc.cancellation == CancelReason::IocRemainder);
  CHECK(e.resting(Side::Buy).empty());
  const auto empty = e.submit(market(5, Side::Sell, 10));
  CHECK(empty.order.status == OrderStatus::Cancelled && empty.order.remaining.value == 10);
  CHECK(e.submit(limit(6, Side::Buy, 100, 3)).rejection == RejectReason::None);
  const auto full = e.submit(market(7, Side::Sell, 3, TimeInForce::Fok));
  CHECK(full.order.status == OrderStatus::Filled && full.fills.size() == 1);
  CHECK(full.fills[0].price.value == 100);
}

void self_trade() {
  MatchingEngine e(instrument());
  CHECK(e.submit(limit(1, Side::Sell, 100, 2, TimeInForce::Gtc, 8)).rejection == RejectReason::None);
  CHECK(e.submit(limit(2, Side::Sell, 100, 3, TimeInForce::Gtc, 9)).rejection == RejectReason::None);
  auto fok = e.submit(limit(3, Side::Buy, 100, 4, TimeInForce::Fok, 9));
  CHECK(fok.rejection == RejectReason::FokUnfillable && fok.fills.empty());
  CHECK(e.resting(Side::Sell)[0].remaining.value == 2);
  auto r = e.submit(limit(4, Side::Buy, 100, 4, TimeInForce::Gtc, 9));
  CHECK(r.fills.size() == 1 && r.fills[0].maker == 1);
  CHECK(r.order.remaining.value == 2 && r.order.status == OrderStatus::Cancelled);
  CHECK(r.cancellation == CancelReason::SelfTrade);
  CHECK(e.resting(Side::Sell)[0].request.id == 2);
  CHECK(e.resting(Side::Buy).empty());
}

void invalid_and_cancel() {
  MatchingEngine e(instrument());
  auto r = limit(1, Side::Buy, 100, 1);
  r.id = 0; CHECK(e.submit(r).rejection == RejectReason::InvalidId);
  r = limit(1, Side::Buy, 100, 1);
  r.instrument = 2; CHECK(e.submit(r).rejection == RejectReason::WrongInstrument);
  r = limit(1, Side::Buy, 0, 1); CHECK(e.submit(r).rejection == RejectReason::InvalidPrice);
  r = limit(1, Side::Buy, 100, 0); CHECK(e.submit(r).rejection == RejectReason::InvalidQuantity);
  r = market(1, Side::Buy, 1, TimeInForce::Gtc); CHECK(e.submit(r).rejection == RejectReason::InvalidTimeInForce);
  r = market(1, Side::Buy, 1); r.price = PriceTicks{1}; CHECK(e.submit(r).rejection == RejectReason::InvalidPrice);
  r = limit(1, Side::Buy, 100, 1); r.side = static_cast<Side>(99);
  CHECK(e.submit(r).rejection == RejectReason::InvalidSide);
  r = limit(1, Side::Buy, 100, 1); r.type = static_cast<OrderType>(99);
  CHECK(e.submit(r).rejection == RejectReason::InvalidType);
  r = limit(1, Side::Buy, 100, 1); r.tif = static_cast<TimeInForce>(99);
  CHECK(e.submit(r).rejection == RejectReason::InvalidTimeInForce);
  CHECK(e.submit(limit(1, Side::Buy, 100, 1)).rejection == RejectReason::None);
  CHECK(e.submit(limit(2, Side::Buy, 100, 2)).rejection == RejectReason::None);
  CHECK(e.submit(limit(3, Side::Buy, 100, 3)).rejection == RejectReason::None);
  CHECK(e.cancel(2).error == CancelError::None);
  CHECK(e.cancel(2).error == CancelError::NotResting);
  CHECK(e.submit(limit(2, Side::Buy, 100, 2)).rejection == RejectReason::DuplicateId);
  const auto hit = e.submit(market(4, Side::Sell, 4));
  CHECK(hit.fills.size() == 2 && hit.fills[0].maker == 1 && hit.fills[1].maker == 3);
  CHECK(e.resting(Side::Buy).empty());
  bool threw = false;
  try { MatchingEngine bad({1, 0, 1, 0, 0}); } catch (const std::invalid_argument&) { threw = true; }
  CHECK(threw);
}

void large_quantities_and_resting() {
  MatchingEngine e(instrument());
  const auto max = std::numeric_limits<std::uint64_t>::max();
  CHECK(e.submit(limit(1, Side::Sell, 100, max - 1)).rejection == RejectReason::None);
  CHECK(e.submit(limit(2, Side::Sell, 101, 1)).rejection == RejectReason::None);
  const auto r = e.submit(limit(3, Side::Buy, 101, max, TimeInForce::Fok));
  CHECK(r.order.status == OrderStatus::Filled && r.fills.size() == 2);
  CHECK(e.submit(limit(4, Side::Sell, 105, 2)).rejection == RejectReason::None);
  const auto partial = e.submit(limit(5, Side::Buy, 105, 5));
  CHECK(partial.order.status == OrderStatus::PartiallyFilled && partial.order.remaining.value == 3);
  CHECK(e.resting(Side::Buy)[0].remaining.value == 3);
}

int main() {
  try {
    fifo_example(); policies(); self_trade(); invalid_and_cancel(); large_quantities_and_resting();
    std::cout << "matching unit tests passed\n";
  } catch (const std::exception& error) {
    std::cerr << error.what() << '\n'; return 1;
  }
}

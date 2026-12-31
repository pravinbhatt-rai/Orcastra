#include "qe/matching/engine.hpp"

#include <algorithm>
#include <functional>
#include <iterator>
#include <limits>
#include <list>
#include <map>
#include <stdexcept>
#include <unordered_map>
#include <unordered_set>
#include <utility>

namespace qe::matching {

struct MatchingEngine::Impl {
  using OrderQueue = std::list<Order>;
  struct PriceLevel { OrderQueue orders; };
  using Bids = std::map<std::int64_t, PriceLevel, std::greater<>>;
  using Asks = std::map<std::int64_t, PriceLevel>;
  struct OrderBook {
    Bids bids;
    Asks asks;
  };
  struct Location {
    Side side;
    std::int64_t price;
    OrderQueue::iterator order;
  };

  explicit Impl(Instrument value) : instrument(value) {
    if (value.id == 0 || value.price_tick_units == 0 || value.quantity_lot_units == 0) {
      throw std::invalid_argument("instrument ID, tick and lot sizes must be positive");
    }
  }

  Instrument instrument;
  OrderBook book;
  std::unordered_map<OrderId, Location> index;
  // Accepted IDs remain reserved for the lifetime of this engine.
  std::unordered_set<OrderId> seen;
  std::uint64_t sequence = 0;

  [[nodiscard]] RejectReason validate(const OrderRequest& r) const {
    if (r.id == 0 || r.owner == 0) return RejectReason::InvalidId;
    if (r.instrument != instrument.id) return RejectReason::WrongInstrument;
    if (r.side != Side::Buy && r.side != Side::Sell) return RejectReason::InvalidSide;
    if (r.type != OrderType::Market && r.type != OrderType::Limit) return RejectReason::InvalidType;
    if (r.tif != TimeInForce::Gtc && r.tif != TimeInForce::Ioc && r.tif != TimeInForce::Fok)
      return RejectReason::InvalidTimeInForce;
    if (r.type == OrderType::Market && r.tif == TimeInForce::Gtc)
      return RejectReason::InvalidTimeInForce;
    if ((r.type == OrderType::Limit && (!r.price || r.price->value <= 0)) ||
        (r.type == OrderType::Market && r.price)) return RejectReason::InvalidPrice;
    if (r.quantity.value == 0) return RejectReason::InvalidQuantity;
    if (seen.contains(r.id)) return RejectReason::DuplicateId;
    if (sequence == std::numeric_limits<std::uint64_t>::max()) return RejectReason::SequenceExhausted;
    return RejectReason::None;
  }

  static bool crosses(const OrderRequest& taker, std::int64_t maker_price) {
    if (taker.type == OrderType::Market) return true;
    return taker.side == Side::Buy ? taker.price->value >= maker_price
                                   : taker.price->value <= maker_price;
  }

  template <typename Levels>
  static bool can_fill(const OrderRequest& r, const Levels& levels) {
    auto remaining = r.quantity.value;
    for (const auto& [price, level] : levels) {
      if (!crosses(r, price)) break;
      for (const auto& maker : level.orders) {
        if (maker.request.owner == r.owner) return false;
        if (maker.remaining.value >= remaining) return true;
        remaining -= maker.remaining.value;
      }
    }
    return false;
  }

  template <typename Levels>
  void match(SubmitResult& result, Levels& levels) {
    auto& taker = result.order;
    while (taker.remaining.value != 0 && !levels.empty()) {
      auto level = levels.begin();
      if (!crosses(taker.request, level->first)) break;
      auto& maker = level->second.orders.front();
      if (maker.request.owner == taker.request.owner) {
        result.cancellation = CancelReason::SelfTrade;
        break;
      }
      const auto quantity = std::min(taker.remaining.value, maker.remaining.value);
      result.fills.push_back(Fill{maker.request.id, taker.request.id, PriceTicks{level->first},
                                  QuantityLots{quantity}, taker.request.timestamp, taker.sequence,
                                  static_cast<std::uint64_t>(result.fills.size())});
      taker.remaining.value -= quantity;
      maker.remaining.value -= quantity;
      if (maker.remaining.value == 0) {
        index.erase(maker.request.id);
        level->second.orders.pop_front();
        if (level->second.orders.empty()) levels.erase(level);
      } else {
        maker.status = OrderStatus::PartiallyFilled;
      }
    }
  }

  template <typename Levels>
  void rest(Order& order, Levels& levels) {
    auto& queue = levels[order.request.price->value].orders;
    queue.push_back(order);
    index.emplace(order.request.id, Location{order.request.side, order.request.price->value,
                                             std::prev(queue.end())});
  }

  template <typename Levels>
  static void erase_order(Levels& levels, const Location& location) {
    auto level = levels.find(location.price);
    level->second.orders.erase(location.order);
    if (level->second.orders.empty()) levels.erase(level);
  }
};

MatchingEngine::MatchingEngine(Instrument instrument) : impl_(std::make_unique<Impl>(instrument)) {}
MatchingEngine::~MatchingEngine() = default;

const Instrument& MatchingEngine::instrument() const noexcept { return impl_->instrument; }

SubmitResult MatchingEngine::submit(const OrderRequest& request) {
  SubmitResult result{Order{request, request.quantity, 0, OrderStatus::Rejected},
                      impl_->validate(request), CancelReason::None, {}};
  if (result.rejection != RejectReason::None) return result;
  if (request.tif == TimeInForce::Fok &&
      !(request.side == Side::Buy ? Impl::can_fill(request, impl_->book.asks)
                                 : Impl::can_fill(request, impl_->book.bids))) {
    result.rejection = RejectReason::FokUnfillable;
    return result;
  }

  impl_->seen.insert(request.id);
  result.order.sequence = ++impl_->sequence;
  if (request.side == Side::Buy) impl_->match(result, impl_->book.asks);
  else impl_->match(result, impl_->book.bids);

  auto& order = result.order;
  if (order.remaining.value == 0) {
    order.status = OrderStatus::Filled;
  } else if (result.cancellation == CancelReason::SelfTrade || request.tif != TimeInForce::Gtc) {
    order.status = OrderStatus::Cancelled;
    if (result.cancellation == CancelReason::None) result.cancellation = CancelReason::IocRemainder;
  } else {
    order.status = order.remaining.value == request.quantity.value ? OrderStatus::Resting
                                                                 : OrderStatus::PartiallyFilled;
    if (request.side == Side::Buy) impl_->rest(order, impl_->book.bids);
    else impl_->rest(order, impl_->book.asks);
  }
  return result;
}

CancelResult MatchingEngine::cancel(OrderId id) {
  auto found = impl_->index.find(id);
  if (found == impl_->index.end()) return {std::nullopt, CancelError::NotResting};
  const auto location = found->second;
  auto order = *location.order;
  order.status = OrderStatus::Cancelled;
  if (location.side == Side::Buy) Impl::erase_order(impl_->book.bids, location);
  else Impl::erase_order(impl_->book.asks, location);
  impl_->index.erase(found);
  return {order, CancelError::None};
}

std::vector<Order> MatchingEngine::resting(Side side) const {
  std::vector<Order> orders;
  const auto append = [&orders](const auto& levels) {
    for (const auto& [price, level] : levels) {
      static_cast<void>(price);
      orders.insert(orders.end(), level.orders.begin(), level.orders.end());
    }
  };
  if (side == Side::Buy) append(impl_->book.bids);
  else if (side == Side::Sell) append(impl_->book.asks);
  else throw std::invalid_argument("invalid side");
  return orders;
}

}  // namespace qe::matching

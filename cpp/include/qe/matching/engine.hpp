#pragma once

#include "qe/matching/types.hpp"

#include <cstdint>
#include <memory>
#include <optional>
#include <vector>

namespace qe::matching {

using OrderId = std::uint64_t;
using InstrumentId = std::uint64_t;
using OwnerId = std::uint64_t;
using Timestamp = std::uint64_t;  // Caller-supplied nanoseconds, informational.

enum class Side { Buy, Sell };
enum class OrderType { Market, Limit };
enum class TimeInForce { Gtc, Ioc, Fok };
enum class OrderStatus { Resting, PartiallyFilled, Filled, Cancelled, Rejected };
enum class RejectReason {
  None, InvalidId, WrongInstrument, InvalidSide, InvalidType, InvalidTimeInForce,
  InvalidPrice, InvalidQuantity, DuplicateId, FokUnfillable, SequenceExhausted
};
enum class CancelReason { None, User, IocRemainder, SelfTrade };
enum class CancelError { None, NotResting };

struct Instrument {
  InstrumentId id;
  // One tick/lot equals these decimal units at the corresponding scale.
  std::uint64_t price_tick_units;
  std::uint64_t quantity_lot_units;
  std::uint8_t price_scale;
  std::uint8_t quantity_scale;
};

struct OrderRequest {
  OrderId id;
  InstrumentId instrument;
  OwnerId owner;
  Side side;
  OrderType type;
  TimeInForce tif;
  std::optional<PriceTicks> price;
  QuantityLots quantity;
  Timestamp timestamp;
};

struct Order {
  OrderRequest request;
  QuantityLots remaining;
  std::uint64_t sequence;
  OrderStatus status;
};

struct Fill {
  OrderId maker;
  OrderId taker;
  PriceTicks price;
  QuantityLots quantity;
  Timestamp timestamp;
  std::uint64_t taker_sequence;
  std::uint64_t fill_index;
};

struct SubmitResult {
  Order order;
  RejectReason rejection;
  CancelReason cancellation;
  std::vector<Fill> fills;
};

struct CancelResult {
  std::optional<Order> order;
  CancelError error;
};

// One synchronous, single-writer book per instrument. Calls define acceptance
// order. Timestamps never determine priority. No network or live routing.
class MatchingEngine {
 public:
  explicit MatchingEngine(Instrument instrument);
  ~MatchingEngine();
  MatchingEngine(const MatchingEngine&) = delete;
  MatchingEngine& operator=(const MatchingEngine&) = delete;

  [[nodiscard]] SubmitResult submit(const OrderRequest& request);
  [[nodiscard]] CancelResult cancel(OrderId id);
  // Resting orders in best-price, then FIFO order.
  [[nodiscard]] std::vector<Order> resting(Side side) const;
  [[nodiscard]] const Instrument& instrument() const noexcept;

 private:
  struct Impl;
  std::unique_ptr<Impl> impl_;
};

}  // namespace qe::matching

#include "qe/matching/engine.hpp"
#include <cstdint>
#include <new>

using namespace qe::matching;
struct SimResult { SubmitResult value; };
struct SimFill { std::uint64_t maker, taker; std::int64_t price; std::uint64_t quantity; };

extern "C" {
void* qes_new() noexcept {
  try { return new MatchingEngine({1, 1, 1, 0, 0}); } catch (...) { return nullptr; }
}
void qes_free(void* engine) noexcept { delete static_cast<MatchingEngine*>(engine); }
void* qes_submit(void* engine, std::uint64_t id, std::uint64_t owner, int side,
                 int type, std::int64_t price, std::uint64_t qty, std::uint64_t time) noexcept {
  try {
    OrderRequest request{id, 1, owner, side == 0 ? Side::Buy : Side::Sell,
      type == 0 ? OrderType::Market : OrderType::Limit,
      type == 0 ? TimeInForce::Ioc : TimeInForce::Gtc,
      type == 0 ? std::nullopt : std::optional<PriceTicks>(PriceTicks{price}),
      QuantityLots{qty}, time};
    return new SimResult{static_cast<MatchingEngine*>(engine)->submit(request)};
  } catch (...) { return nullptr; }
}
int qes_canceled(const void* result) noexcept {
  return static_cast<const SimResult*>(result)->value.order.status == OrderStatus::Cancelled;
}
int qes_rejected(const void* result) noexcept {
  return static_cast<const SimResult*>(result)->value.rejection != RejectReason::None;
}
std::uint64_t qes_fill_count(const void* result) noexcept {
  return static_cast<std::uint64_t>(static_cast<const SimResult*>(result)->value.fills.size());
}
SimFill qes_fill(const void* result, std::uint64_t index) noexcept {
  const auto& f = static_cast<const SimResult*>(result)->value.fills[static_cast<std::size_t>(index)];
  return {f.maker, f.taker, f.price.value, f.quantity.value};
}
void qes_result_free(void* result) noexcept { delete static_cast<SimResult*>(result); }
int qes_cancel(void* engine, std::uint64_t id) noexcept {
  try { return static_cast<MatchingEngine*>(engine)->cancel(id).error == CancelError::None; }
  catch (...) { return -1; }
}
}

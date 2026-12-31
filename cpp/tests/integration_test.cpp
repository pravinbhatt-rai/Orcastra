#include "test_support.hpp"
#include <iostream>
#include <vector>

using namespace test;

struct Command {
  std::optional<OrderRequest> order;
  OrderId cancel_id;
};

std::vector<Fill> replay(MatchingEngine& engine, const std::vector<Command>& commands) {
  std::vector<Fill> fills;
  for (const auto& command : commands) {
    if (command.order) {
      const auto result = engine.submit(*command.order);
      CHECK(result.rejection == RejectReason::None);
      fills.insert(fills.end(), result.fills.begin(), result.fills.end());
    } else {
      CHECK(engine.cancel(command.cancel_id).error == CancelError::None);
    }
  }
  return fills;
}

int main() {
  try {
    const std::vector<Command> commands = {
      {limit(1, Side::Sell, 102, 5), 0},
      {limit(2, Side::Sell, 102, 8), 0},
      {limit(3, Side::Sell, 103, 4), 0},
      {market(4, Side::Buy, 6), 0},
      {std::nullopt, 2},
      {limit(5, Side::Buy, 103, 4, TimeInForce::Fok), 0}
    };
    MatchingEngine first(instrument()), second(instrument());
    const auto a = replay(first, commands);
    const auto b = replay(second, commands);
    CHECK(a.size() == 3 && b.size() == a.size());
    CHECK(a[0].maker == 1 && a[0].quantity.value == 5);
    CHECK(a[1].maker == 2 && a[1].quantity.value == 1);
    CHECK(a[2].maker == 3 && a[2].price.value == 103);
    for (std::size_t i = 0; i < a.size(); ++i) {
      CHECK(a[i].maker == b[i].maker && a[i].taker == b[i].taker);
      CHECK(a[i].quantity == b[i].quantity && a[i].price == b[i].price);
      CHECK(a[i].taker_sequence == b[i].taker_sequence && a[i].fill_index == b[i].fill_index);
    }
    CHECK(first.resting(Side::Buy).empty() && first.resting(Side::Sell).empty());
    CHECK(second.resting(Side::Buy).empty() && second.resting(Side::Sell).empty());
    std::cout << "matching integration replay passed\n";
  } catch (const std::exception& error) {
    std::cerr << error.what() << '\n'; return 1;
  }
}

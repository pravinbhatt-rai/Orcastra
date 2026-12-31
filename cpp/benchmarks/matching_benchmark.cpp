#include "qe/matching/engine.hpp"
#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <iostream>
#include <numeric>
#include <stdexcept>
#include <vector>

using namespace qe::matching;
using Clock = std::chrono::steady_clock;

struct Counts {
  std::uint64_t orders = 0;
  std::uint64_t matches = 0;
};

Counts workload(std::uint64_t cycles, std::vector<double>* latency) {
  MatchingEngine engine({1, 1, 1, 2, 3});
  Counts counts;
  const auto submit = [&](const OrderRequest& request) {
    const auto start = latency ? Clock::now() : Clock::time_point{};
    auto result = engine.submit(request);
    if (latency) {
      latency->push_back(std::chrono::duration<double, std::nano>(Clock::now() - start).count());
    }
    if (result.rejection != RejectReason::None) throw std::runtime_error("unexpected rejection");
    ++counts.orders;
    counts.matches += static_cast<std::uint64_t>(result.fills.size());
  };
  for (std::uint64_t i = 0; i < cycles; ++i) {
    const auto id = 2 * i + 1;
    submit({id, 1, 1, Side::Sell, OrderType::Limit, TimeInForce::Gtc, PriceTicks{100}, QuantityLots{10}, i});
    submit({id + 1, 1, 2, Side::Buy, OrderType::Market, TimeInForce::Ioc, std::nullopt, QuantityLots{10}, i});
  }
  return counts;
}

int main() {
  constexpr std::uint64_t cycles = 100'000;
  static_cast<void>(workload(1'000, nullptr));
  const auto start = Clock::now();
  const auto counts = workload(cycles, nullptr);
  const auto seconds = std::chrono::duration<double>(Clock::now() - start).count();
  if (counts.orders != 2 * cycles || counts.matches != cycles) return 1;
  std::vector<double> samples;
  samples.reserve(2 * cycles);
  const auto sampled = workload(cycles, &samples);
  if (sampled.matches != cycles || samples.size() != 2 * cycles) return 1;
  const auto average = std::accumulate(samples.begin(), samples.end(), 0.0) / static_cast<double>(samples.size());
  std::sort(samples.begin(), samples.end());
  const auto percentile = [&](double p) {
    const auto rank = static_cast<std::size_t>(std::ceil(p * static_cast<double>(samples.size())));
    return samples[rank - 1];
  };
  std::cout << "cycles=" << cycles << " orders=" << counts.orders << " matches=" << counts.matches
            << " throughput_seconds=" << seconds << " orders_per_sec=" << static_cast<double>(counts.orders) / seconds
            << " matches_per_sec=" << static_cast<double>(counts.matches) / seconds << '\n'
            << "latency_ns average=" << average << " p50=" << percentile(0.50) << " p95=" << percentile(0.95)
            << " p99=" << percentile(0.99) << " p99.9=" << percentile(0.999) << '\n';
}

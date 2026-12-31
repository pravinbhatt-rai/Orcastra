use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Quote {
    pub bid_price: i64,
    pub bid_quantity: u64,
    pub ask_price: i64,
    pub ask_quantity: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BookMetrics {
    /// Prices are expressed in the book's integer price units.
    pub spread: Option<f64>,
    pub relative_spread: Option<f64>,
    pub midprice: Option<f64>,
    pub weighted_midprice: Option<f64>,
    pub microprice: Option<f64>,
    pub l1_imbalance: Option<f64>,
    pub depth_imbalance: Option<f64>,
    pub bid_depth: u128,
    pub ask_depth: u128,
    pub bid_concentration: Option<f64>,
    pub ask_concentration: Option<f64>,
    pub volume_weighted_pressure: Option<f64>,
    pub last_ofi: Option<i128>,
    pub cumulative_ofi: Option<i128>,
}

pub struct BookView<'a> {
    pub(crate) bids: &'a BTreeMap<i64, u64>,
    pub(crate) asks: &'a BTreeMap<i64, u64>,
    pub(crate) last_ofi: Option<i128>,
    pub(crate) cumulative_ofi: Option<i128>,
}

pub(crate) fn quote(bids: &BTreeMap<i64, u64>, asks: &BTreeMap<i64, u64>) -> Option<Quote> {
    let (&bid_price, &bid_quantity) = bids.last_key_value()?;
    let (&ask_price, &ask_quantity) = asks.first_key_value()?;
    Some(Quote {
        bid_price,
        bid_quantity,
        ask_price,
        ask_quantity,
    })
}

pub(crate) fn ofi(previous: Quote, current: Quote) -> i128 {
    let mut flow = 0_i128;
    if current.bid_price >= previous.bid_price {
        flow += i128::from(current.bid_quantity);
    }
    if current.bid_price <= previous.bid_price {
        flow -= i128::from(previous.bid_quantity);
    }
    if current.ask_price <= previous.ask_price {
        flow -= i128::from(current.ask_quantity);
    }
    if current.ask_price >= previous.ask_price {
        flow += i128::from(previous.ask_quantity);
    }
    flow
}

impl BookView<'_> {
    pub fn best_bid(&self) -> Option<(i64, u64)> {
        self.bids.last_key_value().map(|(&p, &q)| (p, q))
    }

    pub fn best_ask(&self) -> Option<(i64, u64)> {
        self.asks.first_key_value().map(|(&p, &q)| (p, q))
    }

    pub fn quote(&self) -> Option<Quote> {
        quote(self.bids, self.asks)
    }

    pub fn bid_levels(&self, count: usize) -> impl Iterator<Item = (i64, u64)> + '_ {
        self.bids.iter().rev().take(count).map(|(&p, &q)| (p, q))
    }

    pub fn ask_levels(&self, count: usize) -> impl Iterator<Item = (i64, u64)> + '_ {
        self.asks.iter().take(count).map(|(&p, &q)| (p, q))
    }

    /// Depth is the sum of quantities in the nearest `levels` price levels.
    pub fn depth(&self, levels: usize) -> (u128, u128) {
        (
            self.bid_levels(levels).map(|(_, q)| u128::from(q)).sum(),
            self.ask_levels(levels).map(|(_, q)| u128::from(q)).sum(),
        )
    }

    pub fn total_depth(&self) -> (u128, u128) {
        self.depth(usize::MAX)
    }

    /// Concentration is the fraction of the selected depth at the nearest
    /// `concentration_levels` levels, independently for each side.
    pub fn metrics(&self, levels: usize, concentration_levels: usize) -> BookMetrics {
        let (bid_depth, ask_depth) = self.depth(levels);
        let (near_bid, near_ask) = self.depth(levels.min(concentration_levels));
        let ratio = |numerator: f64, denominator: f64| {
            if denominator > 0.0 {
                Some(numerator / denominator)
            } else {
                None
            }
        };
        let imbalance = |bid: f64, ask: f64| ratio(bid - ask, bid + ask);
        let mut bid_value = 0.0;
        let mut ask_value = 0.0;
        for (price, qty) in self.bid_levels(levels) {
            bid_value += price as f64 * qty as f64;
        }
        for (price, qty) in self.ask_levels(levels) {
            ask_value += price as f64 * qty as f64;
        }
        let (spread, relative_spread, midprice, weighted_midprice, microprice, l1_imbalance) =
            if let Some(q) = self.quote() {
                let b = q.bid_price as f64;
                let a = q.ask_price as f64;
                let qb = q.bid_quantity as f64;
                let qa = q.ask_quantity as f64;
                let mid = (b + a) / 2.0;
                let spread = (q.ask_price - q.bid_price) as f64;
                (
                    Some(spread),
                    ratio(spread, mid),
                    Some(mid),
                    ratio(b * qb + a * qa, qb + qa),
                    ratio(a * qb + b * qa, qb + qa),
                    imbalance(qb, qa),
                )
            } else {
                (None, None, None, None, None, None)
            };
        BookMetrics {
            spread,
            relative_spread,
            midprice,
            weighted_midprice,
            microprice,
            l1_imbalance,
            depth_imbalance: imbalance(bid_depth as f64, ask_depth as f64),
            bid_depth,
            ask_depth,
            bid_concentration: ratio(near_bid as f64, bid_depth as f64),
            ask_concentration: ratio(near_ask as f64, ask_depth as f64),
            volume_weighted_pressure: imbalance(bid_value, ask_value),
            last_ofi: self.last_ofi,
            cumulative_ofi: self.cumulative_ofi,
        }
    }
}

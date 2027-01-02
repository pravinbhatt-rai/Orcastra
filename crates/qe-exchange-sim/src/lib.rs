//! Deterministic, virtual-time exchange simulation. No network connections.
mod matching;
mod oms_delivery;
use matching::Engine;
pub use oms_delivery::{DeliveryOutcome, OmsDelivery};
use qe_oms::Side;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use thiserror::Error;

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub execution_delay_ms: u64,
    pub acknowledgement_delay_ms: u64,
    pub maker_fee_bps: u32,
    pub taker_fee_bps: u32,
    /// Consumed lots shift the next market quote by one tick per this amount.
    pub impact_lots_per_tick: u64,
    pub depth_levels: u32,
    pub level_step_ticks: i64,
    pub seed: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            execution_delay_ms: 0,
            acknowledgement_delay_ms: 0,
            maker_fee_bps: 0,
            taker_fee_bps: 5,
            impact_lots_per_tick: 1000,
            depth_levels: 3,
            level_step_ticks: 1,
            seed: 1,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    pub id: u64,
    pub owner: u64,
    pub side: Side,
    /// None is a market IOC. Limit orders rest until canceled.
    pub price: Option<i64>,
    pub quantity: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Market {
    pub bid: i64,
    pub ask: i64,
    pub bid_quantity: u64,
    pub ask_quantity: u64,
    /// Uniform integer jitter in [-volatility_ticks, +volatility_ticks].
    pub volatility_ticks: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Fault {
    None,
    Reject,
    RateLimit,
    Unavailable,
    Disconnect { duration_ms: u64 },
    DelayAck { extra_ms: u64 },
    DuplicateAck,
    OutOfOrder { extra_ms: u64 },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    Market(Market),
    Submit { order: Order, fault: Fault },
    Cancel { id: u64, fault: Fault },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExchangeError {
    RateLimited,
    Unavailable,
    Disconnected,
    UnknownOrder,
    Duplicate,
    Invalid,
    Rejected,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Report {
    Accepted {
        id: u64,
    },
    Rejected {
        id: u64,
        reason: ExchangeError,
    },
    Fill {
        id: u64,
        fill_id: String,
        price: i64,
        quantity: u64,
        #[serde(with = "i128_string")]
        fee_units: i128,
        slippage_ticks: i64,
    },
    Canceled {
        id: u64,
    },
    Error {
        id: u64,
        error: ExchangeError,
    },
}

impl Report {
    pub fn order_id(&self) -> u64 {
        match self {
            Self::Accepted { id }
            | Self::Rejected { id, .. }
            | Self::Fill { id, .. }
            | Self::Canceled { id }
            | Self::Error { id, .. } => *id,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub at_ms: u64,
    pub report: Report,
}

#[derive(Debug, Error)]
pub enum SimError {
    #[error("invalid simulator configuration or command")]
    Invalid,
    #[error("virtual time or sequence overflow")]
    Overflow,
    #[error("matching engine failed; discard this simulator")]
    Engine,
}

#[derive(Clone)]
struct Metadata {
    engine_id: u64,
    side: Side,
    reference: i64,
}

enum Action {
    Command(Command),
    Deliver(Report),
}

pub struct Simulator {
    config: Config,
    engine: Engine,
    now: u64,
    sequence: u64,
    next_engine_id: u64,
    next_fill_id: u64,
    rng: u64,
    queue: BTreeMap<(u64, u64), Action>,
    orders: HashMap<u64, Metadata>,
    clients: HashMap<u64, u64>,
    seen: HashSet<u64>,
    synthetic: Vec<u64>,
    quote: Option<(i64, i64)>,
    buy_consumed: u64,
    sell_consumed: u64,
    disconnected_until: u64,
}

impl Simulator {
    pub fn new(config: Config) -> Result<Self, SimError> {
        if config.maker_fee_bps > 10_000
            || config.taker_fee_bps > 10_000
            || config.impact_lots_per_tick == 0
            || config.depth_levels == 0
            || config.depth_levels > 1000
            || config.level_step_ticks <= 0
        {
            return Err(SimError::Invalid);
        }
        let engine = Engine::new().ok_or(SimError::Engine)?;
        let rng = if config.seed == 0 {
            0x9e3779b97f4a7c15
        } else {
            config.seed
        };
        Ok(Self {
            config,
            engine,
            now: 0,
            sequence: 0,
            next_engine_id: 1,
            next_fill_id: 1,
            rng,
            queue: BTreeMap::new(),
            orders: HashMap::new(),
            clients: HashMap::new(),
            seen: HashSet::new(),
            synthetic: vec![],
            quote: None,
            buy_consumed: 0,
            sell_consumed: 0,
            disconnected_until: 0,
        })
    }

    fn enqueue(&mut self, at: u64, action: Action) -> Result<(), SimError> {
        self.sequence = self.sequence.checked_add(1).ok_or(SimError::Overflow)?;
        self.queue.insert((at, self.sequence), action);
        Ok(())
    }

    /// Schedule inputs in caller order. Commands execute after the configured delay.
    pub fn schedule(&mut self, at_ms: u64, command: Command) -> Result<(), SimError> {
        if at_ms < self.now {
            return Err(SimError::Invalid);
        }
        let delay = if matches!(command, Command::Market(_)) {
            0
        } else {
            self.config.execution_delay_ms
        };
        self.enqueue(
            at_ms.checked_add(delay).ok_or(SimError::Overflow)?,
            Action::Command(command),
        )
    }

    pub fn now_ms(&self) -> u64 {
        self.now
    }

    pub fn next_event_time(&self) -> Option<u64> {
        self.queue.first_key_value().map(|((at, _), _)| *at)
    }

    /// Advance virtual time and return deliveries in deterministic time/FIFO order.
    pub fn advance(&mut self, to_ms: u64) -> Result<Vec<Delivery>, SimError> {
        if to_ms < self.now {
            return Err(SimError::Invalid);
        }
        let mut deliveries = Vec::new();
        while self
            .queue
            .first_key_value()
            .is_some_and(|((at, _), _)| *at <= to_ms)
        {
            let ((at, _), action) = self.queue.pop_first().ok_or(SimError::Engine)?;
            self.now = at;
            match action {
                Action::Command(command) => self.execute(command)?,
                Action::Deliver(report) => deliveries.push(Delivery { at_ms: at, report }),
            }
        }
        self.now = to_ms;
        Ok(deliveries)
    }

    fn emit(&mut self, delay: u64, report: Report) -> Result<(), SimError> {
        self.enqueue(
            self.now.checked_add(delay).ok_or(SimError::Overflow)?,
            Action::Deliver(report),
        )
    }

    fn engine_id(&mut self) -> Result<u64, SimError> {
        let id = self.next_engine_id;
        self.next_engine_id = id.checked_add(1).ok_or(SimError::Overflow)?;
        Ok(id)
    }

    fn random(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    fn fault(&mut self, fault: &Fault) -> Result<Option<ExchangeError>, SimError> {
        if self.now < self.disconnected_until {
            return Ok(Some(ExchangeError::Disconnected));
        }
        Ok(match fault {
            Fault::RateLimit => Some(ExchangeError::RateLimited),
            Fault::Unavailable => Some(ExchangeError::Unavailable),
            Fault::Disconnect { duration_ms } => {
                self.disconnected_until = self
                    .now
                    .checked_add(*duration_ms)
                    .ok_or(SimError::Overflow)?;
                Some(ExchangeError::Disconnected)
            }
            _ => None,
        })
    }

    fn execute(&mut self, command: Command) -> Result<(), SimError> {
        match command {
            Command::Market(market) => self.market(market),
            Command::Submit { order, fault } => self.submit(order, fault),
            Command::Cancel { id, fault } => {
                if let Some(error) = self.fault(&fault)? {
                    return self.emit(0, Report::Error { id, error });
                }
                if fault == Fault::Reject {
                    return self.emit(
                        0,
                        Report::Error {
                            id,
                            error: ExchangeError::Rejected,
                        },
                    );
                }
                let Some(meta) = self.orders.get(&id) else {
                    return self.emit(
                        0,
                        Report::Error {
                            id,
                            error: ExchangeError::UnknownOrder,
                        },
                    );
                };
                let engine_id = meta.engine_id;
                match self.engine.cancel(engine_id) {
                    Some(true) => {
                        let extra = match fault {
                            Fault::DelayAck { extra_ms } | Fault::OutOfOrder { extra_ms } => {
                                extra_ms
                            }
                            _ => 0,
                        };
                        let delay = self
                            .config
                            .acknowledgement_delay_ms
                            .checked_add(extra)
                            .ok_or(SimError::Overflow)?;
                        self.emit(delay, Report::Canceled { id })?;
                        if fault == Fault::DuplicateAck {
                            self.emit(delay, Report::Canceled { id })?;
                        }
                        Ok(())
                    }
                    Some(false) => self.emit(
                        0,
                        Report::Error {
                            id,
                            error: ExchangeError::UnknownOrder,
                        },
                    ),
                    None => Err(SimError::Engine),
                }
            }
        }
    }

    fn submit(&mut self, order: Order, fault: Fault) -> Result<(), SimError> {
        let id = order.id;
        if let Some(error) = self.fault(&fault)? {
            return self.emit(0, Report::Error { id, error });
        }
        if id == 0
            || order.owner == 0
            || order.owner == u64::MAX
            || order.quantity == 0
            || order.quantity > i64::MAX as u64
            || order.price.is_some_and(|p| p <= 0)
        {
            return self.emit(
                0,
                Report::Rejected {
                    id,
                    reason: ExchangeError::Invalid,
                },
            );
        }
        if !self.seen.insert(id) {
            return self.emit(
                0,
                Report::Error {
                    id,
                    error: ExchangeError::Duplicate,
                },
            );
        }
        if fault == Fault::Reject {
            return self.emit(
                0,
                Report::Rejected {
                    id,
                    reason: ExchangeError::Rejected,
                },
            );
        }
        let Some((bid, ask)) = self.quote else {
            return self.emit(
                0,
                Report::Error {
                    id,
                    error: ExchangeError::Unavailable,
                },
            );
        };
        let reference = if order.side == Side::Buy { ask } else { bid };
        let engine_id = self.engine_id()?;
        let fills = self
            .engine
            .submit(
                engine_id,
                order.owner + 1,
                order.side == Side::Buy,
                order.price,
                order.quantity,
                self.now,
            )
            .ok_or(SimError::Engine)?;
        let Ok(execution) = fills else {
            return self.emit(
                0,
                Report::Rejected {
                    id,
                    reason: ExchangeError::Rejected,
                },
            );
        };
        self.orders.insert(
            id,
            Metadata {
                engine_id,
                side: order.side,
                reference,
            },
        );
        self.clients.insert(engine_id, id);
        let extra = match fault {
            Fault::DelayAck { extra_ms } | Fault::OutOfOrder { extra_ms } => extra_ms,
            _ => 0,
        };
        let ack_delay = self
            .config
            .acknowledgement_delay_ms
            .checked_add(extra)
            .ok_or(SimError::Overflow)?;
        self.emit(ack_delay, Report::Accepted { id })?;
        if fault == Fault::DuplicateAck {
            self.emit(ack_delay, Report::Accepted { id })?;
        }
        self.record_fills(execution.fills)?;
        if execution.canceled {
            self.emit(0, Report::Canceled { id })?;
        }
        Ok(())
    }

    fn market(&mut self, market: Market) -> Result<(), SimError> {
        if market.bid <= 0
            || market.ask <= market.bid
            || market.volatility_ticks > 1_000_000
            || market.bid_quantity > i64::MAX as u64
            || market.ask_quantity > i64::MAX as u64
        {
            return Err(SimError::Invalid);
        }
        let width = u64::from(market.volatility_ticks) * 2 + 1;
        let jitter = (self.random() % width) as i64 - i64::from(market.volatility_ticks);
        let buy_impact = i64::try_from(self.buy_consumed / self.config.impact_lots_per_tick)
            .map_err(|_| SimError::Overflow)?;
        let sell_impact = i64::try_from(self.sell_consumed / self.config.impact_lots_per_tick)
            .map_err(|_| SimError::Overflow)?;
        let bid = market
            .bid
            .checked_add(jitter)
            .and_then(|v| v.checked_sub(sell_impact))
            .ok_or(SimError::Overflow)?;
        let ask = market
            .ask
            .checked_add(jitter)
            .and_then(|v| v.checked_add(buy_impact))
            .ok_or(SimError::Overflow)?;
        if bid <= 0 || ask <= bid {
            return Err(SimError::Invalid);
        }
        let mut levels = Vec::new();
        for level in 0..self.config.depth_levels {
            let offset = i64::from(level)
                .checked_mul(self.config.level_step_ticks)
                .ok_or(SimError::Overflow)?;
            let bid_level = bid.checked_sub(offset).ok_or(SimError::Overflow)?;
            let ask_level = ask.checked_add(offset).ok_or(SimError::Overflow)?;
            if bid_level <= 0 {
                return Err(SimError::Invalid);
            }
            levels.push((true, bid_level, market.bid_quantity));
            levels.push((false, ask_level, market.ask_quantity));
        }
        for id in self.synthetic.drain(..) {
            self.engine.cancel(id).ok_or(SimError::Engine)?;
        }
        self.quote = Some((bid, ask));
        self.buy_consumed = 0;
        self.sell_consumed = 0;
        for (buy, price, qty) in levels {
            if qty == 0 {
                continue;
            }
            let id = self.engine_id()?;
            let fills = self
                .engine
                .submit(id, 1, buy, Some(price), qty, self.now)
                .ok_or(SimError::Engine)?
                .map_err(|_| SimError::Engine)?;
            self.synthetic.push(id);
            self.record_fills(fills.fills)?;
        }
        Ok(())
    }

    fn record_fills(&mut self, fills: Vec<matching::Fill>) -> Result<(), SimError> {
        for fill in fills {
            let fill_seq = self.next_fill_id;
            self.next_fill_id = fill_seq.checked_add(1).ok_or(SimError::Overflow)?;
            for (engine_id, bps) in [
                (fill.maker, self.config.maker_fee_bps),
                (fill.taker, self.config.taker_fee_bps),
            ] {
                let Some(&id) = self.clients.get(&engine_id) else {
                    continue;
                };
                let meta = &self.orders[&id];
                let notional = i128::from(fill.price) * i128::from(fill.quantity);
                // Round positive fees upward to the next tick-lot unit.
                let fee_units = (notional / 10_000) * i128::from(bps)
                    + ((notional % 10_000) * i128::from(bps) + 9999) / 10_000;
                let slippage_ticks = match meta.side {
                    Side::Buy => fill.price.checked_sub(meta.reference),
                    Side::Sell => meta.reference.checked_sub(fill.price),
                }
                .ok_or(SimError::Overflow)?;
                if engine_id == fill.taker {
                    let consumed = if meta.side == Side::Buy {
                        &mut self.buy_consumed
                    } else {
                        &mut self.sell_consumed
                    };
                    *consumed = consumed
                        .checked_add(fill.quantity)
                        .ok_or(SimError::Overflow)?;
                }
                self.emit(
                    0,
                    Report::Fill {
                        id,
                        fill_id: format!("sim-{fill_seq}-{id}"),
                        price: fill.price,
                        quantity: fill.quantity,
                        fee_units,
                        slippage_ticks,
                    },
                )?;
            }
        }

        Ok(())
    }
}

mod i128_string {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(value: &i128, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&value.to_string())
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<i128, D::Error>
    where
        D: Deserializer<'de>,
    {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}

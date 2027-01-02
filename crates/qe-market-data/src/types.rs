use crate::{decimal, MarketDataError, Result};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstrumentSpec {
    pub symbol: String,
    pub price_scale: u8,
    pub quantity_scale: u8,
    pub tick_size_units: u64,
    pub step_size_units: u64,
}

impl InstrumentSpec {
    pub fn from_exchange_rules(symbol: &str, tick_size: &str, step_size: &str) -> Result<Self> {
        if symbol.is_empty() || !symbol.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err(MarketDataError::InvalidInstrument(format!(
                "unsupported symbol {symbol:?}"
            )));
        }
        let price_scale = decimal::scale_from_decimal(tick_size)?;
        let quantity_scale = decimal::scale_from_decimal(step_size)?;
        let tick_size_units = decimal::decimal_to_units(tick_size, price_scale)?;
        let step_size_units = decimal::decimal_to_units(step_size, quantity_scale)?;
        if tick_size_units == 0 || step_size_units == 0 {
            return Err(MarketDataError::InvalidInstrument(
                "tickSize and stepSize must be positive".into(),
            ));
        }
        Ok(Self {
            symbol: symbol.to_ascii_uppercase(),
            price_scale,
            quantity_scale,
            tick_size_units,
            step_size_units,
        })
    }

    pub fn price_units(&self, value: &str) -> Result<i64> {
        let units = decimal::decimal_to_units(value, self.price_scale)?;
        if units == 0 || units % self.tick_size_units != 0 {
            return Err(MarketDataError::InvalidMessage(format!(
                "price {value:?} is not a positive multiple of tick size for {}",
                self.symbol
            )));
        }
        i64::try_from(units)
            .map_err(|_| MarketDataError::InvalidMessage("price exceeds i64 units".into()))
    }

    pub fn quantity_units(&self, value: &str, allow_zero: bool) -> Result<u64> {
        let units = decimal::decimal_to_units(value, self.quantity_scale)?;
        if (!allow_zero && units == 0) || units % self.step_size_units != 0 {
            return Err(MarketDataError::InvalidMessage(format!(
                "quantity {value:?} is not a permitted lot multiple for {}",
                self.symbol
            )));
        }
        Ok(units)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BookLevel {
    pub price_units: i64,
    pub quantity_units: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Trade {
    pub aggregate_trade_id: u64,
    pub first_trade_id: u64,
    pub last_trade_id: u64,
    pub price_units: i64,
    pub quantity_units: u64,
    pub buyer_is_maker: bool,
    pub aggressor_side: Side,
    pub trade_time_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Ticker {
    pub open_price_units: i64,
    pub high_price_units: i64,
    pub low_price_units: i64,
    pub last_price_units: i64,
    pub base_volume_units: u64,
    pub quote_volume_units: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BestBidAsk {
    pub update_id: u64,
    pub bid_price_units: i64,
    pub bid_quantity_units: u64,
    pub ask_price_units: i64,
    pub ask_quantity_units: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OrderBookSnapshot {
    pub last_update_id: u64,
    pub bids: Vec<BookLevel>,
    pub asks: Vec<BookLevel>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OrderBookIncrementalUpdate {
    pub first_update_id: u64,
    pub final_update_id: u64,
    pub bids: Vec<BookLevel>,
    pub asks: Vec<BookLevel>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event_type", content = "data", rename_all = "snake_case")]
pub enum MarketEventKind {
    Trade(Trade),
    Ticker(Ticker),
    BestBidAsk(BestBidAsk),
    OrderBookSnapshot(OrderBookSnapshot),
    OrderBookIncrementalUpdate(OrderBookIncrementalUpdate),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SequenceStatus {
    NotSequenced,
    Initial,
    InOrder,
    Duplicate,
    Gap,
    SnapshotRecovery,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MarketEvent {
    pub event_id: Uuid,
    pub correlation_id: Uuid,
    pub schema_version: u16,
    pub exchange: String,
    pub instrument_id: String,
    pub event_type: MarketEventKind,
    pub exchange_event_time_ms: Option<i64>,
    pub received_at_unix_ns: u64,
    pub price_scale: u8,
    pub quantity_scale: u8,
    pub sequence_status: SequenceStatus,
}

impl MarketEvent {
    pub fn new(
        exchange: &str,
        instrument: &InstrumentSpec,
        event_type: MarketEventKind,
        exchange_event_time_ms: Option<i64>,
        received_at_unix_ns: u64,
        sequence_status: SequenceStatus,
    ) -> Self {
        let event_id = Uuid::new_v4();
        Self {
            event_id,
            correlation_id: event_id,
            schema_version: 1,
            exchange: exchange.to_owned(),
            instrument_id: instrument.symbol.clone(),
            event_type,
            exchange_event_time_ms,
            received_at_unix_ns,
            price_scale: instrument.price_scale,
            quantity_scale: instrument.quantity_scale,
            sequence_status,
        }
    }
}

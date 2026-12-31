use qe_market_data::{
    binance::BinanceSpot,
    types::{MarketEventKind, SequenceStatus, Side},
    InstrumentSpec,
};

fn adapter() -> BinanceSpot {
    let spec = InstrumentSpec::from_exchange_rules("BNBBTC", "0.00000100", "0.00100000").unwrap();
    BinanceSpot::new(vec![spec]).unwrap()
}

#[test]
fn parses_documented_trade_and_preserves_timestamps_and_precision() {
    let event = adapter()
        .normalize(include_str!("fixtures/agg_trade.json"), 123)
        .unwrap();
    assert_eq!(event.exchange, "binance_spot");
    assert_eq!(event.instrument_id, "BNBBTC");
    assert_eq!(event.exchange_event_time_ms, Some(1672515782136));
    assert_eq!(event.received_at_unix_ns, 123);
    match event.event_type {
        MarketEventKind::Trade(trade) => {
            assert_eq!(trade.price_units, 100_000);
            assert_eq!(trade.quantity_units, 10_000_000_000);
            assert_eq!(trade.aggressor_side, Side::Sell);
            assert_eq!(trade.trade_time_ms, 1672515782136);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn parses_depth_and_book_ticker_without_inventing_timestamps() {
    let adapter = adapter();
    let depth = adapter
        .normalize(include_str!("fixtures/depth.json"), 42)
        .unwrap();
    match depth.event_type {
        MarketEventKind::OrderBookIncrementalUpdate(update) => {
            assert_eq!((update.first_update_id, update.final_update_id), (157, 160));
            assert_eq!(update.asks[0].quantity_units, 0);
        }
        other => panic!("unexpected {other:?}"),
    }
    let bbo = adapter
        .normalize(include_str!("fixtures/book_ticker.json"), 42)
        .unwrap();
    assert_eq!(bbo.exchange_event_time_ms, None);
    assert_eq!(bbo.sequence_status, SequenceStatus::NotSequenced);
    assert!(matches!(bbo.event_type, MarketEventKind::BestBidAsk(_)));
}

#[test]
fn rejects_malformed_mismatched_and_unrepresentable_messages() {
    let adapter = adapter();
    for input in [
        "{",
        "{}",
        r#"{"stream":"other@bookTicker","data":{"u":1,"s":"BNBBTC","b":"0.0024","B":"10","a":"0.0026","A":"12"}}"#,
    ] {
        assert!(adapter.normalize(input, 0).is_err());
    }
    let invalid = include_str!("fixtures/agg_trade.json").replace("0.001", "0.001000001");
    assert!(adapter.normalize(&invalid, 0).is_err());
}

#[test]
fn normalizes_rolling_ticker_with_separate_quote_volume_scale() {
    let input = r#"{"stream":"bnbbtc@ticker","data":{"e":"24hrTicker","E":1672515782136,"s":"BNBBTC","o":"0.0024","h":"0.0026","l":"0.0023","c":"0.0025","v":"10.00000000","q":"0.12345678"}}"#;
    let event = adapter().normalize(input, 123).unwrap();
    assert_eq!((event.price_scale, event.quantity_scale), (8, 8));
    match event.event_type {
        MarketEventKind::Ticker(ticker) => {
            assert_eq!(ticker.last_price_units, 250_000);
            assert_eq!(ticker.quote_volume_units, 12_345_678);
        }
        other => panic!("unexpected {other:?}"),
    }
}

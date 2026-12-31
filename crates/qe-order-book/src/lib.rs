//! Aggregated L2 books. Prices and quantities remain exact integer units.
mod book;
mod metrics;

pub use book::{ApplyOutcome, BookError, BookKey, BookManager, BookState, OrderBook, Side};
pub use metrics::{BookMetrics, BookView, Quote};

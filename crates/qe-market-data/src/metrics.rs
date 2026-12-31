use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MetricsSnapshot {
    pub received_messages: u64,
    pub parsed_messages: u64,
    pub invalid_messages: u64,
    pub reconnect_count: u64,
    pub data_gaps: u64,
    pub duplicates: u64,
    pub processing_errors: u64,
    pub processing_latency_total_ns: u64,
    pub processing_latency_max_ns: u64,
}

#[derive(Clone, Default)]
pub struct MarketDataMetrics {
    inner: Arc<MetricCounters>,
}

#[derive(Default)]
struct MetricCounters {
    received_messages: AtomicU64,
    parsed_messages: AtomicU64,
    invalid_messages: AtomicU64,
    reconnect_count: AtomicU64,
    data_gaps: AtomicU64,
    duplicates: AtomicU64,
    processing_errors: AtomicU64,
    processing_latency_total_ns: AtomicU64,
    processing_latency_max_ns: AtomicU64,
}

impl MarketDataMetrics {
    pub fn message_received(&self) {
        self.inner.received_messages.fetch_add(1, Ordering::Relaxed);
    }

    pub fn message_parsed(&self) {
        self.inner.parsed_messages.fetch_add(1, Ordering::Relaxed);
    }

    pub fn invalid_message(&self) {
        self.inner.invalid_messages.fetch_add(1, Ordering::Relaxed);
        self.processing_error();
    }

    pub fn reconnected(&self) {
        self.inner.reconnect_count.fetch_add(1, Ordering::Relaxed);
    }

    pub fn data_gap(&self) {
        self.inner.data_gaps.fetch_add(1, Ordering::Relaxed);
    }

    pub fn duplicate(&self) {
        self.inner.duplicates.fetch_add(1, Ordering::Relaxed);
    }

    pub fn processing_error(&self) {
        self.inner.processing_errors.fetch_add(1, Ordering::Relaxed);
    }

    pub fn processing_latency(&self, nanos: u64) {
        self.inner
            .processing_latency_total_ns
            .fetch_add(nanos, Ordering::Relaxed);
        self.inner
            .processing_latency_max_ns
            .fetch_max(nanos, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> MetricsSnapshot {
        let load = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        MetricsSnapshot {
            received_messages: load(&self.inner.received_messages),
            parsed_messages: load(&self.inner.parsed_messages),
            invalid_messages: load(&self.inner.invalid_messages),
            reconnect_count: load(&self.inner.reconnect_count),
            data_gaps: load(&self.inner.data_gaps),
            duplicates: load(&self.inner.duplicates),
            processing_errors: load(&self.inner.processing_errors),
            processing_latency_total_ns: load(&self.inner.processing_latency_total_ns),
            processing_latency_max_ns: load(&self.inner.processing_latency_max_ns),
        }
    }
}

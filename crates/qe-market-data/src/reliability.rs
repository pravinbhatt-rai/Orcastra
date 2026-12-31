#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SequenceDecision {
    Initial,
    InOrder,
    Duplicate,
    Gap { expected: u64, received: u64 },
}

#[derive(Clone, Debug, Default)]
pub struct SequenceTracker {
    previous_final: Option<u64>,
}

impl SequenceTracker {
    pub fn seeded(last_update_id: u64) -> Self {
        Self {
            previous_final: Some(last_update_id),
        }
    }

    pub fn previous_final(&self) -> Option<u64> {
        self.previous_final
    }

    pub fn observe_single(&mut self, sequence: u64) -> SequenceDecision {
        self.observe_range(sequence, sequence)
    }

    /// Accepts overlapping diff ranges as contiguous when they cover the next
    /// expected update ID; detecting a gap does not apply or reconstruct a book.
    pub fn observe_range(&mut self, first: u64, final_id: u64) -> SequenceDecision {
        if first > final_id {
            return SequenceDecision::Gap {
                expected: self
                    .previous_final
                    .map_or(first, |last| last.saturating_add(1)),
                received: first,
            };
        }
        let Some(previous) = self.previous_final else {
            self.previous_final = Some(final_id);
            return SequenceDecision::Initial;
        };
        if final_id <= previous {
            return SequenceDecision::Duplicate;
        }
        let expected = previous.saturating_add(1);
        if first > expected {
            self.previous_final = Some(final_id);
            return SequenceDecision::Gap {
                expected,
                received: first,
            };
        }
        self.previous_final = Some(final_id);
        SequenceDecision::InOrder
    }
}

#[derive(Clone, Debug)]
pub struct ExponentialBackoff {
    initial: std::time::Duration,
    maximum: std::time::Duration,
    next: std::time::Duration,
}

impl ExponentialBackoff {
    pub fn new(initial: std::time::Duration, maximum: std::time::Duration) -> Self {
        let initial = initial.min(maximum);
        Self {
            initial,
            maximum,
            next: initial,
        }
    }

    pub fn reset(&mut self) {
        self.next = self.initial;
    }

    pub fn next_delay(&mut self) -> std::time::Duration {
        let delay = self.next;
        self.next = self.next.saturating_mul(2).min(self.maximum);
        delay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_duplicates_and_sequence_gaps() {
        let mut tracker = SequenceTracker::seeded(10);
        assert_eq!(tracker.observe_single(10), SequenceDecision::Duplicate);
        assert_eq!(tracker.observe_single(11), SequenceDecision::InOrder);
        assert_eq!(
            tracker.observe_single(14),
            SequenceDecision::Gap {
                expected: 12,
                received: 14
            }
        );
    }

    #[test]
    fn accepts_overlapping_depth_ranges_that_cover_next_id() {
        let mut tracker = SequenceTracker::seeded(10);
        assert_eq!(tracker.observe_range(9, 12), SequenceDecision::InOrder);
    }

    #[test]
    fn reconnect_delay_is_exponential_and_bounded() {
        let mut backoff = ExponentialBackoff::new(
            std::time::Duration::from_millis(10),
            std::time::Duration::from_millis(40),
        );
        assert_eq!(backoff.next_delay().as_millis(), 10);
        assert_eq!(backoff.next_delay().as_millis(), 20);
        assert_eq!(backoff.next_delay().as_millis(), 40);
        assert_eq!(backoff.next_delay().as_millis(), 40);
        backoff.reset();
        assert_eq!(backoff.next_delay().as_millis(), 10);
    }
}

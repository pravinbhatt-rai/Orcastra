from datetime import datetime, timezone

import pytest

from qe_analytics import summarize_events
from qe_analytics.reporting import summary_dict


def test_summarizes_event_sources_and_time_range() -> None:
    summary = summarize_events(
        [
            {"source": "feed-a", "observed_at": "2026-12-31T00:00:02Z"},
            {"source": "feed-b", "observed_at": "2026-12-31T00:00:01+00:00"},
            {"source": "feed-a", "observed_at": "2026-12-31T00:00:03Z"},
        ]
    )
    assert summary.event_count == 3
    assert summary.counts_by_source == {"feed-a": 2, "feed-b": 1}
    assert summary.first_observed_at == datetime(2026, 12, 31, 0, 0, 1, tzinfo=timezone.utc)
    assert summary.last_observed_at == datetime(2026, 12, 31, 0, 0, 3, tzinfo=timezone.utc)
    assert summary_dict(summary)["event_count"] == 3


@pytest.mark.parametrize(
    "event, message",
    [
        ({"observed_at": "2026-12-31T00:00:00Z"}, "source"),
        ({"source": "feed", "observed_at": "not-a-time"}, "invalid"),
        ({"source": "feed", "observed_at": "2026-12-31T00:00:00"}, "timezone"),
    ],
)
def test_rejects_invalid_event_envelopes(event: dict[str, str], message: str) -> None:
    with pytest.raises(ValueError, match=message):
        summarize_events([event])


def test_empty_replay_has_no_time_range() -> None:
    summary = summarize_events([])
    assert summary.event_count == 0
    assert summary.first_observed_at is None
    assert summary.last_observed_at is None

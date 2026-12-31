"""Deterministic summaries for newline-delimited event exports."""

from collections import Counter
from dataclasses import dataclass
from datetime import datetime
from typing import Any, Iterable, Mapping


@dataclass(frozen=True)
class ReplaySummary:
    event_count: int
    counts_by_source: dict[str, int]
    first_observed_at: datetime | None
    last_observed_at: datetime | None


def summarize_events(events: Iterable[Mapping[str, Any]]) -> ReplaySummary:
    """Summarize envelope metadata without changing or simulating event state."""
    sources: Counter[str] = Counter()
    first_observed_at: datetime | None = None
    last_observed_at: datetime | None = None
    for index, event in enumerate(events, start=1):
        source = event.get("source")
        observed_at = event.get("observed_at")
        if not isinstance(source, str) or not source:
            raise ValueError(f"event {index}: source must be a non-empty string")
        if not isinstance(observed_at, str):
            raise ValueError(f"event {index}: observed_at must be an RFC3339 string")
        try:
            timestamp = datetime.fromisoformat(observed_at.replace("Z", "+00:00"))
        except ValueError as error:
            raise ValueError(f"event {index}: invalid observed_at timestamp") from error
        if timestamp.tzinfo is None:
            raise ValueError(f"event {index}: observed_at must include a timezone")
        sources[source] += 1
        if first_observed_at is None or timestamp < first_observed_at:
            first_observed_at = timestamp
        if last_observed_at is None or timestamp > last_observed_at:
            last_observed_at = timestamp

    return ReplaySummary(
        event_count=sum(sources.values()),
        counts_by_source=dict(sorted(sources.items())),
        first_observed_at=first_observed_at,
        last_observed_at=last_observed_at,
    )

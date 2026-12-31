"""JSON-friendly rendering of replay summaries."""

from dataclasses import asdict

from qe_analytics.replay_analysis import ReplaySummary


def summary_dict(summary: ReplaySummary) -> dict[str, object]:
    result = asdict(summary)
    for key in ("first_observed_at", "last_observed_at"):
        if result[key] is not None:
            result[key] = result[key].isoformat()
    return result

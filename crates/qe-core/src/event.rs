use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Runtime mode is carried explicitly so simulated/replayed events cannot be
/// mistaken for paper or live activity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    Simulation,
    Replay,
    Paper,
    Live,
}

/// Versioned metadata shared by event contracts. Payload schemas remain owned
/// by the event that embeds this envelope.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub event_id: Uuid,
    pub schema_version: u16,
    pub occurred_at: String,
    pub observed_at: String,
    pub source: String,
    pub correlation_id: Uuid,
    pub causation_id: Option<Uuid>,
    pub idempotency_key: Option<String>,
    pub mode: ExecutionMode,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_envelope_round_trips_as_json() {
        let envelope = EventEnvelope {
            event_id: Uuid::parse_str("7e5b6e91-2f4a-48a9-a207-86bf6f283a10").unwrap(),
            schema_version: 1,
            occurred_at: "2026-12-31T00:00:00Z".into(),
            observed_at: "2026-12-31T00:00:01Z".into(),
            source: "unit-test".into(),
            correlation_id: Uuid::parse_str("4ebac6f4-6bf4-42bd-8433-cfd9e5f1735c").unwrap(),
            causation_id: None,
            idempotency_key: Some("idem-1".into()),
            mode: ExecutionMode::Simulation,
        };

        let encoded = serde_json::to_string(&envelope).expect("serialize envelope");
        let decoded: EventEnvelope = serde_json::from_str(&encoded).expect("deserialize envelope");
        assert_eq!(decoded, envelope);
        assert!(encoded.contains("\"mode\":\"simulation\""));
    }
}

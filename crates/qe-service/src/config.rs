use axum::http::HeaderValue;
use serde::Deserialize;
use std::{env, net::SocketAddr, path::Path};
use thiserror::Error;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub log_level: String,
    pub mode: RuntimeMode,
    pub database_url: Option<String>,
    pub supabase_db_url: Option<String>,
    pub supabase_migrator_db_url: Option<String>,
    pub supabase_url: Option<String>,
    pub supabase_publishable_key: Option<String>,
    pub cors_origin: Option<String>,
    pub paper: Option<PaperSettings>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PaperSettings {
    pub symbol: String,
    pub book_stale_after_ms: u64,
    pub readiness_timeout_secs: u64,
    pub event_capacity: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeMode {
    Simulation,
    Replay,
    Paper,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("could not read config file: {0}")]
    Read(#[from] std::io::Error),
    #[error("invalid TOML configuration: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid configuration: {0}")]
    Invalid(String),
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let raw = std::fs::read_to_string(path)?;
        let mut config: Self = toml::from_str(&raw)?;

        if let Ok(value) = env::var("QE_BIND_ADDR") {
            config.bind_addr = value.parse().map_err(|_| {
                ConfigError::Invalid("QE_BIND_ADDR must be a valid socket address".into())
            })?;
        }
        if let Ok(value) = env::var("QE_LOG_LEVEL") {
            config.log_level = value;
        }
        if let Ok(value) = env::var("QE_MODE") {
            config.mode = match value.as_str() {
                "simulation" => RuntimeMode::Simulation,
                "replay" => RuntimeMode::Replay,
                "paper" => RuntimeMode::Paper,
                _ => {
                    return Err(ConfigError::Invalid(
                        "QE_MODE must be simulation, replay, or paper".into(),
                    ))
                }
            };
        }
        if let Ok(value) = env::var("QE_DATABASE_URL") {
            config.database_url = Some(value);
        }
        if let Ok(value) = env::var("SUPABASE_DB_URL") {
            config.supabase_db_url = Some(value);
        }
        if let Ok(value) = env::var("SUPABASE_MIGRATOR_DB_URL") {
            config.supabase_migrator_db_url = Some(value);
        }
        if let Ok(value) = env::var("SUPABASE_URL") {
            config.supabase_url = Some(value);
        }
        if let Ok(value) = env::var("SUPABASE_PUBLISHABLE_KEY") {
            config.supabase_publishable_key = Some(value);
        }
        if let Ok(value) = env::var("QE_CORS_ORIGIN") {
            config.cors_origin = Some(value);
        }

        config.validate()?;
        Ok(config)
    }

    pub fn from_toml(raw: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(raw)?;
        config.validate()?;
        Ok(config)
    }

    pub fn database_url(&self) -> Result<&str, ConfigError> {
        let (name, value, require_tls) = if let Some(value) = self.supabase_db_url.as_deref() {
            ("SUPABASE_DB_URL", value, true)
        } else {
            (
                "database_url",
                self.database_url
                    .as_deref()
                    .ok_or_else(|| ConfigError::Invalid("database_url is required".into()))?,
                false,
            )
        };
        validate_database_url(name, value, require_tls)?;
        Ok(value)
    }

    pub fn migration_database_url(&self) -> Result<&str, ConfigError> {
        if let Some(value) = self.supabase_migrator_db_url.as_deref() {
            validate_database_url("SUPABASE_MIGRATOR_DB_URL", value, true)?;
            Ok(value)
        } else {
            self.database_url()
        }
    }

    pub fn supabase_auth(&self) -> Result<(&str, &str), ConfigError> {
        let url = self.supabase_url.as_deref().ok_or_else(|| {
            ConfigError::Invalid("SUPABASE_URL is required for API authentication".into())
        })?;
        let key = self.supabase_publishable_key.as_deref().ok_or_else(|| {
            ConfigError::Invalid(
                "SUPABASE_PUBLISHABLE_KEY is required for API authentication".into(),
            )
        })?;
        Ok((url, key))
    }

    pub fn cors_origin(&self) -> Result<HeaderValue, ConfigError> {
        let value = self
            .cors_origin
            .as_deref()
            .ok_or_else(|| ConfigError::Invalid("QE_CORS_ORIGIN is required".into()))?;
        value
            .parse::<HeaderValue>()
            .map_err(|_| ConfigError::Invalid("QE_CORS_ORIGIN must be a valid origin".into()))
    }

    fn validate(&self) -> Result<(), ConfigError> {
        if self.mode == RuntimeMode::Paper {
            let paper = self.paper.as_ref().ok_or_else(|| {
                ConfigError::Invalid("paper settings are required when QE_MODE=paper".into())
            })?;
            if paper.symbol.is_empty()
                || paper.symbol.len() > 20
                || !paper
                    .symbol
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() && !byte.is_ascii_lowercase())
                || !(100..=60_000).contains(&paper.book_stale_after_ms)
                || !(1..=300).contains(&paper.readiness_timeout_secs)
                || !(16..=16_384).contains(&paper.event_capacity)
            {
                return Err(ConfigError::Invalid(
                    "paper symbol, freshness, readiness timeout, or event capacity is invalid"
                        .into(),
                ));
            }
        }
        if !matches!(
            self.log_level.to_ascii_lowercase().as_str(),
            "trace" | "debug" | "info" | "warn" | "error"
        ) {
            return Err(ConfigError::Invalid(
                "log_level must be trace, debug, info, warn, or error".into(),
            ));
        }
        if self.supabase_url.is_some() != self.supabase_publishable_key.is_some() {
            return Err(ConfigError::Invalid(
                "SUPABASE_URL and SUPABASE_PUBLISHABLE_KEY must be configured together".into(),
            ));
        }
        if self.supabase_migrator_db_url.is_some() != self.supabase_db_url.is_some() {
            return Err(ConfigError::Invalid(
                "SUPABASE_DB_URL and SUPABASE_MIGRATOR_DB_URL must be configured together".into(),
            ));
        }
        if self
            .supabase_publishable_key
            .as_deref()
            .is_some_and(|key| key.trim().is_empty())
        {
            return Err(ConfigError::Invalid(
                "SUPABASE_PUBLISHABLE_KEY must not be empty".into(),
            ));
        }
        if let Some(value) = &self.supabase_url {
            let parsed = url::Url::parse(value).map_err(|_| {
                ConfigError::Invalid("SUPABASE_URL must be a valid HTTP(S) URL".into())
            })?;
            let loopback = match parsed.host() {
                Some(url::Host::Domain(host)) => host == "localhost",
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            };
            let local_http = parsed.scheme() == "http" && loopback;
            if (parsed.scheme() != "https" && !local_http)
                || parsed.host_str().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.path() != "/"
                || parsed.query().is_some()
                || parsed.fragment().is_some()
            {
                return Err(ConfigError::Invalid(
                    "SUPABASE_URL must use HTTPS (HTTP is allowed only for localhost)".into(),
                ));
            }
        }
        if let Some(value) = &self.cors_origin {
            let parsed = url::Url::parse(value).map_err(|_| {
                ConfigError::Invalid("QE_CORS_ORIGIN must be a valid HTTP(S) origin".into())
            })?;
            let loopback = match parsed.host() {
                Some(url::Host::Domain(host)) => host == "localhost",
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            };
            let local_http = parsed.scheme() == "http" && loopback;
            if (parsed.scheme() != "https" && !local_http)
                || parsed.host_str().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.path() != "/"
                || parsed.query().is_some()
                || parsed.fragment().is_some()
            {
                return Err(ConfigError::Invalid(
                    "QE_CORS_ORIGIN must be an HTTPS origin (HTTP is allowed only for localhost)"
                        .into(),
                ));
            }
        }
        self.database_url()?;
        self.migration_database_url()?;
        Ok(())
    }
}

fn validate_database_url(name: &str, value: &str, require_tls: bool) -> Result<(), ConfigError> {
    let parsed = url::Url::parse(value)
        .map_err(|_| ConfigError::Invalid(format!("{name} must be a valid PostgreSQL URL")))?;
    if !matches!(parsed.scheme(), "postgres" | "postgresql")
        || parsed.host_str().is_none()
        || parsed.path().trim_matches('/').is_empty()
    {
        return Err(ConfigError::Invalid(format!(
            "{name} must use postgres or postgresql and include a host and database"
        )));
    }
    if require_tls {
        let ssl_modes: Vec<_> = parsed
            .query_pairs()
            .filter(|(key, _)| key == "sslmode")
            .map(|(_, value)| value.into_owned())
            .collect();
        if ssl_modes.len() != 1 || !matches!(ssl_modes[0].as_str(), "require" | "verify-full") {
            return Err(ConfigError::Invalid(format!(
                "{name} must specify exactly one sslmode=require or sslmode=verify-full"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"
bind_addr = "127.0.0.1:8080"
log_level = "info"
mode = "simulation"
database_url = "postgres://qe:qe_dev_only@localhost/quant_execution_engine"
"#;

    #[test]
    fn accepts_valid_configuration() {
        let config = Config::from_toml(VALID).expect("valid configuration");
        assert_eq!(config.bind_addr.port(), 8080);
        assert_eq!(config.mode, RuntimeMode::Simulation);
    }

    #[test]
    fn rejects_invalid_log_level() {
        let invalid = VALID.replace("info", "verbose");
        let error = Config::from_toml(&invalid).expect_err("invalid log level must fail");
        assert!(error.to_string().contains("log_level"));
    }

    #[test]
    fn rejects_live_mode_from_configuration() {
        let invalid = VALID.replace("simulation", "live");
        let error =
            Config::from_toml(&invalid).expect_err("live mode is unavailable in foundation");
        assert!(error.to_string().contains("unknown variant"));
    }

    #[test]
    fn rejects_paper_mode_until_service_orchestration_is_available() {
        let invalid = VALID.replace("simulation", "paper");
        let error =
            Config::from_toml(&invalid).expect_err("paper mode requires explicit runtime settings");
        assert!(error.to_string().contains("paper settings"));
    }

    #[test]
    fn accepts_configured_paper_mode_and_rejects_unsafe_symbols() {
        let paper = format!(
            "{VALID}\nmode = \"paper\"\n[paper]\nsymbol = \"BTCUSDT\"\nbook_stale_after_ms = 5000\nreadiness_timeout_secs = 30\nevent_capacity = 1024\n"
        )
        .replace("mode = \"simulation\"\n", "");
        let config = Config::from_toml(&paper).expect("paper configuration is valid");
        assert_eq!(config.mode, RuntimeMode::Paper);
        let invalid = paper.replace("BTCUSDT", "BTC/USDT");
        assert!(Config::from_toml(&invalid).is_err());
    }

    #[test]
    fn rejects_unknown_configuration_keys() {
        let invalid = format!("{VALID}\nlive_trading_enabled = true\n");
        assert!(Config::from_toml(&invalid).is_err());
    }

    #[test]
    fn requires_database_host_and_name() {
        for invalid in [
            VALID.replace(
                "postgres://qe:qe_dev_only@localhost/quant_execution_engine",
                "postgres://localhost",
            ),
            VALID.replace(
                "postgres://qe:qe_dev_only@localhost/quant_execution_engine",
                "postgres:///",
            ),
            VALID
                .lines()
                .filter(|line| !line.starts_with("database_url"))
                .collect::<Vec<_>>()
                .join("\n"),
        ] {
            assert!(Config::from_toml(&invalid).is_err());
        }
    }

    #[test]
    fn rejects_non_postgres_database_urls() {
        let invalid = VALID.replace(
            "postgres://qe:qe_dev_only@localhost/quant_execution_engine",
            "http://localhost/database",
        );
        let error = Config::from_toml(&invalid).expect_err("database URL scheme must be checked");
        assert!(error.to_string().contains("postgres"));
    }

    #[test]
    fn requires_supabase_url_and_publishable_key_together() {
        let mut config = Config::from_toml(VALID).expect("valid base configuration");
        config.supabase_url = Some("https://project.supabase.co".into());
        assert!(config.validate().is_err());

        config.supabase_publishable_key = Some("sb_publishable_test".into());
        config
            .validate()
            .expect("complete Supabase Auth configuration");
        assert_eq!(
            config.supabase_auth().unwrap(),
            ("https://project.supabase.co", "sb_publishable_test")
        );
    }

    #[test]
    fn requires_separate_tls_database_urls_for_supabase() {
        let mut config = Config::from_toml(VALID).expect("valid base configuration");
        config.supabase_db_url = Some(
            "postgresql://qe_service:placeholder@db.example.supabase.co/postgres?sslmode=require"
                .into(),
        );
        assert!(config.validate().is_err());

        config.supabase_migrator_db_url = Some(
            "postgresql://qe_migrator:placeholder@db.example.supabase.co/postgres?sslmode=verify-full"
                .into(),
        );
        config
            .validate()
            .expect("both Supabase database roles are configured");
        assert_eq!(
            config.database_url().unwrap(),
            config.supabase_db_url.as_deref().unwrap()
        );
        assert_eq!(
            config.migration_database_url().unwrap(),
            config.supabase_migrator_db_url.as_deref().unwrap()
        );

        config.supabase_db_url =
            Some("postgresql://qe_service:placeholder@db.example.supabase.co/postgres".into());
        assert!(
            config.validate().is_err(),
            "hosted connections must use TLS"
        );
        config.supabase_db_url = Some(
            "postgresql://qe_service:placeholder@db.example.supabase.co/postgres?sslmode=require&sslmode=disable"
                .into(),
        );
        assert!(
            config.validate().is_err(),
            "conflicting TLS modes are invalid"
        );
    }

    #[test]
    fn rejects_insecure_non_local_supabase_urls() {
        let mut config = Config::from_toml(VALID).expect("valid base configuration");
        config.supabase_url = Some("http://project.supabase.co".into());
        config.supabase_publishable_key = Some("sb_publishable_test".into());
        assert!(config.validate().is_err());
    }

    #[test]
    fn requires_cors_origin_to_be_an_exact_origin() {
        let mut config = Config::from_toml(VALID).expect("valid base configuration");
        config.cors_origin = Some("https://dashboard.example.com/path".into());
        assert!(config.validate().is_err());

        config.cors_origin = Some("https://dashboard.example.com".into());
        config.validate().expect("valid HTTPS origin");
        assert_eq!(
            config.cors_origin().unwrap().to_str().unwrap(),
            "https://dashboard.example.com"
        );
    }
}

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
            config.mode = toml::from_str(&format!("\"{value}\""))?;
        }
        if let Ok(value) = env::var("QE_DATABASE_URL") {
            config.database_url = Some(value);
        }

        config.validate()?;
        Ok(config)
    }

    pub fn from_toml(raw: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(raw)?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        if !matches!(
            self.log_level.to_ascii_lowercase().as_str(),
            "trace" | "debug" | "info" | "warn" | "error"
        ) {
            return Err(ConfigError::Invalid(
                "log_level must be trace, debug, info, warn, or error".into(),
            ));
        }
        if let Some(database_url) = self.database_url.as_deref() {
            if !(database_url.starts_with("postgres://")
                || database_url.starts_with("postgresql://"))
            {
                return Err(ConfigError::Invalid(
                    "database_url must use the postgres or postgresql scheme".into(),
                ));
            }
        }
        Ok(())
    }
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
    fn rejects_unknown_configuration_keys() {
        let invalid = format!("{VALID}\nlive_trading_enabled = true\n");
        assert!(Config::from_toml(&invalid).is_err());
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
}

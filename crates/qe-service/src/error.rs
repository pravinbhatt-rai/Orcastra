use thiserror::Error;

#[derive(Debug, Error)]
pub enum ServiceError {
    #[error(transparent)]
    Config(#[from] crate::config::ConfigError),
    #[error("configuration error: {0}")]
    Configuration(String),
    #[error("failed to bind service listener: {0}")]
    Bind(#[from] std::io::Error),
}

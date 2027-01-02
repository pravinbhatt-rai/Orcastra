use thiserror::Error;

#[derive(Debug, Error)]
pub enum ServiceError {
    #[error(transparent)]
    Config(#[from] crate::config::ConfigError),
    #[error("configuration error: {0}")]
    Configuration(String),
    #[error("OMS initialization failed: {0}")]
    Oms(#[from] qe_oms::OmsError),
    #[error("Supabase authentication initialization failed: {0}")]
    Auth(#[from] crate::auth::AuthInitError),
    #[error("HTTP listener failed: {0}")]
    Bind(#[from] std::io::Error),
    #[error("paper runtime failed: {0}")]
    Paper(#[from] qe_paper::PaperError),
}

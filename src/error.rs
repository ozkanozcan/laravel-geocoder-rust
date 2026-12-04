//! Typed errors for queries, providers, caching and dumpers.

/// Result type used across the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong while geocoding.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A coordinate, query or argument is not valid.
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    /// The provider cannot answer this kind of query (for example an address query sent to an IP provider).
    #[error("provider [{provider}] does not support this operation: {message}")]
    UnsupportedOperation {
        /// Name of the provider.
        provider: String,
        /// What is not supported.
        message: String,
    },
    /// A provider or the client is not configured correctly (missing key, unknown provider name, ...).
    #[error("geocoder configuration error: {0}")]
    Config(String),
    /// The provider rejected the credentials (HTTP 401 or 403, `REQUEST_DENIED`).
    #[error("provider [{0}] rejected the credentials")]
    InvalidCredentials(String),
    /// The provider's quota or rate limit is exhausted (HTTP 402 or 429, `OVER_QUERY_LIMIT`).
    #[error("provider [{0}] quota or rate limit exceeded")]
    QuotaExceeded(String),
    /// A provider answered with an error.
    #[error("provider [{provider}] answered with an error: {message}")]
    Service {
        /// Name of the provider.
        provider: String,
        /// The provider's message. Never contains credentials.
        message: String,
    },
    /// The request never produced an answer (connection, timeout, TLS, invalid body).
    ///
    /// The request URL is stripped from the error because it carries the API key.
    #[error("geocoder request failed: {0}")]
    Http(#[source] reqwest::Error),
    /// Every provider of a chain failed.
    #[error("every provider in the chain failed: {0}")]
    ChainFailed(String),
    /// No provider with this name is registered.
    #[error("provider [{0}] is not registered")]
    ProviderNotFound(String),
    /// There is no provider to ask.
    #[error("no geocoding provider is registered")]
    NoProvider,
    /// The dumper name is not one of the supported formats.
    #[error("The dumper specified ('{0}') is invalid. Valid dumpers are: geojson, gpx, kml, wkb, wkt.")]
    InvalidDumper(String),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(error.without_url())
    }
}

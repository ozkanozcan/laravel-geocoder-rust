//! The [`Provider`] trait and the helpers the HTTP providers share.

use std::time::Duration;

use reqwest::RequestBuilder;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::cache::BoxFuture;
use crate::error::{Error, Result};
use crate::model::Address;
use crate::query::{GeocodeQuery, ReverseQuery};

/// A geocoding backend.
///
/// An empty result list means "I do not know this place"; a [`crate::ChainProvider`] then asks the
/// next provider.
pub trait Provider: Send + Sync {
    /// The provider's name, as used in configuration, [`crate::Geocoder::using`] and
    /// [`Address::provided_by`].
    fn name(&self) -> &str;

    /// Geocode a text.
    fn geocode<'a>(&'a self, query: &'a GeocodeQuery) -> BoxFuture<'a, Result<Vec<Address>>>;

    /// Reverse geocode a position.
    fn reverse<'a>(&'a self, query: &'a ReverseQuery) -> BoxFuture<'a, Result<Vec<Address>>>;
}

/// Options shared by the HTTP providers.
#[derive(Debug, Clone)]
pub struct HttpOptions {
    /// Total request timeout.
    pub timeout: Duration,
    /// Connect timeout.
    pub connect_timeout: Duration,
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(5),
        }
    }
}

pub(crate) fn http_client(options: &HttpOptions, user_agent: Option<&str>) -> Result<reqwest::Client> {
    crate::tls::install();

    let default_agent = concat!("laravel-geocoder/", env!("CARGO_PKG_VERSION"));

    reqwest::Client::builder()
        .timeout(options.timeout)
        .connect_timeout(options.connect_timeout)
        .user_agent(user_agent.unwrap_or(default_agent))
        .build()
        .map_err(|error| Error::Config(error.without_url().to_string()))
}

/// Send a request and parse the JSON body, mapping HTTP statuses to typed errors.
///
/// The request URL (which carries the key) never ends up in an error.
pub(crate) async fn fetch_json<T: DeserializeOwned>(provider: &str, request: RequestBuilder) -> Result<T> {
    let response = request.send().await?;
    let status = response.status();

    match status.as_u16() {
        401 | 403 => return Err(Error::InvalidCredentials(provider.to_owned())),
        402 | 429 => return Err(Error::QuotaExceeded(provider.to_owned())),
        _ => {}
    }

    if !status.is_success() {
        return Err(Error::Service {
            provider: provider.to_owned(),
            message: format!("HTTP {}", status.as_u16()),
        });
    }

    Ok(response.json().await?)
}

pub(crate) fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// The first non-empty string among the object's keys.
pub(crate) fn first_of(object: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| non_empty(object.get(*key).and_then(Value::as_str)))
}

/// A string field, also for numbers (some providers send identifiers as numbers).
pub(crate) fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(value) => non_empty(Some(value)),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

/// A number that may arrive as a JSON number or as a string.
pub(crate) fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(value) => value.as_f64(),
        Value::String(value) => value.trim().parse().ok(),
        _ => None,
    }
}

pub(crate) fn clamp_limit(query_limit: Option<usize>, max: usize) -> usize {
    query_limit.unwrap_or(5).clamp(1, max)
}

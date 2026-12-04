//! The Laravel Rust integration, behind the `laravel` feature.
//!
//! Everything that touches the framework's API lives in this module so beta changes stay local.
//! The core ([`crate::Geocoder`], the providers) never depends on it.

mod cache;
mod command;
mod config;
mod provider;

pub use config::GeocoderConfig;
pub use provider::{GeocoderServiceProvider, build_geocoder};

use crate::error::Error;
use crate::geocoder::{Geocoder, Results};

/// The container's [`Geocoder`], the counterpart of the `Geocoder` facade and `app('geocoder')`.
///
/// # Errors
///
/// Fails when the configuration is invalid (unknown provider name, missing key for a provider that is built).
pub async fn geocoder() -> ::laravel::Result<Geocoder> {
    let injected = ::laravel::resolve::<Geocoder>().await?;

    Ok(Geocoder::clone(&injected))
}

/// Geocode a text with the container's [`Geocoder`] (`Geocoder::geocode()` facade call).
///
/// # Errors
///
/// Fails when the service cannot be resolved or the lookup fails.
pub async fn geocode(text: &str) -> ::laravel::Result<Results> {
    geocoder().await?.geocode(text).await.map_err(into_framework)
}

/// Reverse geocode a position with the container's [`Geocoder`].
///
/// # Errors
///
/// Fails when the service cannot be resolved or the lookup fails.
pub async fn reverse(latitude: f64, longitude: f64) -> ::laravel::Result<Results> {
    geocoder()
        .await?
        .reverse(latitude, longitude)
        .await
        .map_err(into_framework)
}

fn into_framework(error: Error) -> ::laravel::Error {
    ::laravel::Error::from(error)
}

//! Geocoding and reverse geocoding for [Laravel Rust](https://laravel.com/rust), the counterpart of the PHP
//! package `toin0u/geocoder-laravel` (GeocoderLaravel) and the library `willdurand/geocoder` it wraps.
//!
//! The crate has two layers:
//!
//! - The **core** ([`Geocoder`], the providers, [`Address`], the dumpers) does not depend on any framework and
//!   compiles with `--no-default-features`.
//! - The **`laravel` feature** (on by default) adds the integration in [`integration`]: a config section, the
//!   [`GeocoderServiceProvider`], the framework cache adapter and the `geocoder:geocode` and `geocoder:reverse`
//!   commands.
//!
//! Providers: [`GoogleMaps`], [`Nominatim`], [`Mapbox`], [`OpenCage`], [`Here`], [`BingMaps`] (retired for free
//! accounts) and [`GeoPlugin`] (IP addresses). A [`ChainProvider`] asks them in order. Results can be cached,
//! limited, localised and dumped as GeoJSON, GPX, KML, WKB or WKT. API keys never appear in logs, errors or
//! `Debug` output.

mod cache;
mod dumper;
mod error;
mod geocoder;
mod model;
mod provider;
mod providers;
mod query;
mod tls;

#[cfg(feature = "laravel")]
pub mod integration;

pub use cache::{BoxFuture, GeocodeCache, MemoryCache};
pub use dumper::{DumpFormat, Dumper, GeoJson, Gpx, Kml, Wkb, Wkt};
pub use error::{Error, Result};
pub use geocoder::{CacheOptions, DEFAULT_LIMIT, Geocoder, GeocoderBuilder, Results};
pub use model::{Address, AdminLevel, Bounds, Coordinates};
pub use provider::{HttpOptions, Provider};
pub use providers::{BingMaps, ChainProvider, GeoPlugin, GoogleMaps, Here, Mapbox, Nominatim, OpenCage};
pub use query::{GeocodeQuery, ReverseQuery};

/// Default endpoints of the providers.
pub mod endpoints {
    /// Google Maps Geocoding API (the provider appends `/maps/api/geocode/json`).
    pub const GOOGLE_MAPS: &str = "https://maps.googleapis.com";
    /// The public OpenStreetMap Nominatim server.
    pub const NOMINATIM: &str = "https://nominatim.openstreetmap.org";
    /// Mapbox (the provider appends `/search/geocode/v6/...`).
    pub const MAPBOX: &str = "https://api.mapbox.com";
    /// OpenCage (the provider appends `/geocode/v1/json`).
    pub const OPENCAGE: &str = "https://api.opencagedata.com";
    /// HERE forward geocoding (the provider appends `/v1/geocode`).
    pub const HERE_GEOCODE: &str = "https://geocode.search.hereapi.com";
    /// HERE reverse geocoding (the provider appends `/v1/revgeocode`).
    pub const HERE_REVGEOCODE: &str = "https://revgeocode.search.hereapi.com";
    /// Bing Maps (the provider appends `/REST/v1/Locations`).
    pub const BING_MAPS: &str = "https://dev.virtualearth.net";
    /// GeoPlugin JSON service (HTTP only on the free plan).
    pub const GEOPLUGIN: &str = "http://www.geoplugin.net/json.gp";
}

#[cfg(feature = "laravel")]
pub use integration::{GeocoderConfig, GeocoderServiceProvider};

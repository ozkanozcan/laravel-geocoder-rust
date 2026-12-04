use std::fmt;
use std::time::Duration;

use ::laravel::config::Section;
use ::laravel::time::ExactDuration;

use crate::provider::HttpOptions;

/// The `geocoder` configuration section, read from the environment (`config/geocoder.php`).
///
/// Override single fields in `src/app.rs` with `config.section_mut::<GeocoderConfig>().cache = false`.
#[derive(Clone, Section)]
pub struct GeocoderConfig {
    /// Providers, comma separated, in the order they are asked (the PHP package's `providers` chain):
    /// `google_maps`, `nominatim`, `mapbox`, `opencage`, `here`, `bing_maps`, `geo_plugin`. With more than one,
    /// a `chain` provider is the default and every provider stays selectable with `using("name")`.
    #[env("GEOCODER_PROVIDERS", default = "google_maps,geo_plugin")]
    pub providers: String,
    /// Cache finished queries in the framework cache.
    #[env("GEOCODER_CACHE", default = true)]
    pub cache: bool,
    /// Cache store name (`geocoder.cache.store`); empty uses the default store.
    #[env("GEOCODER_CACHE_STORE")]
    pub cache_store: Option<String>,
    /// How long a result stays cached (`geocoder.cache.duration`).
    #[env("GEOCODER_CACHE_DURATION", seconds, default = 9999999)]
    pub cache_duration: ExactDuration,
    /// Default result limit.
    #[env("GEOCODER_LIMIT", default = 5)]
    pub limit: u32,
    /// Default result language, for example `en` or `tr`; empty lets each provider decide.
    #[env("GEOCODER_LOCALE")]
    pub locale: Option<String>,
    /// Request timeout.
    #[env("GEOCODER_TIMEOUT", seconds, default = 10)]
    pub timeout: ExactDuration,
    /// Connect timeout.
    #[env("GEOCODER_CONNECT_TIMEOUT", seconds, default = 5)]
    pub connect_timeout: ExactDuration,
    /// Google Maps API key.
    #[env("GOOGLE_MAPS_API_KEY")]
    pub google_maps_api_key: Option<String>,
    /// Google Maps default region bias, a ccTLD such as `us` (the PHP package's `GOOGLE_MAPS_LOCALE`).
    #[env("GOOGLE_MAPS_LOCALE", default = "us")]
    pub google_maps_region: String,
    /// Google Maps base URL.
    #[env("GOOGLE_MAPS_URL", default = "https://maps.googleapis.com")]
    pub google_maps_url: String,
    /// Nominatim base URL.
    #[env("NOMINATIM_URL", default = "https://nominatim.openstreetmap.org")]
    pub nominatim_url: String,
    /// Identifying user agent, required by the public Nominatim server, for example `MyApp/1.0 (me@example.com)`.
    #[env("NOMINATIM_USER_AGENT")]
    pub nominatim_user_agent: Option<String>,
    /// Optional HTTP Referer for Nominatim.
    #[env("NOMINATIM_REFERER")]
    pub nominatim_referer: Option<String>,
    /// Minimum milliseconds between Nominatim requests (the public server allows one per second).
    #[env("NOMINATIM_MIN_INTERVAL_MS", default = 1000)]
    pub nominatim_min_interval_ms: u64,
    /// Mapbox access token.
    #[env("MAPBOX_ACCESS_TOKEN")]
    pub mapbox_access_token: Option<String>,
    /// Mapbox base URL.
    #[env("MAPBOX_URL", default = "https://api.mapbox.com")]
    pub mapbox_url: String,
    /// OpenCage API key.
    #[env("OPENCAGE_API_KEY")]
    pub opencage_api_key: Option<String>,
    /// OpenCage base URL.
    #[env("OPENCAGE_URL", default = "https://api.opencagedata.com")]
    pub opencage_url: String,
    /// HERE API key.
    #[env("HERE_API_KEY")]
    pub here_api_key: Option<String>,
    /// HERE forward geocoding base URL.
    #[env("HERE_GEOCODE_URL", default = "https://geocode.search.hereapi.com")]
    pub here_geocode_url: String,
    /// HERE reverse geocoding base URL.
    #[env("HERE_REVGEOCODE_URL", default = "https://revgeocode.search.hereapi.com")]
    pub here_revgeocode_url: String,
    /// Bing Maps key (Enterprise accounts only, the service is retired for free accounts).
    #[env("BING_MAPS_API_KEY")]
    pub bing_maps_api_key: Option<String>,
    /// Bing Maps base URL.
    #[env("BING_MAPS_URL", default = "https://dev.virtualearth.net")]
    pub bing_maps_url: String,
    /// GeoPlugin endpoint.
    #[env("GEOPLUGIN_URL", default = "http://www.geoplugin.net/json.gp")]
    pub geoplugin_url: String,
    /// GeoPlugin key for paid plans.
    #[env("GEOPLUGIN_AUTH_KEY")]
    pub geoplugin_auth_key: Option<String>,
}

impl fmt::Debug for GeocoderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secret = |value: &Option<String>| match value.as_deref() {
            Some(value) if !value.is_empty() => "<redacted>",
            _ => "<unset>",
        };

        f.debug_struct("GeocoderConfig")
            .field("providers", &self.providers)
            .field("cache", &self.cache)
            .field("cache_store", &self.cache_store)
            .field("limit", &self.limit)
            .field("locale", &self.locale)
            .field("google_maps_api_key", &secret(&self.google_maps_api_key))
            .field("mapbox_access_token", &secret(&self.mapbox_access_token))
            .field("opencage_api_key", &secret(&self.opencage_api_key))
            .field("here_api_key", &secret(&self.here_api_key))
            .field("bing_maps_api_key", &secret(&self.bing_maps_api_key))
            .field("geoplugin_auth_key", &secret(&self.geoplugin_auth_key))
            .finish_non_exhaustive()
    }
}

impl GeocoderConfig {
    /// The provider names, lower case, without duplicates and empty entries.
    #[must_use]
    pub fn provider_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();

        for name in self.providers.split(',') {
            let name = name.trim().to_ascii_lowercase();

            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }

        names
    }

    /// Timeouts for the HTTP providers.
    #[must_use]
    pub fn http_options(&self) -> HttpOptions {
        HttpOptions {
            timeout: self.timeout.into(),
            connect_timeout: self.connect_timeout.into(),
        }
    }

    /// How long a result stays cached.
    #[must_use]
    pub fn cache_ttl(&self) -> Duration {
        self.cache_duration.into()
    }
}

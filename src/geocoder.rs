//! The [`Geocoder`] service: registered providers, the selected one, limit, locale and caching.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cache::GeocodeCache;
use crate::dumper::{DumpFormat, Dumper, GeoJson};
use crate::error::{Error, Result};
use crate::model::{Address, Coordinates};
use crate::provider::Provider;
use crate::query::{GeocodeQuery, ReverseQuery};

/// The result limit used when neither the query nor [`Geocoder::limit`] sets one, as in the PHP library.
pub const DEFAULT_LIMIT: usize = 5;

/// Settings for result caching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheOptions {
    /// How long a result stays cached.
    pub ttl: Duration,
}

impl Default for CacheOptions {
    fn default() -> Self {
        // The PHP package's `geocoder.cache.duration` default of 9999999 seconds.
        Self {
            ttl: Duration::from_secs(9_999_999),
        }
    }
}

/// The answer to a query: a list of addresses.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Results(Vec<Address>);

impl Results {
    /// The addresses (`get()` of the PHP package).
    #[must_use]
    pub fn get(&self) -> &[Address] {
        &self.0
    }

    /// The addresses as a vector.
    #[must_use]
    pub fn into_vec(self) -> Vec<Address> {
        self.0
    }

    /// The best match.
    #[must_use]
    pub fn first(&self) -> Option<&Address> {
        self.0.first()
    }

    /// Number of results.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether nothing was found.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Iterate over the addresses.
    pub fn iter(&self) -> std::slice::Iter<'_, Address> {
        self.0.iter()
    }

    /// Dump every result with one of `geojson`, `gpx`, `kml`, `wkb`, `wkt`.
    ///
    /// # Errors
    ///
    /// Fails with [`Error::InvalidDumper`] for any other name.
    pub fn dump(&self, format: &str) -> Result<Vec<String>> {
        let format: DumpFormat = format.parse()?;

        Ok(self.0.iter().map(|address| format.dump(address)).collect())
    }

    /// Dump every result with a custom [`Dumper`].
    #[must_use]
    pub fn dump_with(&self, dumper: &dyn Dumper) -> Vec<String> {
        self.0.iter().map(|address| dumper.dump(address)).collect()
    }

    /// The first result as GeoJSON, or `None` when nothing was found (`toJson()` of the PHP package).
    #[must_use]
    pub fn to_json(&self) -> Option<String> {
        self.0.first().map(|address| GeoJson.dump(address))
    }

    /// All results as one GeoJSON `FeatureCollection`.
    #[must_use]
    pub fn to_feature_collection(&self) -> String {
        GeoJson.collection(&self.0)
    }
}

impl IntoIterator for Results {
    type Item = Address;
    type IntoIter = std::vec::IntoIter<Address>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a> IntoIterator for &'a Results {
    type Item = &'a Address;
    type IntoIter = std::slice::Iter<'a, Address>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// What is stored in the cache: the plain query text next to the results, so a hash collision is detected.
#[derive(Serialize, Deserialize)]
struct CacheEntry {
    key: String,
    value: Vec<Address>,
}

/// Builds a [`Geocoder`].
#[derive(Default)]
pub struct GeocoderBuilder {
    providers: Vec<Arc<dyn Provider>>,
    limit: Option<usize>,
    locale: Option<String>,
    cache: Option<(Arc<dyn GeocodeCache>, CacheOptions)>,
}

impl fmt::Debug for GeocoderBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeocoderBuilder")
            .field(
                "providers",
                &self.providers.iter().map(|p| p.name()).collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

impl GeocoderBuilder {
    /// Register a provider. The first registered provider is the default one.
    #[must_use]
    pub fn provider(mut self, provider: impl Provider + 'static) -> Self {
        self.providers.push(Arc::new(provider));

        self
    }

    /// Register a shared provider.
    #[must_use]
    pub fn shared_provider(mut self, provider: Arc<dyn Provider>) -> Self {
        self.providers.push(provider);

        self
    }

    /// The default result limit.
    #[must_use]
    pub const fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);

        self
    }

    /// The default locale for queries that do not set one.
    #[must_use]
    pub fn locale(mut self, locale: impl Into<String>) -> Self {
        self.locale = Some(locale.into());

        self
    }

    /// Cache results in `cache`.
    #[must_use]
    pub fn cache(self, cache: impl GeocodeCache + 'static, options: CacheOptions) -> Self {
        self.cache_with(Arc::new(cache), options)
    }

    /// Cache results in a shared cache.
    #[must_use]
    pub fn cache_with(mut self, cache: Arc<dyn GeocodeCache>, options: CacheOptions) -> Self {
        self.cache = Some((cache, options));

        self
    }

    /// Build the service.
    #[must_use]
    pub fn build(self) -> Geocoder {
        Geocoder {
            providers: self.providers,
            selected: None,
            limit: self.limit.unwrap_or(DEFAULT_LIMIT),
            locale: self.locale,
            cache: self.cache,
            use_cache: true,
        }
    }
}

/// The geocoding service, the counterpart of the PHP package's `ProviderAndDumperAggregator` (the `Geocoder`
/// facade and `app('geocoder')`).
///
/// It is cheap to clone and immutable: [`using`](Self::using), [`limit`](Self::limit),
/// [`locale`](Self::locale) and [`do_not_cache`](Self::do_not_cache) return a configured copy, so a shared
/// instance is never changed by one caller.
///
/// ```no_run
/// use laravel_geocoder::{Geocoder, GoogleMaps, HttpOptions, MemoryCache, CacheOptions, endpoints};
///
/// # async fn run() -> laravel_geocoder::Result<()> {
/// let geocoder = Geocoder::builder()
///     .provider(GoogleMaps::new(endpoints::GOOGLE_MAPS, Some("key".into()), Some("us".into()), &HttpOptions::default())?)
///     .cache(MemoryCache::new(), CacheOptions::default())
///     .build();
///
/// let results = geocoder.geocode("1600 Amphitheatre Parkway, Mountain View, CA").await?;
///
/// println!("{:?}", results.first().and_then(|address| address.coordinates));
/// # Ok(()) }
/// ```
#[derive(Clone)]
pub struct Geocoder {
    providers: Vec<Arc<dyn Provider>>,
    selected: Option<usize>,
    limit: usize,
    locale: Option<String>,
    cache: Option<(Arc<dyn GeocodeCache>, CacheOptions)>,
    use_cache: bool,
}

impl fmt::Debug for Geocoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Geocoder")
            .field("providers", &self.provider_names())
            .field("selected", &self.name())
            .field("limit", &self.limit)
            .field("locale", &self.locale)
            .field("cache", &self.cache.is_some())
            .finish()
    }
}

impl Geocoder {
    /// Start building a service.
    #[must_use]
    pub fn builder() -> GeocoderBuilder {
        GeocoderBuilder::default()
    }

    /// Names of the registered providers.
    #[must_use]
    pub fn provider_names(&self) -> Vec<String> {
        self.providers
            .iter()
            .map(|provider| provider.name().to_owned())
            .collect()
    }

    /// The name of the provider that answers queries (`getName()`), or an empty string without providers.
    #[must_use]
    pub fn name(&self) -> &str {
        self.provider().map_or("", |provider| provider.name())
    }

    /// The result limit (`getLimit()`).
    #[must_use]
    pub const fn get_limit(&self) -> usize {
        self.limit
    }

    /// The default locale.
    #[must_use]
    pub fn get_locale(&self) -> Option<&str> {
        self.locale.as_deref()
    }

    /// A copy that asks the provider with this name (`using()`).
    ///
    /// # Errors
    ///
    /// Fails with [`Error::ProviderNotFound`] when no provider has the name.
    pub fn using(&self, name: &str) -> Result<Self> {
        let index = self
            .providers
            .iter()
            .position(|provider| provider.name() == name)
            .ok_or_else(|| Error::ProviderNotFound(name.to_owned()))?;

        Ok(Self {
            selected: Some(index),
            ..self.clone()
        })
    }

    /// A copy with another result limit (`limit()`).
    #[must_use]
    pub fn limit(&self, limit: usize) -> Self {
        Self {
            limit: limit.max(1),
            ..self.clone()
        }
    }

    /// A copy with another default locale (`locale()`).
    #[must_use]
    pub fn locale(&self, locale: impl Into<String>) -> Self {
        Self {
            locale: Some(locale.into()),
            ..self.clone()
        }
    }

    /// A copy that skips the cache (`doNotCache()`).
    #[must_use]
    pub fn do_not_cache(&self) -> Self {
        Self {
            use_cache: false,
            ..self.clone()
        }
    }

    fn provider(&self) -> Option<&Arc<dyn Provider>> {
        self.providers.get(self.selected.unwrap_or(0))
    }

    /// Geocode a text (`geocode()`).
    ///
    /// # Errors
    ///
    /// Fails when there is no provider, the provider fails, or the text is empty.
    pub async fn geocode(&self, text: &str) -> Result<Results> {
        self.geocode_query(GeocodeQuery::new(text)).await
    }

    /// Geocode with a full query (`geocodeQuery()`). The service's locale and limit fill in what the query leaves unset.
    ///
    /// # Errors
    ///
    /// Fails when there is no provider or the provider fails.
    pub async fn geocode_query(&self, mut query: GeocodeQuery) -> Result<Results> {
        query.locale = query.locale.or_else(|| self.locale.clone());
        let limit = query.limit.unwrap_or(self.limit).max(1);

        query.limit = Some(limit);

        let provider = self.provider().ok_or(Error::NoProvider)?;
        let key = query.cache_key();

        self.cached(provider, &key, limit, async || provider.geocode(&query).await)
            .await
    }

    /// Reverse geocode a position (`reverse()`).
    ///
    /// # Errors
    ///
    /// Fails when the coordinates are out of range, there is no provider, or the provider fails.
    pub async fn reverse(&self, latitude: f64, longitude: f64) -> Result<Results> {
        self.reverse_query(ReverseQuery::new(Coordinates::new(latitude, longitude)?))
            .await
    }

    /// Reverse geocode with a full query (`reverseQuery()`).
    ///
    /// # Errors
    ///
    /// Fails when there is no provider or the provider fails.
    pub async fn reverse_query(&self, mut query: ReverseQuery) -> Result<Results> {
        query.locale = query.locale.or_else(|| self.locale.clone());
        let limit = query.limit.unwrap_or(self.limit).max(1);

        query.limit = Some(limit);

        let provider = self.provider().ok_or(Error::NoProvider)?;
        let key = query.cache_key();

        self.cached(provider, &key, limit, async || provider.reverse(&query).await)
            .await
    }

    async fn cached(
        &self,
        provider: &Arc<dyn Provider>,
        key: &str,
        limit: usize,
        fetch: impl AsyncFnOnce() -> Result<Vec<Address>>,
    ) -> Result<Results> {
        let finish = move |mut addresses: Vec<Address>| {
            addresses.truncate(limit);

            Results(addresses)
        };

        let Some((cache, options)) = self.cache.as_ref().filter(|_| self.use_cache) else {
            return fetch().await.map(finish);
        };

        let hashed = cache_key(provider.name(), key);

        if let Some(stored) = cache.get(&hashed).await {
            match serde_json::from_str::<CacheEntry>(&stored) {
                Ok(entry) if entry.key == key => return Ok(finish(entry.value)),
                // A different query hashed to the same key, or the entry is stale: recompute it.
                _ => cache.forget(&hashed).await,
            }
        }

        let addresses = fetch().await?;

        // Empty answers are not cached, as in the PHP package.
        if !addresses.is_empty()
            && let Ok(encoded) = serde_json::to_string(&CacheEntry {
                key: key.to_owned(),
                value: addresses.clone(),
            })
        {
            cache.put(&hashed, encoded, options.ttl).await;
        }

        Ok(finish(addresses))
    }
}

/// The cache key: the provider name and the query, hashed (the PHP package uses `sha1`).
fn cache_key(provider: &str, query_key: &str) -> String {
    let digest = Sha256::digest(format!("{provider}-{query_key}").as_bytes());

    format!(
        "geocoder:{}",
        digest.iter().fold(String::with_capacity(64), |mut hex, byte| {
            use std::fmt::Write as _;

            let _ = write!(hex, "{byte:02x}");

            hex
        })
    )
}

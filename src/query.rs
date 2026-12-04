//! Geocode and reverse queries.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::error::{Error, Result};
use crate::model::{Bounds, Coordinates};

/// Forward geocoding: a text (address, place name or IP address) to coordinates.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GeocodeQuery {
    /// The text to geocode.
    pub text: String,
    /// Preferred result language, a BCP 47 tag such as `en` or `tr`.
    pub locale: Option<String>,
    /// Maximum number of results.
    pub limit: Option<usize>,
    /// Bias or restrict results to this area, depending on the provider.
    pub bounds: Option<Bounds>,
    /// Provider specific options, for example `country` or `region`. Providers ignore keys they do not know.
    pub data: BTreeMap<String, String>,
}

impl GeocodeQuery {
    /// A query for `text`.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// Set the result language.
    #[must_use]
    pub fn with_locale(mut self, locale: impl Into<String>) -> Self {
        self.locale = Some(locale.into());

        self
    }

    /// Set the maximum number of results.
    #[must_use]
    pub const fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);

        self
    }

    /// Set the search area.
    #[must_use]
    pub const fn with_bounds(mut self, bounds: Bounds) -> Self {
        self.bounds = Some(bounds);

        self
    }

    /// Set a provider specific option.
    #[must_use]
    pub fn with_data(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.data.insert(key.into(), value.into());

        self
    }

    /// A stable text form of the query, used for cache keys.
    #[must_use]
    pub fn cache_key(&self) -> String {
        let mut key = format!("geocode|{}", self.text.trim().to_lowercase());

        write_common(&mut key, self.locale.as_deref(), self.limit, &self.data);

        if let Some(bounds) = self.bounds {
            let _ = write!(
                key,
                "|bounds={},{},{},{}",
                bounds.south, bounds.west, bounds.north, bounds.east
            );
        }

        key
    }
}

/// Reverse geocoding: coordinates to addresses.
#[derive(Debug, Clone, PartialEq)]
pub struct ReverseQuery {
    /// The position.
    pub coordinates: Coordinates,
    /// Preferred result language, a BCP 47 tag such as `en` or `tr`.
    pub locale: Option<String>,
    /// Maximum number of results.
    pub limit: Option<usize>,
    /// Provider specific options, for example `zoom` (Nominatim) or `result_type` (Google).
    pub data: BTreeMap<String, String>,
}

impl ReverseQuery {
    /// A query for a position.
    #[must_use]
    pub fn new(coordinates: Coordinates) -> Self {
        Self {
            coordinates,
            locale: None,
            limit: None,
            data: BTreeMap::new(),
        }
    }

    /// A query for a latitude and longitude.
    ///
    /// # Errors
    ///
    /// Fails when a value is outside its range, see [`Coordinates::new`].
    pub fn from_coordinates(latitude: f64, longitude: f64) -> Result<Self> {
        Ok(Self::new(Coordinates::new(latitude, longitude)?))
    }

    /// Set the result language.
    #[must_use]
    pub fn with_locale(mut self, locale: impl Into<String>) -> Self {
        self.locale = Some(locale.into());

        self
    }

    /// Set the maximum number of results.
    #[must_use]
    pub const fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);

        self
    }

    /// Set a provider specific option.
    #[must_use]
    pub fn with_data(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.data.insert(key.into(), value.into());

        self
    }

    /// A stable text form of the query, used for cache keys.
    #[must_use]
    pub fn cache_key(&self) -> String {
        let mut key = format!("reverse|{},{}", self.coordinates.latitude, self.coordinates.longitude);

        write_common(&mut key, self.locale.as_deref(), self.limit, &self.data);

        key
    }
}

fn write_common(key: &mut String, locale: Option<&str>, limit: Option<usize>, data: &BTreeMap<String, String>) {
    if let Some(locale) = locale {
        let _ = write!(key, "|locale={locale}");
    }

    if let Some(limit) = limit {
        let _ = write!(key, "|limit={limit}");
    }

    for (name, value) in data {
        let _ = write!(key, "|{name}={value}");
    }
}

/// Reject an empty geocode text.
pub(crate) fn require_text(query: &GeocodeQuery) -> Result<&str> {
    let text = query.text.trim();

    if text.is_empty() {
        return Err(Error::InvalidArgument("the text to geocode is empty".to_owned()));
    }

    Ok(text)
}

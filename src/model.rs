//! The data model: coordinates, bounds, administrative levels and the geocoded [`Address`].

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// A WGS84 position.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Coordinates {
    /// Latitude in degrees, -90 to 90.
    pub latitude: f64,
    /// Longitude in degrees, -180 to 180.
    pub longitude: f64,
}

impl Coordinates {
    /// A validated position.
    ///
    /// # Errors
    ///
    /// Fails when the latitude is outside -90..=90, the longitude outside -180..=180, or a value is not finite.
    pub fn new(latitude: f64, longitude: f64) -> Result<Self> {
        if !latitude.is_finite() || !(-90.0..=90.0).contains(&latitude) {
            return Err(Error::InvalidArgument(format!(
                "latitude [{latitude}] must be between -90 and 90"
            )));
        }

        if !longitude.is_finite() || !(-180.0..=180.0).contains(&longitude) {
            return Err(Error::InvalidArgument(format!(
                "longitude [{longitude}] must be between -180 and 180"
            )));
        }

        Ok(Self { latitude, longitude })
    }
}

/// A bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    /// Southern latitude.
    pub south: f64,
    /// Western longitude.
    pub west: f64,
    /// Northern latitude.
    pub north: f64,
    /// Eastern longitude.
    pub east: f64,
}

impl Bounds {
    /// A bounding box from its four edges.
    #[must_use]
    pub const fn new(south: f64, west: f64, north: f64, east: f64) -> Self {
        Self {
            south,
            west,
            north,
            east,
        }
    }
}

/// One administrative level of an address (state, county, ...). Level 1 is the largest below the country.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminLevel {
    /// The level, starting at 1.
    pub level: u8,
    /// The name, for example `California`.
    pub name: String,
    /// The short code, for example `CA`.
    pub code: Option<String>,
}

/// One geocoding result.
///
/// Every part is optional because providers return different amounts of detail. This is the
/// counterpart of the `Geocoder\Model\Address` class of the PHP library.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Address {
    /// Name of the provider that produced the result.
    pub provided_by: Option<String>,
    /// The position.
    pub coordinates: Option<Coordinates>,
    /// The bounding box of the result.
    pub bounds: Option<Bounds>,
    /// House number.
    pub street_number: Option<String>,
    /// Street name.
    pub street_name: Option<String>,
    /// Neighbourhood, district or similar part of the locality.
    pub sub_locality: Option<String>,
    /// City, town or village.
    pub locality: Option<String>,
    /// Postal code.
    pub postal_code: Option<String>,
    /// Administrative levels, smallest level number first.
    pub admin_levels: Vec<AdminLevel>,
    /// Country name.
    pub country: Option<String>,
    /// Country code. ISO 3166-1 alpha-2, except for HERE which returns alpha-3.
    pub country_code: Option<String>,
    /// IANA time zone, when the provider returns one.
    pub timezone: Option<String>,
    /// The provider's formatted, human readable address.
    pub formatted_address: Option<String>,
    /// The provider's identifier of the place (for example the Google place id).
    pub id: Option<String>,
}

impl Address {
    /// An empty address produced by `provider`.
    #[must_use]
    pub fn new(provider: impl Into<String>) -> Self {
        Self {
            provided_by: Some(provider.into()),
            ..Self::default()
        }
    }

    /// The administrative level with this number.
    #[must_use]
    pub fn admin_level(&self, level: u8) -> Option<&AdminLevel> {
        self.admin_levels.iter().find(|candidate| candidate.level == level)
    }

    /// The latitude, when the address has coordinates.
    #[must_use]
    pub fn latitude(&self) -> Option<f64> {
        self.coordinates.map(|coordinates| coordinates.latitude)
    }

    /// The longitude, when the address has coordinates.
    #[must_use]
    pub fn longitude(&self) -> Option<f64> {
        self.coordinates.map(|coordinates| coordinates.longitude)
    }

    /// Add an administrative level, ignoring an empty name; levels stay sorted. Useful in custom providers.
    pub fn push_admin_level(&mut self, level: u8, name: Option<String>, code: Option<String>) {
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            self.admin_levels.push(AdminLevel {
                level,
                name,
                code: code.filter(|code| !code.is_empty()),
            });
            self.admin_levels.sort_by_key(|candidate| candidate.level);
        }
    }
}

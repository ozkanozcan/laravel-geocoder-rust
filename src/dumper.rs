//! Dumpers: an [`Address`] as GeoJSON, GPX, KML, WKB or WKT.
//!
//! Formats follow their specifications: RFC 7946 (GeoJSON), OGC Simple Features (WKT, WKB), GPX 1.1 and
//! OGC KML 2.2. Coordinates are written in longitude, latitude order where the format says so.

use std::fmt::Write as _;
use std::str::FromStr;

use serde_json::{Map, Value, json};

use crate::error::Error;
use crate::model::Address;

/// Turns an [`Address`] into text.
pub trait Dumper {
    /// The dumped address.
    fn dump(&self, address: &Address) -> String;
}

/// The built-in dump formats, selected by name like the PHP package's `dump('geojson')`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DumpFormat {
    /// [`GeoJson`].
    GeoJson,
    /// [`Gpx`].
    Gpx,
    /// [`Kml`].
    Kml,
    /// [`Wkb`] (hexadecimal text).
    Wkb,
    /// [`Wkt`].
    Wkt,
}

impl FromStr for DumpFormat {
    type Err = Error;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "geojson" => Ok(Self::GeoJson),
            "gpx" => Ok(Self::Gpx),
            "kml" => Ok(Self::Kml),
            "wkb" => Ok(Self::Wkb),
            "wkt" => Ok(Self::Wkt),
            other => Err(Error::InvalidDumper(other.to_owned())),
        }
    }
}

impl DumpFormat {
    /// Dump an address in this format.
    #[must_use]
    pub fn dump(self, address: &Address) -> String {
        match self {
            Self::GeoJson => GeoJson.dump(address),
            Self::Gpx => Gpx.dump(address),
            Self::Kml => Kml.dump(address),
            Self::Wkb => Wkb.dump(address),
            Self::Wkt => Wkt.dump(address),
        }
    }
}

/// A human readable label: the formatted address, or the parts that are known.
fn label(address: &Address) -> String {
    if let Some(formatted) = &address.formatted_address {
        return formatted.clone();
    }

    let street = [address.street_number.as_deref(), address.street_name.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let parts = [
        Some(street.as_str()),
        address.sub_locality.as_deref(),
        address.postal_code.as_deref(),
        address.locality.as_deref(),
        address.country.as_deref(),
    ];

    parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

fn escape_xml(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }

    escaped
}

/// A GeoJSON `Feature` (RFC 7946) with a `Point` geometry, the address parts as `properties` and the bounds as
/// `bbox` (west, south, east, north).
#[derive(Debug, Clone, Copy, Default)]
pub struct GeoJson;

impl GeoJson {
    /// The feature as a JSON value.
    #[must_use]
    pub fn feature(&self, address: &Address) -> Value {
        let mut properties = Map::new();
        let mut put = |name: &str, value: Option<&String>| {
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                properties.insert(name.to_owned(), json!(value));
            }
        };

        put("providedBy", address.provided_by.as_ref());
        put("streetNumber", address.street_number.as_ref());
        put("streetName", address.street_name.as_ref());
        put("postalCode", address.postal_code.as_ref());
        put("locality", address.locality.as_ref());
        put("subLocality", address.sub_locality.as_ref());
        put("country", address.country.as_ref());
        put("countryCode", address.country_code.as_ref());
        put("timezone", address.timezone.as_ref());
        put("formattedAddress", address.formatted_address.as_ref());

        if !address.admin_levels.is_empty() {
            properties.insert(
                "adminLevels".to_owned(),
                address
                    .admin_levels
                    .iter()
                    .map(|level| json!({ "level": level.level, "name": level.name, "code": level.code }))
                    .collect(),
            );
        }

        let geometry = address.coordinates.map_or(
            Value::Null,
            |coordinates| json!({ "type": "Point", "coordinates": [coordinates.longitude, coordinates.latitude] }),
        );
        let mut feature = Map::new();

        feature.insert("type".to_owned(), json!("Feature"));
        feature.insert("geometry".to_owned(), geometry);
        feature.insert("properties".to_owned(), Value::Object(properties));

        if let Some(bounds) = address.bounds {
            feature.insert(
                "bbox".to_owned(),
                json!([bounds.west, bounds.south, bounds.east, bounds.north]),
            );
        }

        Value::Object(feature)
    }

    /// Several addresses as one `FeatureCollection`.
    #[must_use]
    pub fn collection(&self, addresses: &[Address]) -> String {
        json!({
            "type": "FeatureCollection",
            "features": addresses.iter().map(|address| self.feature(address)).collect::<Vec<_>>(),
        })
        .to_string()
    }
}

impl Dumper for GeoJson {
    fn dump(&self, address: &Address) -> String {
        self.feature(address).to_string()
    }
}

/// Well-Known Text: `POINT(longitude latitude)`, or `POINT EMPTY` without coordinates.
#[derive(Debug, Clone, Copy, Default)]
pub struct Wkt;

impl Dumper for Wkt {
    fn dump(&self, address: &Address) -> String {
        address.coordinates.map_or_else(
            || "POINT EMPTY".to_owned(),
            |coordinates| format!("POINT({} {})", coordinates.longitude, coordinates.latitude),
        )
    }
}

/// Well-Known Binary for a point (little endian, 21 bytes). [`Dumper::dump`] returns it as lowercase hexadecimal
/// text; use [`Wkb::bytes`] for the raw bytes. Without coordinates the point is `POINT EMPTY` (both ordinates
/// NaN, the convention of PostGIS and GEOS).
#[derive(Debug, Clone, Copy, Default)]
pub struct Wkb;

impl Wkb {
    /// The raw bytes: byte order `01`, geometry type `1` (point), x (longitude), y (latitude).
    #[must_use]
    pub fn bytes(&self, address: &Address) -> Vec<u8> {
        let (x, y) = address.coordinates.map_or((f64::NAN, f64::NAN), |coordinates| {
            (coordinates.longitude, coordinates.latitude)
        });
        let mut bytes = Vec::with_capacity(21);

        bytes.push(1);
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&x.to_le_bytes());
        bytes.extend_from_slice(&y.to_le_bytes());

        bytes
    }
}

impl Dumper for Wkb {
    fn dump(&self, address: &Address) -> String {
        self.bytes(address).iter().fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");

            hex
        })
    }
}

/// A GPX 1.1 document with one waypoint (and the bounds in the metadata).
#[derive(Debug, Clone, Copy, Default)]
pub struct Gpx;

impl Dumper for Gpx {
    fn dump(&self, address: &Address) -> String {
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"laravel-geocoder\" \
             xmlns=\"http://www.topografix.com/GPX/1/1\" \
             xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
             xsi:schemaLocation=\"http://www.topografix.com/GPX/1/1 http://www.topografix.com/GPX/1/1/gpx.xsd\">\n",
        );
        let name = escape_xml(&label(address));

        xml.push_str("  <metadata>\n");

        if !name.is_empty() {
            let _ = writeln!(xml, "    <name>{name}</name>");
        }

        if let Some(bounds) = address.bounds {
            let _ = writeln!(
                xml,
                "    <bounds minlat=\"{}\" minlon=\"{}\" maxlat=\"{}\" maxlon=\"{}\"/>",
                bounds.south, bounds.west, bounds.north, bounds.east
            );
        }

        xml.push_str("  </metadata>\n");

        if let Some(coordinates) = address.coordinates {
            let _ = write!(
                xml,
                "  <wpt lat=\"{}\" lon=\"{}\">",
                coordinates.latitude, coordinates.longitude
            );

            if !name.is_empty() {
                let _ = write!(xml, "<name>{name}</name>");
            }

            xml.push_str("</wpt>\n");
        }

        xml.push_str("</gpx>\n");

        xml
    }
}

/// A KML 2.2 document with one `Placemark` and a `Point` (`longitude,latitude`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Kml;

impl Dumper for Kml {
    fn dump(&self, address: &Address) -> String {
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<kml xmlns=\"http://www.opengis.net/kml/2.2\">\n  <Placemark>\n",
        );
        let name = escape_xml(&label(address));

        if !name.is_empty() {
            let _ = writeln!(xml, "    <name>{name}</name>");
        }

        if let Some(coordinates) = address.coordinates {
            let _ = writeln!(
                xml,
                "    <Point><coordinates>{},{}</coordinates></Point>",
                coordinates.longitude, coordinates.latitude
            );
        }

        xml.push_str("  </Placemark>\n</kml>\n");

        xml
    }
}

use ::laravel::config::Section;
use ::laravel::console::{Console, command};
use ::laravel::container::Inject;

use crate::dumper::DumpFormat;
use crate::geocoder::{Geocoder, Results};
use crate::integration::config::GeocoderConfig;
use crate::query::{GeocodeQuery, ReverseQuery};

fn print(console: &mut Console, results: &Results, format: Option<&str>) -> u8 {
    if results.is_empty() {
        console.warn("No results.");

        return 0;
    }

    if let Some(format) = format {
        match results.dump(format) {
            Ok(dumps) => {
                for dump in dumps {
                    console.line(dump);
                }

                return 0;
            }
            Err(error) => {
                console.error(error.to_string());

                return 1;
            }
        }
    }

    for (position, address) in results.iter().enumerate() {
        let label = address.formatted_address.clone().unwrap_or_else(|| {
            [
                address.street_name.as_deref(),
                address.locality.as_deref(),
                address.country.as_deref(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ")
        });
        let position_text = address.coordinates.map_or_else(
            || "no coordinates".to_owned(),
            |c| format!("{}, {}", c.latitude, c.longitude),
        );

        console.line(format!(
            "{}. {label} ({position_text}) via {}",
            position + 1,
            address.provided_by.as_deref().unwrap_or("?")
        ));
    }

    0
}

fn select(
    geocoder: &Geocoder,
    provider: Option<String>,
    limit: Option<u32>,
    console: &mut Console,
) -> Option<Geocoder> {
    let mut geocoder = geocoder.clone();

    if let Some(name) = provider.filter(|name| !name.is_empty()) {
        match geocoder.using(&name) {
            Ok(selected) => geocoder = selected,
            Err(error) => {
                console.error(error.to_string());

                return None;
            }
        }
    }

    if let Some(limit) = limit {
        geocoder = geocoder.limit(limit as usize);
    }

    Some(geocoder)
}

/// Geocode an address or IP address with the configured providers.
#[command("geocoder:geocode")]
pub async fn geocoder_geocode(
    /// The address, place name or IP address.
    address: String,
    /// Ask this provider only, for example google_maps (see GEOCODER_PROVIDERS).
    #[arg(long)]
    provider: Option<String>,
    /// Maximum number of results.
    #[arg(long)]
    limit: Option<u32>,
    /// Result language, for example en or tr.
    #[arg(long)]
    locale: Option<String>,
    /// Print each result as geojson, gpx, kml, wkb or wkt instead of a summary.
    #[arg(long)]
    format: Option<String>,
    console: &mut Console,
    geocoder: Inject<Geocoder>,
    _config: Section<GeocoderConfig>,
) -> u8 {
    if let Some(format) = format.as_deref()
        && let Err(error) = format.parse::<DumpFormat>()
    {
        console.error(error.to_string());

        return 1;
    }

    let Some(geocoder) = select(&geocoder, provider, limit, console) else {
        return 1;
    };
    let mut query = GeocodeQuery::new(address);

    query.locale = locale.filter(|locale| !locale.is_empty());

    match geocoder.geocode_query(query).await {
        Ok(results) => print(console, &results, format.as_deref()),
        Err(error) => {
            console.error(format!("Geocoding failed: {error}"));

            1
        }
    }
}

/// Reverse geocode a latitude and longitude with the configured providers.
#[command("geocoder:reverse")]
pub async fn geocoder_reverse(
    /// Latitude in degrees.
    #[arg(allow_negative_numbers = true)]
    latitude: f64,
    /// Longitude in degrees.
    #[arg(allow_negative_numbers = true)]
    longitude: f64,
    /// Ask this provider only, for example nominatim.
    #[arg(long)]
    provider: Option<String>,
    /// Maximum number of results.
    #[arg(long)]
    limit: Option<u32>,
    /// Result language, for example en or tr.
    #[arg(long)]
    locale: Option<String>,
    /// Print each result as geojson, gpx, kml, wkb or wkt instead of a summary.
    #[arg(long)]
    format: Option<String>,
    console: &mut Console,
    geocoder: Inject<Geocoder>,
    _config: Section<GeocoderConfig>,
) -> u8 {
    if let Some(format) = format.as_deref()
        && let Err(error) = format.parse::<DumpFormat>()
    {
        console.error(error.to_string());

        return 1;
    }

    let mut query = match ReverseQuery::from_coordinates(latitude, longitude) {
        Ok(query) => query,
        Err(error) => {
            console.error(error.to_string());

            return 1;
        }
    };

    query.locale = locale.filter(|locale| !locale.is_empty());

    let Some(geocoder) = select(&geocoder, provider, limit, console) else {
        return 1;
    };

    match geocoder.reverse_query(query).await {
        Ok(results) => print(console, &results, format.as_deref()),
        Err(error) => {
            console.error(format!("Reverse geocoding failed: {error}"));

            1
        }
    }
}

use std::fmt;

use serde_json::Value;

use crate::cache::BoxFuture;
use crate::error::{Error, Result};
use crate::model::{Address, Bounds, Coordinates};
use crate::provider::{HttpOptions, Provider, fetch_json, http_client, non_empty, number};
use crate::query::{GeocodeQuery, ReverseQuery, require_text};

const NAME: &str = "google_maps";

/// The [Google Maps Geocoding API](https://developers.google.com/maps/documentation/geocoding/requests-geocoding).
///
/// Requests go to `{url}/maps/api/geocode/json` with `address` (or `latlng`), `key`, `language`, `region`,
/// `bounds`, and `components`. Per-query data keys: `region` (a ccTLD such as `us`), `components`
/// (`country:TR|postal_code:34000`) and, for reverse queries, `result_type`. Google has no result limit
/// parameter, so the limit is applied to the answer.
#[derive(Clone)]
pub struct GoogleMaps {
    client: reqwest::Client,
    url: String,
    api_key: Option<String>,
    region: Option<String>,
}

impl fmt::Debug for GoogleMaps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GoogleMaps")
            .field("url", &self.url)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("region", &self.region)
            .finish_non_exhaustive()
    }
}

impl GoogleMaps {
    /// A provider for the endpoint `url` (see [`crate::endpoints`]).
    ///
    /// `region` is the default ccTLD bias (the PHP package's `GOOGLE_MAPS_LOCALE`). Google requires an API key
    /// for every request; without one the provider fails with a configuration error when it is asked.
    ///
    /// # Errors
    ///
    /// Fails when the HTTP client cannot be built.
    pub fn new(
        url: impl Into<String>,
        api_key: Option<String>,
        region: Option<String>,
        options: &HttpOptions,
    ) -> Result<Self> {
        Ok(Self {
            client: http_client(options, None)?,
            url: url.into().trim_end_matches('/').to_owned(),
            api_key: non_empty(api_key.as_deref()),
            region: non_empty(region.as_deref()),
        })
    }

    async fn call(&self, params: Vec<(&'static str, String)>) -> Result<Vec<Value>> {
        let Some(key) = &self.api_key else {
            return Err(Error::Config("GOOGLE_MAPS_API_KEY is not set".to_owned()));
        };

        let request = self
            .client
            .get(format!("{}/maps/api/geocode/json", self.url))
            .query(&params)
            .query(&[("key", key.as_str())]);
        let body: Value = fetch_json(NAME, request).await?;
        let status = body.get("status").and_then(Value::as_str).unwrap_or_default();

        match status {
            "OK" => Ok(body
                .get("results")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()),
            "ZERO_RESULTS" => Ok(Vec::new()),
            "OVER_QUERY_LIMIT" | "OVER_DAILY_LIMIT" => Err(Error::QuotaExceeded(NAME.to_owned())),
            "REQUEST_DENIED" => Err(Error::InvalidCredentials(NAME.to_owned())),
            other => Err(Error::Service {
                provider: NAME.to_owned(),
                message: format!(
                    "{}: {}",
                    if other.is_empty() { "unknown status" } else { other },
                    body.get("error_message")
                        .and_then(Value::as_str)
                        .unwrap_or("no message")
                ),
            }),
        }
    }
}

impl Provider for GoogleMaps {
    fn name(&self) -> &str {
        NAME
    }

    fn geocode<'a>(&'a self, query: &'a GeocodeQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![("address", require_text(query)?.to_owned())];

            if let Some(locale) = &query.locale {
                params.push(("language", locale.clone()));
            }

            if let Some(region) = query.data.get("region").cloned().or_else(|| self.region.clone()) {
                params.push(("region", region));
            }

            if let Some(components) = query.data.get("components") {
                params.push(("components", components.clone()));
            }

            if let Some(bounds) = query.bounds {
                params.push((
                    "bounds",
                    format!("{},{}|{},{}", bounds.south, bounds.west, bounds.north, bounds.east),
                ));
            }

            let results = self.call(params).await?;

            Ok(convert(&results, query.limit))
        })
    }

    fn reverse<'a>(&'a self, query: &'a ReverseQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![(
                "latlng",
                format!("{},{}", query.coordinates.latitude, query.coordinates.longitude),
            )];

            if let Some(locale) = &query.locale {
                params.push(("language", locale.clone()));
            }

            if let Some(result_type) = query.data.get("result_type") {
                params.push(("result_type", result_type.clone()));
            }

            let results = self.call(params).await?;

            Ok(convert(&results, query.limit))
        })
    }
}

fn convert(results: &[Value], limit: Option<usize>) -> Vec<Address> {
    results
        .iter()
        .take(limit.unwrap_or(usize::MAX))
        .map(address_from)
        .collect()
}

fn corner(value: Option<&Value>) -> Option<(f64, f64)> {
    let value = value?;

    Some((number(value.get("lat"))?, number(value.get("lng"))?))
}

fn address_from(result: &Value) -> Address {
    let mut address = Address::new(NAME);
    let geometry = result.get("geometry");

    address.coordinates = corner(geometry.and_then(|geometry| geometry.get("location")))
        .and_then(|(latitude, longitude)| Coordinates::new(latitude, longitude).ok());

    let area = geometry.and_then(|geometry| geometry.get("bounds").or_else(|| geometry.get("viewport")));

    if let Some(area) = area
        && let (Some((north, east)), Some((south, west))) =
            (corner(area.get("northeast")), corner(area.get("southwest")))
    {
        address.bounds = Some(Bounds::new(south, west, north, east));
    }

    address.formatted_address = non_empty(result.get("formatted_address").and_then(Value::as_str));
    address.id = non_empty(result.get("place_id").and_then(Value::as_str));

    let components = result
        .get("address_components")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);

    for component in components {
        let long = non_empty(component.get("long_name").and_then(Value::as_str));
        let short = non_empty(component.get("short_name").and_then(Value::as_str));
        let types: Vec<&str> = component
            .get("types")
            .and_then(Value::as_array)
            .map(|types| types.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let has = |name: &str| types.contains(&name);

        if has("street_number") {
            address.street_number = long;
        } else if has("route") {
            address.street_name = long;
        } else if has("postal_code") {
            address.postal_code = long;
        } else if has("locality") {
            address.locality = long;
        } else if has("postal_town") {
            if address.locality.is_none() {
                address.locality = long;
            }
        } else if has("sublocality") || has("sublocality_level_1") {
            address.sub_locality = long;
        } else if has("country") {
            address.country = long;
            address.country_code = short;
        } else if let Some(level) = (1..=5u8).find(|level| has(&format!("administrative_area_level_{level}"))) {
            address.push_admin_level(level, long, short);
        }
    }

    address
}

use std::fmt;

use serde_json::Value;

use crate::cache::BoxFuture;
use crate::error::{Error, Result};
use crate::model::{Address, Bounds, Coordinates};
use crate::provider::{HttpOptions, Provider, clamp_limit, fetch_json, first_of, http_client, non_empty, number};
use crate::query::{GeocodeQuery, ReverseQuery, require_text};

const NAME: &str = "opencage";

/// The [OpenCage Geocoding API](https://opencagedata.com/api).
///
/// Requests go to `{url}/geocode/v1/json` with `q`, `key`, `language`, `limit`, `countrycode` and `bounds`.
/// A reverse query sends `q=lat,lng`. Per-query data key: `countrycode` (comma separated alpha-2 codes).
#[derive(Clone)]
pub struct OpenCage {
    client: reqwest::Client,
    url: String,
    api_key: Option<String>,
}

impl fmt::Debug for OpenCage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenCage")
            .field("url", &self.url)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

impl OpenCage {
    /// A provider for the endpoint `url` (see [`crate::endpoints`]).
    ///
    /// # Errors
    ///
    /// Fails when the HTTP client cannot be built.
    pub fn new(url: impl Into<String>, api_key: Option<String>, options: &HttpOptions) -> Result<Self> {
        Ok(Self {
            client: http_client(options, None)?,
            url: url.into().trim_end_matches('/').to_owned(),
            api_key: non_empty(api_key.as_deref()),
        })
    }

    async fn call(&self, params: Vec<(&'static str, String)>) -> Result<Vec<Address>> {
        let Some(key) = &self.api_key else {
            return Err(Error::Config("OPENCAGE_API_KEY is not set".to_owned()));
        };

        let request = self
            .client
            .get(format!("{}/geocode/v1/json", self.url))
            .query(&params)
            .query(&[("key", key.as_str())]);
        let body: Value = fetch_json(NAME, request).await?;

        Ok(body
            .get("results")
            .and_then(Value::as_array)
            .map(|results| results.iter().map(address_from).collect())
            .unwrap_or_default())
    }
}

impl Provider for OpenCage {
    fn name(&self) -> &str {
        NAME
    }

    fn geocode<'a>(&'a self, query: &'a GeocodeQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![
                ("q", require_text(query)?.to_owned()),
                ("limit", clamp_limit(query.limit, 100).to_string()),
                ("no_annotations", "0".to_owned()),
            ];

            if let Some(locale) = &query.locale {
                params.push(("language", locale.clone()));
            }

            if let Some(codes) = query.data.get("countrycode") {
                params.push(("countrycode", codes.to_lowercase()));
            }

            if let Some(bounds) = query.bounds {
                params.push((
                    "bounds",
                    format!("{},{},{},{}", bounds.west, bounds.south, bounds.east, bounds.north),
                ));
            }

            self.call(params).await
        })
    }

    fn reverse<'a>(&'a self, query: &'a ReverseQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![
                (
                    "q",
                    format!("{},{}", query.coordinates.latitude, query.coordinates.longitude),
                ),
                ("limit", "1".to_owned()),
                ("no_annotations", "0".to_owned()),
            ];

            if let Some(locale) = &query.locale {
                params.push(("language", locale.clone()));
            }

            self.call(params).await
        })
    }
}

fn address_from(result: &Value) -> Address {
    let mut address = Address::new(NAME);
    let geometry = result.get("geometry");

    address.coordinates = match (
        number(geometry.and_then(|value| value.get("lat"))),
        number(geometry.and_then(|value| value.get("lng"))),
    ) {
        (Some(latitude), Some(longitude)) => Coordinates::new(latitude, longitude).ok(),
        _ => None,
    };

    if let Some(bounds) = result.get("bounds") {
        let corner = |name: &str| {
            let point = bounds.get(name)?;

            Some((number(point.get("lat"))?, number(point.get("lng"))?))
        };

        if let (Some((north, east)), Some((south, west))) = (corner("northeast"), corner("southwest")) {
            address.bounds = Some(Bounds::new(south, west, north, east));
        }
    }

    address.formatted_address = non_empty(result.get("formatted").and_then(Value::as_str));
    address.timezone = non_empty(
        result
            .get("annotations")
            .and_then(|value| value.get("timezone"))
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str),
    );

    if let Some(components) = result.get("components") {
        address.street_number = first_of(components, &["house_number"]);
        address.street_name = first_of(components, &["road", "pedestrian", "footway", "path"]);
        address.sub_locality = first_of(components, &["suburb", "neighbourhood", "borough"]);
        address.locality = first_of(components, &["city", "town", "village", "municipality"]);
        address.postal_code = first_of(components, &["postcode"]);
        address.country = first_of(components, &["country"]);
        address.country_code = first_of(components, &["country_code"]).map(|code| code.to_uppercase());

        address.push_admin_level(
            1,
            first_of(components, &["state", "region"]),
            first_of(components, &["state_code"]),
        );
        address.push_admin_level(2, first_of(components, &["county", "state_district"]), None);
    }

    address
}

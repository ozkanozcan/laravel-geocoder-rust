use std::fmt;

use serde_json::Value;

use crate::cache::BoxFuture;
use crate::error::{Error, Result};
use crate::model::{Address, Bounds, Coordinates};
use crate::provider::{HttpOptions, Provider, clamp_limit, fetch_json, http_client, non_empty, number, text};
use crate::query::{GeocodeQuery, ReverseQuery, require_text};

const NAME: &str = "mapbox";

/// The [Mapbox Geocoding API v6](https://docs.mapbox.com/api/search/geocoding/).
///
/// Forward requests go to `{url}/search/geocode/v6/forward` and reverse requests to
/// `{url}/search/geocode/v6/reverse`, authenticated with `access_token`. Per-query data keys: `country`
/// (comma separated alpha-2 codes), `proximity` (`lon,lat`) and `types`. Mapbox allows more than one reverse
/// result only together with exactly one `types` value, so reverse queries ask for one result unless `types` is set.
#[derive(Clone)]
pub struct Mapbox {
    client: reqwest::Client,
    url: String,
    access_token: Option<String>,
}

impl fmt::Debug for Mapbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mapbox")
            .field("url", &self.url)
            .field("access_token", &self.access_token.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

impl Mapbox {
    /// A provider for the endpoint `url` (see [`crate::endpoints`]).
    ///
    /// # Errors
    ///
    /// Fails when the HTTP client cannot be built.
    pub fn new(url: impl Into<String>, access_token: Option<String>, options: &HttpOptions) -> Result<Self> {
        Ok(Self {
            client: http_client(options, None)?,
            url: url.into().trim_end_matches('/').to_owned(),
            access_token: non_empty(access_token.as_deref()),
        })
    }

    async fn call(&self, path: &str, params: Vec<(&'static str, String)>) -> Result<Vec<Address>> {
        let Some(token) = &self.access_token else {
            return Err(Error::Config("MAPBOX_ACCESS_TOKEN is not set".to_owned()));
        };

        let request = self
            .client
            .get(format!("{}/search/geocode/v6/{path}", self.url))
            .query(&params)
            .query(&[("access_token", token.as_str())]);
        let body: Value = fetch_json(NAME, request).await?;

        Ok(body
            .get("features")
            .and_then(Value::as_array)
            .map(|features| features.iter().map(address_from).collect())
            .unwrap_or_default())
    }
}

impl Provider for Mapbox {
    fn name(&self) -> &str {
        NAME
    }

    fn geocode<'a>(&'a self, query: &'a GeocodeQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![
                ("q", require_text(query)?.to_owned()),
                ("limit", clamp_limit(query.limit, 10).to_string()),
            ];

            if let Some(locale) = &query.locale {
                params.push(("language", locale.clone()));
            }

            for key in ["country", "proximity", "types"] {
                if let Some(value) = query.data.get(key) {
                    params.push((key, value.clone()));
                }
            }

            if let Some(bounds) = query.bounds {
                params.push((
                    "bbox",
                    format!("{},{},{},{}", bounds.west, bounds.south, bounds.east, bounds.north),
                ));
            }

            self.call("forward", params).await
        })
    }

    fn reverse<'a>(&'a self, query: &'a ReverseQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let types = query.data.get("types");
            let limit = if types.is_some() {
                clamp_limit(query.limit, 5)
            } else {
                1
            };
            let mut params = vec![
                ("longitude", query.coordinates.longitude.to_string()),
                ("latitude", query.coordinates.latitude.to_string()),
                ("limit", limit.to_string()),
            ];

            if let Some(locale) = &query.locale {
                params.push(("language", locale.clone()));
            }

            if let Some(types) = types {
                params.push(("types", types.clone()));
            }

            if let Some(country) = query.data.get("country") {
                params.push(("country", country.clone()));
            }

            self.call("reverse", params).await
        })
    }
}

fn name_of(context: &Value, key: &str) -> Option<String> {
    non_empty(context.get(key)?.get("name")?.as_str())
}

fn address_from(feature: &Value) -> Address {
    let mut address = Address::new(NAME);
    let properties = feature.get("properties").unwrap_or(&Value::Null);

    // Coordinates are [longitude, latitude].
    address.coordinates = feature
        .get("geometry")
        .and_then(|geometry| geometry.get("coordinates"))
        .and_then(Value::as_array)
        .and_then(|pair| match (number(pair.first()), number(pair.get(1))) {
            (Some(longitude), Some(latitude)) => Coordinates::new(latitude, longitude).ok(),
            _ => None,
        });

    if let Some(&[west, south, east, north]) = properties
        .get("bbox")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(|value| number(Some(value)))
                .collect::<Vec<_>>()
        })
        .as_deref()
    {
        address.bounds = Some(Bounds::new(south, west, north, east));
    }

    address.formatted_address = non_empty(properties.get("full_address").and_then(Value::as_str))
        .or_else(|| non_empty(properties.get("place_formatted").and_then(Value::as_str)));
    address.id = text(properties.get("mapbox_id").or_else(|| feature.get("id")));

    if let Some(context) = properties.get("context") {
        let street_address = context.get("address");

        address.street_number = street_address
            .and_then(|value| value.get("address_number"))
            .and_then(Value::as_str)
            .and_then(|value| non_empty(Some(value)));
        address.street_name = street_address
            .and_then(|value| value.get("street_name"))
            .and_then(Value::as_str)
            .and_then(|value| non_empty(Some(value)))
            .or_else(|| name_of(context, "street"));
        address.postal_code = name_of(context, "postcode");
        address.locality = name_of(context, "place").or_else(|| name_of(context, "locality"));
        address.sub_locality = name_of(context, "neighborhood").or_else(|| {
            if address.locality == name_of(context, "locality") {
                None
            } else {
                name_of(context, "locality")
            }
        });

        let region = context.get("region");

        address.push_admin_level(
            1,
            name_of(context, "region"),
            region
                .and_then(|value| value.get("region_code"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        );
        address.push_admin_level(2, name_of(context, "district"), None);
        address.country = name_of(context, "country");
        address.country_code = context
            .get("country")
            .and_then(|value| value.get("country_code"))
            .and_then(Value::as_str)
            .map(str::to_uppercase);
    }

    // A feature that is itself a street, place or similar has no context entry for itself.
    let feature_type = properties.get("feature_type").and_then(Value::as_str);
    let own_name = non_empty(properties.get("name").and_then(Value::as_str));

    match feature_type {
        Some("street") if address.street_name.is_none() => address.street_name = own_name,
        Some("place") if address.locality.is_none() => address.locality = own_name,
        Some("postcode") if address.postal_code.is_none() => address.postal_code = own_name,
        Some("country") if address.country.is_none() => address.country = own_name,
        _ => {}
    }

    address
}

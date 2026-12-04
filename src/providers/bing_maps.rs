use std::fmt;

use serde_json::Value;

use crate::cache::BoxFuture;
use crate::error::{Error, Result};
use crate::model::{Address, Bounds, Coordinates};
use crate::provider::{HttpOptions, Provider, clamp_limit, fetch_json, first_of, http_client, non_empty, number};
use crate::query::{GeocodeQuery, ReverseQuery, require_text};

const NAME: &str = "bing_maps";

/// The [Bing Maps Locations API](https://learn.microsoft.com/en-us/bingmaps/rest-services/locations/find-a-location-by-query).
///
/// **Availability.** Microsoft retired Bing Maps for Enterprise for free (Basic) accounts and keeps it for
/// Enterprise accounts until 30 June 2028, then points to Azure Maps. This provider only works with an
/// Enterprise key; new projects should pick another provider.
///
/// Forward requests go to `{url}/REST/v1/Locations?query=...` and reverse requests to
/// `{url}/REST/v1/Locations/{lat},{lon}`, authenticated with `key`.
#[derive(Clone)]
pub struct BingMaps {
    client: reqwest::Client,
    url: String,
    api_key: Option<String>,
}

impl fmt::Debug for BingMaps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BingMaps")
            .field("url", &self.url)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

impl BingMaps {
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

    async fn call(&self, path: String, params: Vec<(&'static str, String)>) -> Result<Vec<Address>> {
        let Some(key) = &self.api_key else {
            return Err(Error::Config("BING_MAPS_API_KEY is not set".to_owned()));
        };

        let request = self
            .client
            .get(format!("{}/REST/v1/{path}", self.url))
            .query(&params)
            .query(&[("key", key.as_str())]);
        let body: Value = fetch_json(NAME, request).await?;

        Ok(body
            .get("resourceSets")
            .and_then(Value::as_array)
            .and_then(|sets| sets.first())
            .and_then(|set| set.get("resources"))
            .and_then(Value::as_array)
            .map(|resources| resources.iter().map(address_from).collect())
            .unwrap_or_default())
    }
}

impl Provider for BingMaps {
    fn name(&self) -> &str {
        NAME
    }

    fn geocode<'a>(&'a self, query: &'a GeocodeQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![
                ("query", require_text(query)?.to_owned()),
                ("maxResults", clamp_limit(query.limit, 20).to_string()),
                ("include", "ciso2".to_owned()),
                ("includeNeighborhood", "1".to_owned()),
            ];

            if let Some(locale) = &query.locale {
                params.push(("culture", locale.clone()));
            }

            if let Some(bounds) = query.bounds {
                params.push((
                    "umv",
                    format!("{},{},{},{}", bounds.south, bounds.west, bounds.north, bounds.east),
                ));
            }

            self.call("Locations".to_owned(), params).await
        })
    }

    fn reverse<'a>(&'a self, query: &'a ReverseQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![("include", "ciso2".to_owned()), ("includeNeighborhood", "1".to_owned())];

            if let Some(locale) = &query.locale {
                params.push(("culture", locale.clone()));
            }

            let path = format!(
                "Locations/{},{}",
                query.coordinates.latitude, query.coordinates.longitude
            );
            let mut addresses = self.call(path, params).await?;

            addresses.truncate(query.limit.unwrap_or(usize::MAX));

            Ok(addresses)
        })
    }
}

fn address_from(resource: &Value) -> Address {
    let mut address = Address::new(NAME);

    // Both `point.coordinates` and `bbox` are in latitude-first order.
    address.coordinates = resource
        .get("point")
        .and_then(|point| point.get("coordinates"))
        .and_then(Value::as_array)
        .and_then(|pair| match (number(pair.first()), number(pair.get(1))) {
            (Some(latitude), Some(longitude)) => Coordinates::new(latitude, longitude).ok(),
            _ => None,
        });

    if let Some(&[south, west, north, east]) = resource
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

    if let Some(parts) = resource.get("address") {
        address.formatted_address = first_of(parts, &["formattedAddress"]);
        address.street_name = first_of(parts, &["addressLine"]);
        address.sub_locality = first_of(parts, &["neighborhood"]);
        address.locality = first_of(parts, &["locality"]);
        address.postal_code = first_of(parts, &["postalCode"]);
        address.country = first_of(parts, &["countryRegion"]);
        address.country_code = first_of(parts, &["countryRegionIso2"]);

        let state = first_of(parts, &["adminDistrict"]);

        address.push_admin_level(1, state.clone(), state);

        let county = first_of(parts, &["adminDistrict2"]);

        address.push_admin_level(2, county.clone(), county);
    }

    address
}

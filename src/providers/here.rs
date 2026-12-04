use std::fmt;

use serde_json::Value;

use crate::cache::BoxFuture;
use crate::error::{Error, Result};
use crate::model::{Address, Bounds, Coordinates};
use crate::provider::{HttpOptions, Provider, clamp_limit, fetch_json, first_of, http_client, non_empty, number, text};
use crate::query::{GeocodeQuery, ReverseQuery, require_text};

const NAME: &str = "here";

/// The [HERE Geocoding and Search API v7](https://docs.here.com/geocoding-and-search/reference/get_geocode.md).
///
/// Forward requests go to `{geocode_url}/v1/geocode` and reverse requests to `{revgeocode_url}/v1/revgeocode`,
/// authenticated with the `apiKey` query parameter (the API key flavor; OAuth bearer tokens are not supported).
/// HERE reports ISO 3166-1 alpha-3 country codes, so [`Address::country_code`] holds three letters for this
/// provider. Per-query data key: `countries` (comma separated alpha-3 codes, sent as `in=countryCode:...`).
#[derive(Clone)]
pub struct Here {
    client: reqwest::Client,
    geocode_url: String,
    revgeocode_url: String,
    api_key: Option<String>,
}

impl fmt::Debug for Here {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Here")
            .field("geocode_url", &self.geocode_url)
            .field("revgeocode_url", &self.revgeocode_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

impl Here {
    /// A provider for the two endpoints (see [`crate::endpoints`]).
    ///
    /// # Errors
    ///
    /// Fails when the HTTP client cannot be built.
    pub fn new(
        geocode_url: impl Into<String>,
        revgeocode_url: impl Into<String>,
        api_key: Option<String>,
        options: &HttpOptions,
    ) -> Result<Self> {
        Ok(Self {
            client: http_client(options, None)?,
            geocode_url: geocode_url.into().trim_end_matches('/').to_owned(),
            revgeocode_url: revgeocode_url.into().trim_end_matches('/').to_owned(),
            api_key: non_empty(api_key.as_deref()),
        })
    }

    async fn call(&self, url: String, params: Vec<(&'static str, String)>) -> Result<Vec<Address>> {
        let Some(key) = &self.api_key else {
            return Err(Error::Config("HERE_API_KEY is not set".to_owned()));
        };

        let request = self.client.get(url).query(&params).query(&[("apiKey", key.as_str())]);
        let body: Value = fetch_json(NAME, request).await?;

        Ok(body
            .get("items")
            .and_then(Value::as_array)
            .map(|items| items.iter().map(address_from).collect())
            .unwrap_or_default())
    }
}

impl Provider for Here {
    fn name(&self) -> &str {
        NAME
    }

    fn geocode<'a>(&'a self, query: &'a GeocodeQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![
                ("q", require_text(query)?.to_owned()),
                ("limit", clamp_limit(query.limit, 100).to_string()),
            ];

            if let Some(locale) = &query.locale {
                params.push(("lang", locale.clone()));
            }

            if let Some(countries) = query.data.get("countries") {
                params.push(("in", format!("countryCode:{}", countries.to_uppercase())));
            } else if let Some(bounds) = query.bounds {
                params.push((
                    "in",
                    format!("bbox:{},{},{},{}", bounds.west, bounds.south, bounds.east, bounds.north),
                ));
            }

            self.call(format!("{}/v1/geocode", self.geocode_url), params).await
        })
    }

    fn reverse<'a>(&'a self, query: &'a ReverseQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![
                (
                    "at",
                    format!("{},{}", query.coordinates.latitude, query.coordinates.longitude),
                ),
                ("limit", clamp_limit(query.limit, 100).to_string()),
            ];

            if let Some(locale) = &query.locale {
                params.push(("lang", locale.clone()));
            }

            self.call(format!("{}/v1/revgeocode", self.revgeocode_url), params)
                .await
        })
    }
}

fn address_from(item: &Value) -> Address {
    let mut address = Address::new(NAME);
    let position = item.get("position");

    address.coordinates = match (
        number(position.and_then(|value| value.get("lat"))),
        number(position.and_then(|value| value.get("lng"))),
    ) {
        (Some(latitude), Some(longitude)) => Coordinates::new(latitude, longitude).ok(),
        _ => None,
    };

    if let Some(view) = item.get("mapView")
        && let (Some(west), Some(south), Some(east), Some(north)) = (
            number(view.get("west")),
            number(view.get("south")),
            number(view.get("east")),
            number(view.get("north")),
        )
    {
        address.bounds = Some(Bounds::new(south, west, north, east));
    }

    address.id = text(item.get("id"));

    if let Some(parts) = item.get("address") {
        address.formatted_address = first_of(parts, &["label"]);
        address.street_number = first_of(parts, &["houseNumber"]);
        address.street_name = first_of(parts, &["street"]);
        address.sub_locality = first_of(parts, &["district", "subdistrict"]);
        address.locality = first_of(parts, &["city"]);
        address.postal_code = first_of(parts, &["postalCode"]);
        address.country = first_of(parts, &["countryName"]);
        address.country_code = first_of(parts, &["countryCode"]);

        address.push_admin_level(1, first_of(parts, &["state"]), first_of(parts, &["stateCode"]));
        address.push_admin_level(2, first_of(parts, &["county"]), first_of(parts, &["countyCode"]));
    }

    address.timezone = non_empty(
        item.get("timeZone")
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str),
    );

    address
}

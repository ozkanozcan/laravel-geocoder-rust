use std::fmt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::cache::BoxFuture;
use crate::error::{Error, Result};
use crate::model::{Address, Bounds, Coordinates};
use crate::provider::{HttpOptions, Provider, fetch_json, first_of, http_client, non_empty, number, text};
use crate::query::{GeocodeQuery, ReverseQuery, require_text};

const NAME: &str = "nominatim";

/// [Nominatim](https://nominatim.org/release-docs/latest/api/Search/), the OpenStreetMap geocoder.
///
/// The public server's [usage policy](https://operations.osmfoundation.org/policies/nominatim/) requires an
/// identifying `User-Agent` (or Referer), at most one request per second, and caching. The user agent is therefore
/// mandatory here, requests are spaced by `min_interval` (one second by default), and [`crate::Geocoder`]
/// caches results. Point `url` at your own Nominatim server to lift the limits.
///
/// Per-query data keys: `countrycodes` (comma separated alpha-2 codes), `zoom` (reverse only).
pub struct Nominatim {
    client: reqwest::Client,
    url: String,
    referer: Option<String>,
    min_interval: Duration,
    next_slot: Mutex<Instant>,
}

impl fmt::Debug for Nominatim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Nominatim")
            .field("url", &self.url)
            .field("min_interval", &self.min_interval)
            .finish_non_exhaustive()
    }
}

impl Nominatim {
    /// A provider for the server at `url` (see [`crate::endpoints`]).
    ///
    /// # Errors
    ///
    /// Fails when `user_agent` is empty or the HTTP client cannot be built.
    pub fn new(
        url: impl Into<String>,
        user_agent: impl AsRef<str>,
        referer: Option<String>,
        options: &HttpOptions,
    ) -> Result<Self> {
        let user_agent = user_agent.as_ref().trim();

        if user_agent.is_empty() {
            return Err(Error::Config(
                "Nominatim requires an identifying user agent, for example NOMINATIM_USER_AGENT=\"MyApp/1.0 (me@example.com)\""
                    .to_owned(),
            ));
        }

        Ok(Self {
            client: http_client(options, Some(user_agent))?,
            url: url.into().trim_end_matches('/').to_owned(),
            referer: non_empty(referer.as_deref()),
            min_interval: Duration::from_secs(1),
            next_slot: Mutex::new(Instant::now()),
        })
    }

    /// Space requests by at least this long. Use [`Duration::ZERO`] for your own server.
    #[must_use]
    pub const fn with_min_interval(mut self, interval: Duration) -> Self {
        self.min_interval = interval;

        self
    }

    /// Wait until this request may be sent without breaking the rate limit.
    async fn throttle(&self) {
        if self.min_interval.is_zero() {
            return;
        }

        let wait = {
            let mut next = self.next_slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = Instant::now();
            let start = (*next).max(now);

            *next = start + self.min_interval;

            start - now
        };

        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }

    async fn call(&self, path: &str, params: Vec<(&'static str, String)>) -> Result<Value> {
        self.throttle().await;

        let mut request = self
            .client
            .get(format!("{}/{path}", self.url))
            .query(&[("format", "jsonv2"), ("addressdetails", "1")])
            .query(&params);

        if let Some(referer) = &self.referer {
            request = request.header(reqwest::header::REFERER, referer);
        }

        fetch_json(NAME, request).await
    }
}

impl Provider for Nominatim {
    fn name(&self) -> &str {
        NAME
    }

    fn geocode<'a>(&'a self, query: &'a GeocodeQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![
                ("q", require_text(query)?.to_owned()),
                ("limit", query.limit.unwrap_or(5).clamp(1, 40).to_string()),
            ];

            if let Some(locale) = &query.locale {
                params.push(("accept-language", locale.clone()));
            }

            if let Some(codes) = query.data.get("countrycodes") {
                params.push(("countrycodes", codes.to_lowercase()));
            }

            if let Some(bounds) = query.bounds {
                params.push((
                    "viewbox",
                    format!("{},{},{},{}", bounds.west, bounds.north, bounds.east, bounds.south),
                ));
            }

            let body = self.call("search", params).await?;

            Ok(body
                .as_array()
                .map(|items| items.iter().map(address_from).collect())
                .unwrap_or_default())
        })
    }

    fn reverse<'a>(&'a self, query: &'a ReverseQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut params = vec![
                ("lat", query.coordinates.latitude.to_string()),
                ("lon", query.coordinates.longitude.to_string()),
            ];

            if let Some(locale) = &query.locale {
                params.push(("accept-language", locale.clone()));
            }

            if let Some(zoom) = query.data.get("zoom") {
                params.push(("zoom", zoom.clone()));
            }

            let body = self.call("reverse", params).await?;

            // An unknown place is answered with an `error` member, not with an HTTP error.
            if body.get("error").is_some() || !body.is_object() {
                return Ok(Vec::new());
            }

            Ok(vec![address_from(&body)])
        })
    }
}

fn address_from(item: &Value) -> Address {
    let mut address = Address::new(NAME);

    address.coordinates = match (number(item.get("lat")), number(item.get("lon"))) {
        (Some(latitude), Some(longitude)) => Coordinates::new(latitude, longitude).ok(),
        _ => None,
    };

    // The documented order is south, north, west, east.
    if let Some(&[south, north, west, east]) = item
        .get("boundingbox")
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

    address.formatted_address = non_empty(item.get("display_name").and_then(Value::as_str));
    address.id = text(item.get("place_id"));

    if let Some(parts) = item.get("address") {
        address.street_number = first_of(parts, &["house_number"]);
        address.street_name = first_of(parts, &["road", "pedestrian", "footway", "path", "cycleway"]);
        address.sub_locality = first_of(
            parts,
            &["suburb", "neighbourhood", "city_district", "quarter", "borough"],
        );
        address.locality = first_of(parts, &["city", "town", "village", "municipality", "hamlet"]);
        address.postal_code = first_of(parts, &["postcode"]);
        address.country = first_of(parts, &["country"]);
        address.country_code = first_of(parts, &["country_code"]).map(|code| code.to_uppercase());

        let state_code =
            first_of(parts, &["ISO3166-2-lvl4"]).map(|code| code.rsplit('-').next().unwrap_or(&code).to_owned());

        address.push_admin_level(1, first_of(parts, &["state", "region"]), state_code);
        address.push_admin_level(2, first_of(parts, &["county", "state_district"]), None);
    }

    address
}

use std::fmt;
use std::net::IpAddr;

use serde_json::Value;

use crate::cache::BoxFuture;
use crate::error::{Error, Result};
use crate::model::{Address, Coordinates};
use crate::provider::{HttpOptions, Provider, fetch_json, http_client, non_empty, number, text};
use crate::query::{GeocodeQuery, ReverseQuery};

const NAME: &str = "geo_plugin";

/// [GeoPlugin](https://www.geoplugin.com/docs), an IP address geolocation service.
///
/// It only answers [`Provider::geocode`] for IP addresses (the PHP package's default chain has it as the last
/// resort); other texts and reverse queries fail with [`Error::UnsupportedOperation`], which a
/// [`crate::ChainProvider`] skips. The request is `GET {url}?ip=...`; a paid plan adds its key as `auth`.
/// GeoPlugin's data is derived from MaxMind GeoLite and requires attribution (see their terms). Private and
/// loopback addresses produce an empty result.
#[derive(Clone)]
pub struct GeoPlugin {
    client: reqwest::Client,
    url: String,
    auth_key: Option<String>,
}

impl fmt::Debug for GeoPlugin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeoPlugin")
            .field("url", &self.url)
            .field("auth_key", &self.auth_key.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

impl GeoPlugin {
    /// A provider for the endpoint `url` (see [`crate::endpoints`]).
    ///
    /// # Errors
    ///
    /// Fails when the HTTP client cannot be built.
    pub fn new(url: impl Into<String>, auth_key: Option<String>, options: &HttpOptions) -> Result<Self> {
        Ok(Self {
            client: http_client(options, None)?,
            url: url.into(),
            auth_key: non_empty(auth_key.as_deref()),
        })
    }
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_documentation())
        }
        IpAddr::V6(ip) => !(ip.is_loopback() || ip.is_unspecified() || (ip.segments()[0] & 0xfe00) == 0xfc00),
    }
}

impl Provider for GeoPlugin {
    fn name(&self) -> &str {
        NAME
    }

    fn geocode<'a>(&'a self, query: &'a GeocodeQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let Ok(ip) = query.text.trim().parse::<IpAddr>() else {
                return Err(Error::UnsupportedOperation {
                    provider: NAME.to_owned(),
                    message: "only IP addresses can be geocoded".to_owned(),
                });
            };

            if !is_public(ip) {
                return Ok(Vec::new());
            }

            let mut params = vec![("ip", ip.to_string())];

            if let Some(key) = &self.auth_key {
                params.push(("auth", key.clone()));
            }

            if let Some(locale) = &query.locale {
                params.push(("lang", locale.clone()));
            }

            let body: Value = fetch_json(NAME, self.client.get(&self.url).query(&params)).await?;

            Ok(address_from(&body).into_iter().collect())
        })
    }

    fn reverse<'a>(&'a self, _query: &'a ReverseQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async {
            Err(Error::UnsupportedOperation {
                provider: NAME.to_owned(),
                message: "reverse geocoding is not available".to_owned(),
            })
        })
    }
}

fn address_from(body: &Value) -> Option<Address> {
    let coordinates = Coordinates::new(
        number(body.get("geoplugin_latitude"))?,
        number(body.get("geoplugin_longitude"))?,
    )
    .ok()?;
    let mut address = Address::new(NAME);
    let string = |key: &str| text(body.get(key));

    address.coordinates = Some(coordinates);
    address.locality = string("geoplugin_city");
    address.country = string("geoplugin_countryName");
    address.country_code = string("geoplugin_countryCode");
    address.timezone = string("geoplugin_timezone");
    address.postal_code = string("geoplugin_postal_code");

    address.push_admin_level(
        1,
        string("geoplugin_regionName").or_else(|| string("geoplugin_region")),
        string("geoplugin_regionCode"),
    );

    Some(address)
}

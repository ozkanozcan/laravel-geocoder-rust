# laravel-geocoder

> Part of **OzSuite**, open-source packages for Laravel Rust by Özkan Özcan. A community package, not an official Laravel package. See [all OzSuite packages](https://github.com/ozkanozcan/laravel-rust-packages).

Geocoding and reverse geocoding for [Laravel Rust](https://laravel.com/rust): an address, a place name or an IP address
to coordinates, and coordinates to an address, through Google Maps, Nominatim (OpenStreetMap), Mapbox, OpenCage, HERE,
Bing Maps and GeoPlugin, with a provider chain, caching, a result limit, locales and GeoJSON, WKT, WKB, GPX and KML
dumpers. The core works without the framework.

Laravel Rust counterpart of [`toin0u/geocoder-laravel`](https://github.com/geocoder-php/GeocoderLaravel)
(GeocoderLaravel), by Mike Bronner and Antoine Corcy, which wraps
[`willdurand/geocoder`](https://github.com/geocoder-php/Geocoder) by William Durand. Thank you to the authors and
maintainers of both.

> **Beta notice.** Laravel Rust (`laravel-rust` 0.1.x and 0.2.x) is in beta and its API may change before 1.0. All framework
> code in this crate lives in the `integration` module behind the `laravel` feature, so a framework change only
> touches that layer. The geocoding core does not depend on the framework.

## Installation

```shell
cargo add laravel-geocoder
```

Use only the core, without Laravel Rust:

```shell
cargo add laravel-geocoder --no-default-features
```

## Register the provider

Laravel Rust has no package auto-discovery. Add the provider in `src/app.rs`:

```rust
use laravel::Application;
use laravel_geocoder::GeocoderServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(GeocoderServiceProvider);
})
```

The provider registers the `geocoder` config section, a `Geocoder` singleton in the container and the
`geocoder:geocode` and `geocoder:reverse` commands.

## Configuration

Settings are read from the environment. Put them in `.env`:

| Variable | Default | Meaning |
| --- | --- | --- |
| `GEOCODER_PROVIDERS` | `google_maps,geo_plugin` | Providers, comma separated, in the order they are asked: `google_maps`, `nominatim`, `mapbox`, `opencage`, `here`, `bing_maps`, `geo_plugin`. With more than one, a `chain` provider is the default and each provider stays selectable with `using("name")`. |
| `GEOCODER_CACHE` | `true` | Cache results in the framework cache. |
| `GEOCODER_CACHE_STORE` | default store | Name of the cache store (`geocoder.cache.store` in the PHP package). |
| `GEOCODER_CACHE_DURATION` | `9999999` | Seconds a result stays cached (`geocoder.cache.duration`). |
| `GEOCODER_LIMIT` | `5` | Default result limit. |
| `GEOCODER_LOCALE` | none | Default result language, for example `en` or `tr`. |
| `GEOCODER_TIMEOUT` / `GEOCODER_CONNECT_TIMEOUT` | `10` / `5` | Seconds. |
| `GOOGLE_MAPS_API_KEY` | none | Google Maps key. |
| `GOOGLE_MAPS_LOCALE` | `us` | Google region bias, a ccTLD (the PHP package's variable name). |
| `NOMINATIM_USER_AGENT` | none | **Required** for Nominatim: an identifying user agent, for example `MyApp/1.0 (me@example.com)`. |
| `NOMINATIM_REFERER` | none | Optional Referer. |
| `NOMINATIM_URL` | `https://nominatim.openstreetmap.org` | Use your own server to lift the public limits. |
| `NOMINATIM_MIN_INTERVAL_MS` | `1000` | Minimum time between Nominatim requests (the public server allows one per second). |
| `MAPBOX_ACCESS_TOKEN` | none | Mapbox token. |
| `OPENCAGE_API_KEY` | none | OpenCage key. |
| `HERE_API_KEY` | none | HERE API key. |
| `BING_MAPS_API_KEY` | none | Bing Maps key (Enterprise accounts only). |
| `GEOPLUGIN_AUTH_KEY` | none | GeoPlugin key for paid plans. |
| `GOOGLE_MAPS_URL`, `MAPBOX_URL`, `OPENCAGE_URL`, `HERE_GEOCODE_URL`, `HERE_REVGEOCODE_URL`, `BING_MAPS_URL`, `GEOPLUGIN_URL` | provider defaults | Endpoint overrides, for proxies and tests. |

A provider whose key is missing fails when it is asked, not at boot, so a chain falls back to the next one. API keys
never appear in logs, errors or `Debug` output; request URLs (which carry the key) are stripped from transport errors.

## Usage with Laravel Rust

```rust
use laravel_geocoder::{Geocoder, integration};

// Anywhere inside the application scope (handlers, jobs, commands):
let results = integration::geocode("1600 Amphitheatre Parkway, Mountain View, CA").await?;

if let Some(address) = results.first() {
    println!("{:?} {:?}", address.latitude(), address.longitude());
}

// Or take the service from the container and configure a copy:
let geocoder = laravel::resolve::<Geocoder>().await?;
let berlin = geocoder
    .using("nominatim")?
    .limit(1)
    .locale("de")
    .reverse(52.5200, 13.4050)
    .await?;
```

`Geocoder` is immutable: `using`, `limit`, `locale` and `do_not_cache` return a configured copy, so one caller never
changes what another caller sees (the PHP aggregator is stateful). The service's limit and locale fill in what a
query leaves unset.

```rust
use laravel_geocoder::{Bounds, GeocodeQuery};

let query = GeocodeQuery::new("Kings Road")
    .with_locale("en-GB")
    .with_limit(3)
    .with_bounds(Bounds::new(51.4, -0.3, 51.6, 0.0))
    .with_data("countrycodes", "gb"); // provider specific options

let results = geocoder.geocode_query(query).await?;
```

Dump results (`geojson`, `gpx`, `kml`, `wkb`, `wkt`):

```rust
let geojson: Option<String> = results.to_json();            // first result, GeoJSON Feature
let wkt: Vec<String> = results.dump("wkt")?;                 // one string per result
let collection = results.to_feature_collection();           // all results, one FeatureCollection
```

Skip the cache for one query with `geocoder.do_not_cache().geocode("...")`.

Commands:

```shell
cargo run -- geocoder:geocode "Anitkabir, Ankara" --provider nominatim --format geojson
cargo run -- geocoder:reverse 39.925 32.836 --limit 1
```

## Usage without the framework

```rust
use laravel_geocoder::{CacheOptions, Geocoder, HttpOptions, MemoryCache, Nominatim, endpoints};

let geocoder = Geocoder::builder()
    .provider(Nominatim::new(endpoints::NOMINATIM, "MyApp/1.0 (me@example.com)", None, &HttpOptions::default())?)
    .cache(MemoryCache::new(), CacheOptions::default())
    .build();
let results = geocoder.geocode("Anitkabir, Ankara").await?;
```

Chain providers with `ChainProvider` and register it first; implement the `Provider` trait for a provider of your own
and the `GeocodeCache` trait to cache in Redis or a database.

## Providers

| Provider | Name | Official documentation | Notes |
| --- | --- | --- | --- |
| Google Maps | `google_maps` | <https://developers.google.com/maps/documentation/geocoding/requests-geocoding>, <https://developers.google.com/maps/documentation/geocoding/requests-reverse-geocoding> | Needs a key. Query data: `region`, `components`, `result_type` (reverse). |
| Nominatim | `nominatim` | <https://nominatim.org/release-docs/latest/api/Search/>, <https://nominatim.org/release-docs/latest/api/Reverse/>, <https://operations.osmfoundation.org/policies/nominatim/> | Free. User agent required, 1 request per second, cache results. Query data: `countrycodes`, `zoom`. |
| Mapbox | `mapbox` | <https://docs.mapbox.com/api/search/geocoding/> | Geocoding API v6. Query data: `country`, `proximity`, `types`. |
| OpenCage | `opencage` | <https://opencagedata.com/api> | Query data: `countrycode`. |
| HERE | `here` | <https://docs.here.com/geocoding-and-search/reference/get_geocode.md>, <https://docs.here.com/geocoding-and-search/reference/get_revgeocode.md> | Geocoding and Search API v7, API key. Country codes are ISO alpha-3. Query data: `countries`. |
| Bing Maps | `bing_maps` | <https://learn.microsoft.com/en-us/bingmaps/rest-services/locations/find-a-location-by-query> | Retired for free accounts, available to Enterprise accounts until 30 June 2028 (Microsoft points to Azure Maps). |
| GeoPlugin | `geo_plugin` | <https://www.geoplugin.com/docs> | IP addresses only. Data derived from MaxMind GeoLite requires attribution. |

## Coverage of `toin0u/geocoder-laravel`

| Feature of the PHP package | Status |
| --- | --- |
| Service provider, config file, container binding `geocoder` | Done (`GeocoderServiceProvider`, `GeocoderConfig`, `Geocoder` singleton). No package auto-discovery exists in Laravel Rust. |
| `Geocoder` facade | Done as `Inject<Geocoder>`, `laravel::resolve::<Geocoder>()` and the `integration::geocode` / `integration::reverse` helpers. |
| `geocode()`, `reverse()`, `geocodeQuery()`, `reverseQuery()` | Done. |
| `using()`, `limit()`, `getLimit()`, `locale()`, `getName()`, `getProviders()` | Done (immutable copies instead of a stateful aggregator). |
| `registerProvider()`, `registerProviders()` | Done at build time (`GeocoderBuilder`); not on a live instance. |
| `get()`, `all()`, `toJson()` | Done (`Results`). |
| `dump()` with geojson, gpx, kml, wkb, wkt, `InvalidDumperException` | Done. WKB is returned as hex text (`Wkb::bytes` gives the bytes); GeoJSON uses the RFC 7946 `bbox` member. |
| `doNotCache()`, cache store, cache duration | Done. |
| Cache key hashing, hash collision guard, empty results not cached | Done. |
| `Chain` provider and the `providers` config chain | Done (`ChainProvider`, `GEOCODER_PROVIDERS`). Also errors when every provider failed. |
| Providers Google Maps, GeoPlugin (default config) | Done. |
| Provider arguments in config (`env('GOOGLE_MAPS_LOCALE')`, API key) | Done as environment variables. |
| Container bound providers (`Nominatim::withOpenStreetMapServer` ...) | Done differently: implement `Provider` or construct a provider and register it on the builder. |
| Further providers of the PHP ecosystem (Nominatim, Mapbox, OpenCage, HERE, Bing) | Done. About 30 other providers (ArcGIS, LocationIQ, GeoNames, MapQuest, Yandex, TomTom, ...) are not ported. |
| `LaravelHttpClient` PSR-18 adapter and the `adapter` config | Not applicable: HTTP goes through `reqwest` (timeouts configurable); tests use a mock server. |
| `auto_register_serializable_classes` (Laravel 13 cache) | Not applicable: results are stored as JSON, not PHP serialized objects. |
| `reader` config and the GeoIP2 / MaxMind binary providers | Not done. See `laravel-geoip` for local MaxMind databases. |
| Logging of chain failures | Done through `tracing`. |
| Commands | Added: `geocoder:geocode`, `geocoder:reverse` (the PHP package has none). |

Estimated coverage of the PHP package's features, counting its listed features and the provider families above:
about 80 percent (the main gap is the number of providers).

## Feature flags

| Feature | Default | Meaning |
| --- | --- | --- |
| `laravel` | on | The Laravel Rust integration: config section, provider, framework cache adapter, commands. |

## Testing

```shell
cargo test
cargo test --no-default-features
```

No test talks to a real service: the providers run against a mock server that answers in each service's documented
format, the service against in-process fake providers, and the Laravel integration through the framework's own
testing utilities.

## OzSuite packages

OzSuite is a family of open-source packages for Laravel Rust, maintained by Özkan Özcan. The full, up-to-date list lives at [ozkanozcan/laravel-rust-packages](https://github.com/ozkanozcan/laravel-rust-packages).

## Support and custom work

This package is built and maintained by [Özkan Özcan](https://ozkanozcan.com). See it running in the
[live demo](https://rustdemo.ozkanozcan.com).

Need a fix sooner, a custom feature, a port of another Laravel package, or a project moved to Laravel Rust?
[Hire me](https://ozkanozcan.com/laravel-rust/?utm_source=github&utm_medium=readme&utm_campaign=laravel-geocoder-rust): I reply within one working day.

## License

MIT. See [LICENSE](LICENSE). The API mirrors `toin0u/geocoder-laravel` (MIT, Copyright (c) 2013-2015 Antoine Corcy);
its notice is in [NOTICE](NOTICE).

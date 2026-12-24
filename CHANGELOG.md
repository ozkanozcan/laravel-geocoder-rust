# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/) (0.x releases may change the API between minor versions).

## [0.1.4] - 2026-12-25

### Changed

- Accept Laravel Rust 0.5 as well as 0.1 to 0.4 (`laravel-rust = ">=0.1, <0.6"`). No code changes; the package builds
  and its tests pass on 0.5.

## [0.1.3] - 2026-12-18

### Changed

- The `laravel` feature now accepts Laravel Rust 0.4 as well as 0.1 to 0.3 (`laravel-rust = ">=0.1, <0.5"`). No
  code changes; the package builds and its tests pass on 0.4.

## [0.1.2] - 2026-12-09

### Changed

- The `laravel` feature now accepts Laravel Rust 0.3 as well as 0.1 and 0.2 (`laravel-rust = ">=0.1, <0.4"`). No
  code changes; the package builds and its tests pass on 0.3.

## [0.1.1] - 2026-12-05

### Changed

- The `laravel` feature now accepts Laravel Rust 0.2 as well as 0.1 (`laravel-rust = ">=0.1, <0.3"`). No code
  changes; the package builds and its tests pass on both lines.

## [0.1.0] - 2026-12-04

First release. A Rust counterpart of the PHP package `toin0u/geocoder-laravel` (GeocoderLaravel) and the library
`willdurand/geocoder` it wraps.

### Added

- `Geocoder` service: `geocode`, `reverse`, `geocode_query`, `reverse_query`, `using`, `limit`, `locale`,
  `do_not_cache`, `name`, `provider_names`; immutable and cheap to clone.
- Providers: `GoogleMaps`, `Nominatim` (mandatory user agent, one request per second by default), `Mapbox`
  (Geocoding API v6), `OpenCage`, `Here` (Geocoding and Search API v7), `BingMaps` (Enterprise accounts only) and
  `GeoPlugin` (IP addresses). `Provider` trait for custom providers.
- `ChainProvider`: asks providers in order, skips failures, and reports `Error::ChainFailed` when every provider
  failed.
- Result caching with a pluggable `GeocodeCache` (`MemoryCache` included), hash collision check and no caching of
  empty answers.
- `Results` with `get`, `first`, `dump`, `to_json` and `to_feature_collection`; dumpers `GeoJson`, `Gpx`, `Kml`,
  `Wkb` and `Wkt`.
- `laravel` feature (default): `GeocoderConfig` section (`GEOCODER_*` and per provider variables),
  `GeocoderServiceProvider` (singleton, framework cache adapter with an optional named store), `geocode` and
  `reverse` helpers and the `geocoder:geocode` and `geocoder:reverse` commands.

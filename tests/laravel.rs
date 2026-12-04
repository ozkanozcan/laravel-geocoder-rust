//! The Laravel Rust integration: provider, config section, container, framework cache and the commands.
#![cfg(feature = "laravel")]

use std::time::Duration;

use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use laravel_geocoder::integration::{geocode, reverse};
use laravel_geocoder::{Geocoder, GeocoderConfig, GeocoderServiceProvider};
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const GOOGLE_KEY: &str = "google-secret-key-1";

fn configure(server: &MockServer) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(GeocoderServiceProvider);
        })
        .with_env("GEOCODER_PROVIDERS", "nominatim")
        .with_env("NOMINATIM_URL", server.uri())
        .with_env("NOMINATIM_USER_AGENT", "Test/1.0")
        .with_env("NOMINATIM_MIN_INTERVAL_MS", "0")
}

fn nominatim_hit() -> serde_json::Value {
    json!([{
        "place_id": 1, "lat": "39.925", "lon": "32.836", "display_name": "Anitkabir, Ankara",
        "address": { "road": "Akdeniz Caddesi", "city": "Ankara", "country": "Turkiye", "country_code": "tr" }
    }])
}

async fn mount_search(server: &MockServer, expected: u64) {
    Mock::given(method("GET"))
        .and(path("/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(nominatim_hit()))
        .expect(expected)
        .mount(server)
        .await;
}

#[laravel::test]
async fn the_config_section_has_the_documented_defaults() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(GeocoderServiceProvider);
        })
        .create();
    let settings = app.config().section::<GeocoderConfig>().clone();

    assert_eq!(settings.provider_names(), ["google_maps", "geo_plugin"]);
    assert!(settings.cache);
    assert!(settings.cache_store.is_none());
    assert_eq!(settings.cache_ttl(), Duration::from_secs(9_999_999));
    assert_eq!(settings.limit, 5);
    assert!(settings.locale.is_none());
    assert_eq!(settings.google_maps_region, "us");
    assert_eq!(settings.google_maps_url, "https://maps.googleapis.com");
    assert_eq!(settings.nominatim_url, "https://nominatim.openstreetmap.org");
    assert_eq!(settings.nominatim_min_interval_ms, 1000);
    assert_eq!(settings.mapbox_url, "https://api.mapbox.com");
    assert_eq!(settings.opencage_url, "https://api.opencagedata.com");
    assert_eq!(settings.here_geocode_url, "https://geocode.search.hereapi.com");
    assert_eq!(settings.here_revgeocode_url, "https://revgeocode.search.hereapi.com");
    assert_eq!(settings.bing_maps_url, "https://dev.virtualearth.net");
    assert_eq!(settings.geoplugin_url, "http://www.geoplugin.net/json.gp");
    assert!(settings.google_maps_api_key.is_none());
}

#[laravel::test]
async fn the_config_section_reads_the_environment_and_hides_secrets() {
    let server = MockServer::start().await;
    let app = configure(&server)
        .with_envs([
            ("GEOCODER_PROVIDERS", " Mapbox, nominatim ,mapbox,, here"),
            ("GEOCODER_CACHE", "false"),
            ("GEOCODER_CACHE_DURATION", "60"),
            ("GEOCODER_LIMIT", "3"),
            ("GEOCODER_LOCALE", "tr"),
            ("GOOGLE_MAPS_API_KEY", GOOGLE_KEY),
            ("MAPBOX_ACCESS_TOKEN", "mapbox-token-xyz"),
        ])
        .create();
    let settings = app.config().section::<GeocoderConfig>().clone();

    assert_eq!(settings.provider_names(), ["mapbox", "nominatim", "here"]);
    assert!(!settings.cache);
    assert_eq!(settings.cache_ttl(), Duration::from_secs(60));
    assert_eq!(settings.limit, 3);
    assert_eq!(settings.locale.as_deref(), Some("tr"));

    let debug = format!("{settings:?}");

    assert!(!debug.contains(GOOGLE_KEY));
    assert!(!debug.contains("mapbox-token-xyz"));
}

#[laravel::test]
async fn the_service_is_resolved_and_geocodes_through_the_container() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_search(&server, 1).await;

    let app = configure(&server).create();
    let results = app.scope(async || geocode("Anitkabir").await).await?;

    assert_eq!(results.len(), 1);
    assert_eq!(results.first().and_then(|a| a.locality.as_deref()), Some("Ankara"));

    let geocoder = app.resolve::<Geocoder>().await;

    assert_eq!(geocoder.name(), "nominatim");
    assert_eq!(geocoder.get_limit(), 5);

    Ok(())
}

#[laravel::test]
async fn several_providers_form_a_chain_and_each_stays_selectable() {
    let server = MockServer::start().await;
    let app = configure(&server)
        .with_env("GEOCODER_PROVIDERS", "google_maps,nominatim")
        .create();
    let geocoder = app.resolve::<Geocoder>().await;

    assert_eq!(geocoder.name(), "chain");
    assert_eq!(geocoder.provider_names(), ["chain", "google_maps", "nominatim"]);
    assert_eq!(geocoder.using("nominatim").expect("registered").name(), "nominatim");
}

#[laravel::test]
async fn the_chain_falls_back_when_the_first_provider_has_no_key() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_search(&server, 1).await;

    let app = configure(&server)
        .with_env("GEOCODER_PROVIDERS", "google_maps,nominatim")
        .create();
    let results = app.scope(async || geocode("Anitkabir").await).await?;

    assert_eq!(
        results.first().and_then(|a| a.provided_by.as_deref()),
        Some("nominatim")
    );

    Ok(())
}

#[laravel::test]
async fn results_go_through_the_framework_cache() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_search(&server, 1).await;

    let app = configure(&server).create();

    for _ in 0..3 {
        let results = app.scope(async || geocode("Anitkabir").await).await?;

        assert_eq!(results.len(), 1);
    }

    Ok(())
}

#[laravel::test]
async fn caching_can_be_turned_off() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_search(&server, 2).await;

    let app = configure(&server).with_env("GEOCODER_CACHE", "false").create();

    for _ in 0..2 {
        app.scope(async || geocode("Anitkabir").await).await?;
    }

    Ok(())
}

#[laravel::test]
async fn do_not_cache_bypasses_the_framework_cache() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_search(&server, 2).await;

    let app = configure(&server).create();

    for _ in 0..2 {
        app.scope(async || {
            let geocoder = laravel_geocoder::integration::geocoder().await?;

            geocoder
                .do_not_cache()
                .geocode("Anitkabir")
                .await
                .map_err(laravel::Error::from)
        })
        .await?;
    }

    Ok(())
}

#[laravel::test]
async fn a_named_cache_store_is_used() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_search(&server, 2).await;

    let app = configure(&server).with_env("GEOCODER_CACHE_STORE", "geocode").create();

    app.scope(async || {
        laravel::cache::manager().add_store("geocode", laravel::cache::MemoryStore::default());

        for _ in 0..2 {
            geocode("Anitkabir").await?;
        }

        // Emptying the named store forces a second request: the entry lived there.
        laravel::cache::store("geocode")?.flush().await?;
        geocode("Anitkabir").await?;

        Ok::<_, laravel::Error>(())
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn a_cache_store_that_is_not_defined_only_disables_caching() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_search(&server, 2).await;

    let app = configure(&server).with_env("GEOCODER_CACHE_STORE", "nowhere").create();

    for _ in 0..2 {
        assert_eq!(app.scope(async || geocode("Anitkabir").await).await?.len(), 1);
    }

    Ok(())
}

#[laravel::test]
async fn an_unknown_provider_fails_when_the_service_is_resolved() {
    let server = MockServer::start().await;
    let app = configure(&server)
        .with_env("GEOCODER_PROVIDERS", "carrier_pigeon")
        .create();
    let result = app
        .scope(async || laravel::resolve::<Geocoder>().await.map(|_| ()))
        .await;

    assert!(result.is_err_and(|error| error.to_string().contains("carrier_pigeon")));
}

#[laravel::test]
async fn nominatim_without_a_user_agent_fails_clearly() {
    let server = MockServer::start().await;
    let app = configure(&server).with_env("NOMINATIM_USER_AGENT", "").create();
    let result = app
        .scope(async || laravel::resolve::<Geocoder>().await.map(|_| ()))
        .await;

    assert!(result.is_err_and(|error| error.to_string().contains("NOMINATIM_USER_AGENT")));
}

#[laravel::test]
async fn reverse_geocoding_works_through_the_container() -> laravel::Result<()> {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/reverse"))
        .and(query_param("lat", "39.925"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "place_id": 2, "lat": "39.925", "lon": "32.836", "display_name": "Somewhere",
            "address": { "city": "Ankara", "country": "Turkiye", "country_code": "tr" }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let app = configure(&server).create();
    let results = app.scope(async || reverse(39.925, 32.836).await).await?;

    assert_eq!(results.first().and_then(|a| a.country_code.as_deref()), Some("TR"));

    Ok(())
}

#[laravel::test]
async fn the_geocode_command_prints_results() {
    let server = MockServer::start().await;

    mount_search(&server, 1).await;

    let app = configure(&server).create();

    app.command("geocoder:geocode Anitkabir")
        .await
        .assert_successful()
        .assert_output_contains("Anitkabir, Ankara")
        .assert_output_contains("39.925, 32.836")
        .assert_output_contains("via nominatim");
}

#[laravel::test]
async fn the_geocode_command_can_dump_a_format() {
    let server = MockServer::start().await;

    mount_search(&server, 1).await;

    let app = configure(&server).create();

    app.command("geocoder:geocode Anitkabir --format wkt")
        .await
        .assert_successful()
        .assert_output_contains("POINT(32.836 39.925)");
}

#[laravel::test]
async fn the_commands_reject_bad_input() {
    let server = MockServer::start().await;
    let app = configure(&server).create();

    app.command("geocoder:geocode Anitkabir --format csv")
        .await
        .assert_failed()
        .assert_error_output_contains("invalid");
    app.command("geocoder:geocode Anitkabir --provider nope")
        .await
        .assert_failed()
        .assert_error_output_contains("nope");
    app.command("geocoder:reverse 95 10")
        .await
        .assert_failed()
        .assert_error_output_contains("latitude");
}

#[laravel::test]
async fn the_reverse_command_takes_negative_coordinates() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/reverse"))
        .and(query_param("lat", "-33.86"))
        .and(query_param("lon", "-151.2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "place_id": 3, "lat": "-33.86", "lon": "-151.2", "display_name": "Pacific",
            "address": { "country": "Nowhere", "country_code": "nw" }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let app = configure(&server).create();

    app.command("geocoder:reverse -33.86 -151.2")
        .await
        .assert_successful()
        .assert_output_contains("Pacific");
}

#[laravel::test]
async fn a_failing_provider_makes_the_command_fail_without_leaking_the_key() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(GeocoderServiceProvider);
        })
        .with_env("GEOCODER_PROVIDERS", "opencage")
        .with_env("OPENCAGE_URL", server.uri())
        .with_env("OPENCAGE_API_KEY", GOOGLE_KEY)
        .create();
    let result = app.command("geocoder:geocode Ankara").await;

    result.assert_failed().assert_error_output_contains("credentials");

    assert!(!result.output().contains(GOOGLE_KEY));
    assert!(!result.error_output().contains(GOOGLE_KEY));
}

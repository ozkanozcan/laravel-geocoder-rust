//! Every provider against a mock server that answers in the documented response formats.

use std::time::Duration;

use laravel_geocoder::{
    BingMaps, Error, GeoPlugin, GeocodeQuery, GoogleMaps, Here, HttpOptions, Mapbox, Nominatim, OpenCage, Provider,
    ReverseQuery,
};
use serde_json::json;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const KEY: &str = "super-secret-key-123";

fn options() -> HttpOptions {
    HttpOptions::default()
}

fn google_body() -> serde_json::Value {
    json!({
        "status": "OK",
        "results": [{
            "address_components": [
                { "long_name": "1600", "short_name": "1600", "types": ["street_number"] },
                { "long_name": "Amphitheatre Parkway", "short_name": "Amphitheatre Pkwy", "types": ["route"] },
                { "long_name": "Mountain View", "short_name": "Mountain View", "types": ["locality", "political"] },
                { "long_name": "Santa Clara County", "short_name": "Santa Clara County", "types": ["administrative_area_level_2", "political"] },
                { "long_name": "California", "short_name": "CA", "types": ["administrative_area_level_1", "political"] },
                { "long_name": "United States", "short_name": "US", "types": ["country", "political"] },
                { "long_name": "94043", "short_name": "94043", "types": ["postal_code"] }
            ],
            "formatted_address": "1600 Amphitheatre Pkwy, Mountain View, CA 94043, USA",
            "geometry": {
                "location": { "lat": 37.4224764, "lng": -122.0842499 },
                "location_type": "ROOFTOP",
                "viewport": { "northeast": { "lat": 37.4238, "lng": -122.0829 }, "southwest": { "lat": 37.4211, "lng": -122.0856 } }
            },
            "place_id": "ChIJ2eUgeAK6j4ARbn5u_wAGqWA",
            "types": ["street_address"]
        }]
    })
}

#[tokio::test]
async fn google_maps_geocodes_and_maps_the_components() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/maps/api/geocode/json"))
        .and(query_param("address", "1600 Amphitheatre Parkway"))
        .and(query_param("key", KEY))
        .and(query_param("language", "tr"))
        .and(query_param("region", "us"))
        .respond_with(ResponseTemplate::new(200).set_body_json(google_body()))
        .expect(1)
        .mount(&server)
        .await;

    let provider = GoogleMaps::new(server.uri(), Some(KEY.into()), Some("us".into()), &options()).expect("provider");
    let query = GeocodeQuery::new("1600 Amphitheatre Parkway").with_locale("tr");
    let results = provider.geocode(&query).await.expect("results");
    let address = &results[0];

    assert_eq!(address.provided_by.as_deref(), Some("google_maps"));
    assert_eq!(address.street_number.as_deref(), Some("1600"));
    assert_eq!(address.street_name.as_deref(), Some("Amphitheatre Parkway"));
    assert_eq!(address.locality.as_deref(), Some("Mountain View"));
    assert_eq!(address.postal_code.as_deref(), Some("94043"));
    assert_eq!(address.country.as_deref(), Some("United States"));
    assert_eq!(address.country_code.as_deref(), Some("US"));
    assert_eq!(address.admin_level(1).and_then(|l| l.code.as_deref()), Some("CA"));
    assert_eq!(
        address.admin_level(2).map(|l| l.name.as_str()),
        Some("Santa Clara County")
    );
    assert_eq!(address.latitude(), Some(37.4224764));
    assert_eq!(address.longitude(), Some(-122.0842499));
    assert_eq!(address.bounds.map(|b| b.west), Some(-122.0856));
    assert_eq!(address.id.as_deref(), Some("ChIJ2eUgeAK6j4ARbn5u_wAGqWA"));
}

#[tokio::test]
async fn google_maps_reverse_sends_latlng() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/maps/api/geocode/json"))
        .and(query_param("latlng", "37.42,-122.08"))
        .and(query_param("result_type", "street_address"))
        .respond_with(ResponseTemplate::new(200).set_body_json(google_body()))
        .expect(1)
        .mount(&server)
        .await;

    let provider = GoogleMaps::new(server.uri(), Some(KEY.into()), None, &options()).expect("provider");
    let query = ReverseQuery::from_coordinates(37.42, -122.08)
        .expect("coordinates")
        .with_data("result_type", "street_address");

    assert_eq!(provider.reverse(&query).await.expect("results").len(), 1);
}

#[tokio::test]
async fn google_maps_statuses_become_typed_errors() {
    let server = MockServer::start().await;

    for (status, expected) in [
        ("ZERO_RESULTS", "empty"),
        ("OVER_QUERY_LIMIT", "quota"),
        ("REQUEST_DENIED", "credentials"),
        ("INVALID_REQUEST", "service"),
    ] {
        server.reset().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "status": status, "results": [], "error_message": "nope"
            })))
            .mount(&server)
            .await;

        let provider = GoogleMaps::new(server.uri(), Some(KEY.into()), None, &options()).expect("provider");
        let result = provider.geocode(&GeocodeQuery::new("x")).await;

        match expected {
            "empty" => assert!(result.expect("ok").is_empty()),
            "quota" => assert!(matches!(result, Err(Error::QuotaExceeded(_)))),
            "credentials" => assert!(matches!(result, Err(Error::InvalidCredentials(_)))),
            _ => assert!(matches!(result, Err(Error::Service { .. }))),
        }
    }
}

#[tokio::test]
async fn a_missing_key_fails_before_any_request_and_the_key_never_leaks() {
    let provider = GoogleMaps::new("http://127.0.0.1:1", None, None, &options()).expect("provider");
    let error = provider.geocode(&GeocodeQuery::new("x")).await.expect_err("no key");

    assert!(error.to_string().contains("GOOGLE_MAPS_API_KEY"));

    let keyed = GoogleMaps::new("http://127.0.0.1:1", Some(KEY.into()), None, &options()).expect("provider");
    let error = keyed
        .geocode(&GeocodeQuery::new("x"))
        .await
        .expect_err("connection refused");

    assert!(!error.to_string().contains(KEY));
    assert!(!format!("{error:?}").contains(KEY));
    assert!(!format!("{keyed:?}").contains(KEY));
}

#[tokio::test]
async fn http_statuses_map_to_credentials_and_quota_errors() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/geocode/v1/json"))
        .and(query_param("q", "denied"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/geocode/v1/json"))
        .and(query_param("q", "limited"))
        .respond_with(ResponseTemplate::new(402))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/geocode/v1/json"))
        .and(query_param("q", "broken"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let provider = OpenCage::new(server.uri(), Some(KEY.into()), &options()).expect("provider");

    assert!(matches!(
        provider.geocode(&GeocodeQuery::new("denied")).await,
        Err(Error::InvalidCredentials(_))
    ));
    assert!(matches!(
        provider.geocode(&GeocodeQuery::new("limited")).await,
        Err(Error::QuotaExceeded(_))
    ));
    assert!(
        matches!(provider.geocode(&GeocodeQuery::new("broken")).await, Err(Error::Service { message, .. }) if message == "HTTP 500")
    );
}

#[tokio::test]
async fn nominatim_requires_a_user_agent_and_sends_it() {
    assert!(matches!(
        Nominatim::new("http://localhost", "  ", None, &options()),
        Err(Error::Config(_))
    ));

    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/search"))
        .and(query_param("q", "Anitkabir"))
        .and(query_param("format", "jsonv2"))
        .and(query_param("addressdetails", "1"))
        .and(query_param("limit", "2"))
        .and(query_param("accept-language", "tr"))
        .and(query_param("countrycodes", "tr"))
        .and(header("user-agent", "MyApp/1.0 (me@example.com)"))
        .and(header("referer", "https://example.com"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "place_id": 1234,
            "lat": "39.925",
            "lon": "32.836",
            "display_name": "Anitkabir, Cankaya, Ankara, Turkiye",
            "boundingbox": ["39.92", "39.93", "32.83", "32.84"],
            "address": {
                "road": "Akdeniz Caddesi", "suburb": "Cankaya", "town": "Ankara", "state": "Ankara",
                "postcode": "06570", "country": "Turkiye", "country_code": "tr", "ISO3166-2-lvl4": "TR-06"
            }
        }])))
        .expect(1)
        .mount(&server)
        .await;

    let provider = Nominatim::new(
        server.uri(),
        "MyApp/1.0 (me@example.com)",
        Some("https://example.com".into()),
        &options(),
    )
    .expect("provider")
    .with_min_interval(Duration::ZERO);
    let query = GeocodeQuery::new("Anitkabir")
        .with_limit(2)
        .with_locale("tr")
        .with_data("countrycodes", "TR");
    let results = provider.geocode(&query).await.expect("results");
    let address = &results[0];

    assert_eq!(address.latitude(), Some(39.925));
    assert_eq!(address.id.as_deref(), Some("1234"));
    assert_eq!(address.street_name.as_deref(), Some("Akdeniz Caddesi"));
    assert_eq!(address.sub_locality.as_deref(), Some("Cankaya"));
    assert_eq!(address.locality.as_deref(), Some("Ankara"));
    assert_eq!(address.country_code.as_deref(), Some("TR"));
    assert_eq!(address.admin_level(1).and_then(|l| l.code.as_deref()), Some("06"));

    let bounds = address.bounds.expect("bounds");

    assert_eq!(
        (bounds.south, bounds.north, bounds.west, bounds.east),
        (39.92, 39.93, 32.83, 32.84)
    );
}

#[tokio::test]
async fn nominatim_reverse_and_the_unknown_place_answer() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/reverse"))
        .and(query_param("lat", "39.9"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "place_id": 9, "lat": "39.9", "lon": "32.8", "display_name": "Somewhere",
            "address": { "city": "Ankara", "country": "Turkiye", "country_code": "tr" }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/reverse"))
        .and(query_param("lat", "0"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "error": "Unable to geocode" })))
        .mount(&server)
        .await;

    let provider = Nominatim::new(server.uri(), "App/1", None, &options())
        .expect("provider")
        .with_min_interval(Duration::ZERO);
    let found = provider
        .reverse(&ReverseQuery::from_coordinates(39.9, 32.8).expect("coordinates"))
        .await
        .expect("results");
    let missing = provider
        .reverse(&ReverseQuery::from_coordinates(0.0, 0.0).expect("coordinates"))
        .await
        .expect("results");

    assert_eq!(found[0].locality.as_deref(), Some("Ankara"));
    assert!(missing.is_empty());
}

#[tokio::test]
async fn nominatim_spaces_requests_by_the_minimum_interval() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    let provider = Nominatim::new(server.uri(), "App/1", None, &options())
        .expect("provider")
        .with_min_interval(Duration::from_millis(150));
    let started = std::time::Instant::now();

    for _ in 0..3 {
        provider.geocode(&GeocodeQuery::new("x")).await.expect("results");
    }

    assert!(started.elapsed() >= Duration::from_millis(300));
}

#[tokio::test]
async fn mapbox_v6_forward_and_reverse() {
    let server = MockServer::start().await;
    let feature = json!({
        "type": "FeatureCollection",
        "features": [{
            "id": "dXJuOm1ieGFkcjo", "type": "Feature",
            "geometry": { "type": "Point", "coordinates": [-77.0365, 38.8977] },
            "properties": {
                "mapbox_id": "dXJuOm1ieGFkcjo", "feature_type": "address", "name": "1600 Pennsylvania Avenue NW",
                "full_address": "1600 Pennsylvania Avenue NW, Washington, District of Columbia 20500, United States",
                "bbox": [-77.04, 38.89, -77.03, 38.90],
                "context": {
                    "address": { "address_number": "1600", "street_name": "Pennsylvania Avenue NW", "name": "1600 Pennsylvania Avenue NW" },
                    "postcode": { "name": "20500" },
                    "place": { "name": "Washington" },
                    "neighborhood": { "name": "Downtown" },
                    "district": { "name": "District of Columbia County" },
                    "region": { "name": "District of Columbia", "region_code": "DC" },
                    "country": { "name": "United States", "country_code": "us" }
                }
            }
        }]
    });

    Mock::given(method("GET"))
        .and(path("/search/geocode/v6/forward"))
        .and(query_param("q", "1600 Pennsylvania"))
        .and(query_param("access_token", KEY))
        .and(query_param("limit", "10"))
        .and(query_param("country", "us"))
        .respond_with(ResponseTemplate::new(200).set_body_json(feature.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/search/geocode/v6/reverse"))
        .and(query_param("longitude", "-77.0365"))
        .and(query_param("latitude", "38.8977"))
        .and(query_param("limit", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(feature))
        .expect(1)
        .mount(&server)
        .await;

    let provider = Mapbox::new(server.uri(), Some(KEY.into()), &options()).expect("provider");
    let query = GeocodeQuery::new("1600 Pennsylvania")
        .with_limit(50)
        .with_data("country", "us");
    let results = provider.geocode(&query).await.expect("results");
    let address = &results[0];

    assert_eq!(address.latitude(), Some(38.8977));
    assert_eq!(address.longitude(), Some(-77.0365));
    assert_eq!(address.street_number.as_deref(), Some("1600"));
    assert_eq!(address.street_name.as_deref(), Some("Pennsylvania Avenue NW"));
    assert_eq!(address.postal_code.as_deref(), Some("20500"));
    assert_eq!(address.locality.as_deref(), Some("Washington"));
    assert_eq!(address.sub_locality.as_deref(), Some("Downtown"));
    assert_eq!(address.country_code.as_deref(), Some("US"));
    assert_eq!(address.admin_level(1).and_then(|l| l.code.as_deref()), Some("DC"));
    assert_eq!(
        address.bounds.map(|b| (b.west, b.south, b.east, b.north)),
        Some((-77.04, 38.89, -77.03, 38.90))
    );

    let reverse = ReverseQuery::from_coordinates(38.8977, -77.0365)
        .expect("coordinates")
        .with_limit(3);

    assert_eq!(provider.reverse(&reverse).await.expect("results").len(), 1);
}

#[tokio::test]
async fn opencage_forward_and_reverse() {
    let server = MockServer::start().await;
    let body = json!({
        "status": { "code": 200, "message": "OK" },
        "results": [{
            "components": {
                "house_number": "10", "road": "Downing Street", "city": "London", "suburb": "Westminster",
                "postcode": "SW1A 2AA", "state": "England", "county": "Greater London",
                "country": "United Kingdom", "country_code": "gb", "ISO_3166-1_alpha-2": "GB"
            },
            "formatted": "10 Downing Street, London SW1A 2AA, United Kingdom",
            "geometry": { "lat": 51.5034, "lng": -0.1276 },
            "bounds": { "northeast": { "lat": 51.504, "lng": -0.127 }, "southwest": { "lat": 51.503, "lng": -0.128 } },
            "annotations": { "timezone": { "name": "Europe/London" } },
            "confidence": 10
        }]
    });

    Mock::given(method("GET"))
        .and(path("/geocode/v1/json"))
        .and(query_param("q", "10 Downing Street"))
        .and(query_param("key", KEY))
        .and(query_param("countrycode", "gb"))
        .and(query_param("language", "en"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/geocode/v1/json"))
        .and(query_param("q", "51.5034,-0.1276"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(1)
        .mount(&server)
        .await;

    let provider = OpenCage::new(server.uri(), Some(KEY.into()), &options()).expect("provider");
    let query = GeocodeQuery::new("10 Downing Street")
        .with_locale("en")
        .with_data("countrycode", "GB");
    let results = provider.geocode(&query).await.expect("results");
    let address = &results[0];

    assert_eq!(address.street_number.as_deref(), Some("10"));
    assert_eq!(address.street_name.as_deref(), Some("Downing Street"));
    assert_eq!(address.locality.as_deref(), Some("London"));
    assert_eq!(address.sub_locality.as_deref(), Some("Westminster"));
    assert_eq!(address.country_code.as_deref(), Some("GB"));
    assert_eq!(address.timezone.as_deref(), Some("Europe/London"));
    assert_eq!(address.admin_level(2).map(|l| l.name.as_str()), Some("Greater London"));
    assert_eq!(address.bounds.map(|b| b.north), Some(51.504));

    let reverse = ReverseQuery::from_coordinates(51.5034, -0.1276).expect("coordinates");

    assert_eq!(provider.reverse(&reverse).await.expect("results").len(), 1);
}

#[tokio::test]
async fn here_forward_and_reverse_use_their_own_hosts() {
    let geocode = MockServer::start().await;
    let revgeocode = MockServer::start().await;
    let body = json!({
        "items": [{
            "title": "Invalidenstrasse 116, 10115 Berlin, Germany", "id": "here:af:streetsection:abc",
            "resultType": "houseNumber",
            "address": {
                "label": "Invalidenstrasse 116, 10115 Berlin, Germany", "countryCode": "DEU", "countryName": "Germany",
                "stateCode": "BE", "state": "Berlin", "county": "Berlin", "city": "Berlin", "district": "Mitte",
                "street": "Invalidenstrasse", "postalCode": "10115", "houseNumber": "116"
            },
            "position": { "lat": 52.53041, "lng": 13.38527 },
            "mapView": { "west": 13.38, "south": 52.52, "east": 13.39, "north": 52.54 }
        }]
    });

    Mock::given(method("GET"))
        .and(path("/v1/geocode"))
        .and(query_param("q", "Invalidenstrasse 116 Berlin"))
        .and(query_param("apiKey", KEY))
        .and(query_param("lang", "de"))
        .and(query_param("in", "countryCode:DEU"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body.clone()))
        .expect(1)
        .mount(&geocode)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/revgeocode"))
        .and(query_param("at", "52.53041,13.38527"))
        .and(query_param("apiKey", KEY))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(1)
        .mount(&revgeocode)
        .await;

    let provider = Here::new(geocode.uri(), revgeocode.uri(), Some(KEY.into()), &options()).expect("provider");
    let query = GeocodeQuery::new("Invalidenstrasse 116 Berlin")
        .with_locale("de")
        .with_data("countries", "deu");
    let results = provider.geocode(&query).await.expect("results");
    let address = &results[0];

    assert_eq!(address.latitude(), Some(52.53041));
    assert_eq!(address.street_number.as_deref(), Some("116"));
    assert_eq!(address.sub_locality.as_deref(), Some("Mitte"));
    assert_eq!(address.country_code.as_deref(), Some("DEU"));
    assert_eq!(address.admin_level(1).and_then(|l| l.code.as_deref()), Some("BE"));
    assert_eq!(address.bounds.map(|b| (b.west, b.south)), Some((13.38, 52.52)));

    let reverse = ReverseQuery::from_coordinates(52.53041, 13.38527).expect("coordinates");

    assert_eq!(provider.reverse(&reverse).await.expect("results").len(), 1);
}

#[tokio::test]
async fn bing_maps_locations_are_latitude_first() {
    let server = MockServer::start().await;
    let body = json!({
        "statusCode": 200,
        "resourceSets": [{ "estimatedTotal": 1, "resources": [{
            "bbox": [47.6367, -122.1370, 47.6444, -122.1217],
            "name": "1 Microsoft Way, Redmond, WA 98052",
            "point": { "type": "Point", "coordinates": [47.6405, -122.1293] },
            "address": {
                "addressLine": "1 Microsoft Way", "adminDistrict": "WA", "adminDistrict2": "King Co.",
                "countryRegion": "United States", "countryRegionIso2": "US",
                "formattedAddress": "1 Microsoft Way, Redmond, WA 98052", "locality": "Redmond", "postalCode": "98052"
            }
        }] }]
    });

    Mock::given(method("GET"))
        .and(path("/REST/v1/Locations"))
        .and(query_param("query", "1 Microsoft Way Redmond"))
        .and(query_param("key", KEY))
        .and(query_param("maxResults", "3"))
        .and(query_param("culture", "en-US"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/REST/v1/Locations/47.6405,-122.1293"))
        .and(query_param("key", KEY))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(1)
        .mount(&server)
        .await;

    let provider = BingMaps::new(server.uri(), Some(KEY.into()), &options()).expect("provider");
    let query = GeocodeQuery::new("1 Microsoft Way Redmond")
        .with_limit(3)
        .with_locale("en-US");
    let results = provider.geocode(&query).await.expect("results");
    let address = &results[0];

    assert_eq!(address.latitude(), Some(47.6405));
    assert_eq!(address.longitude(), Some(-122.1293));
    assert_eq!(address.street_name.as_deref(), Some("1 Microsoft Way"));
    assert_eq!(address.country_code.as_deref(), Some("US"));
    assert_eq!(address.admin_level(1).map(|l| l.name.as_str()), Some("WA"));
    assert_eq!(
        address.bounds.map(|b| (b.south, b.west, b.north, b.east)),
        Some((47.6367, -122.1370, 47.6444, -122.1217))
    );

    let reverse = ReverseQuery::from_coordinates(47.6405, -122.1293).expect("coordinates");

    assert_eq!(provider.reverse(&reverse).await.expect("results").len(), 1);
}

#[tokio::test]
async fn geoplugin_geocodes_ip_addresses_only() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/json.gp"))
        .and(query_param("ip", "8.8.8.8"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "geoplugin_request": "8.8.8.8", "geoplugin_status": 200, "geoplugin_city": "Mountain View",
            "geoplugin_regionName": "California", "geoplugin_regionCode": "CA", "geoplugin_countryCode": "US",
            "geoplugin_countryName": "United States", "geoplugin_latitude": "37.386", "geoplugin_longitude": "-122.0838",
            "geoplugin_timezone": "America/Los_Angeles"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let provider = GeoPlugin::new(format!("{}/json.gp", server.uri()), None, &options()).expect("provider");
    let results = provider.geocode(&GeocodeQuery::new("8.8.8.8")).await.expect("results");

    assert_eq!(results[0].locality.as_deref(), Some("Mountain View"));
    assert_eq!(results[0].latitude(), Some(37.386));
    assert_eq!(results[0].timezone.as_deref(), Some("America/Los_Angeles"));
    assert_eq!(results[0].admin_level(1).and_then(|l| l.code.as_deref()), Some("CA"));

    assert!(
        provider
            .geocode(&GeocodeQuery::new("192.168.1.1"))
            .await
            .expect("results")
            .is_empty()
    );
    assert!(matches!(
        provider.geocode(&GeocodeQuery::new("Ankara")).await,
        Err(Error::UnsupportedOperation { .. })
    ));
    assert!(matches!(
        provider
            .reverse(&ReverseQuery::from_coordinates(1.0, 1.0).expect("coordinates"))
            .await,
        Err(Error::UnsupportedOperation { .. })
    ));
}

#[tokio::test]
async fn an_empty_text_is_rejected() {
    let provider = GoogleMaps::new("http://127.0.0.1:1", Some(KEY.into()), None, &options()).expect("provider");

    assert!(matches!(
        provider.geocode(&GeocodeQuery::new("   ")).await,
        Err(Error::InvalidArgument(_))
    ));
}

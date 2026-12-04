//! The dumpers against fixed addresses, checked against the format specifications.

use laravel_geocoder::{Address, Bounds, Coordinates, DumpFormat, Dumper, GeoJson, Gpx, Kml, Wkb, Wkt};
use serde_json::{Value, json};

fn address() -> Address {
    let mut address = Address::new("fake");

    address.coordinates = Coordinates::new(51.5034, -0.1276).ok();
    address.bounds = Some(Bounds::new(51.0, -0.5, 52.0, 0.5));
    address.street_number = Some("10".into());
    address.street_name = Some("Downing & Sons <Street>".into());
    address.locality = Some("London".into());
    address.postal_code = Some("SW1A 2AA".into());
    address.country = Some("United Kingdom".into());
    address.country_code = Some("GB".into());
    address.push_admin_level(1, Some("England".into()), Some("ENG".into()));

    address
}

#[test]
fn geojson_is_a_feature_with_a_lon_lat_point() {
    let feature: Value = serde_json::from_str(&GeoJson.dump(&address())).expect("json");

    assert_eq!(feature["type"], "Feature");
    assert_eq!(feature["geometry"]["type"], "Point");
    assert_eq!(feature["geometry"]["coordinates"], json!([-0.1276, 51.5034]));
    assert_eq!(feature["bbox"], json!([-0.5, 51.0, 0.5, 52.0]));
    assert_eq!(feature["properties"]["streetNumber"], "10");
    assert_eq!(feature["properties"]["countryCode"], "GB");
    assert_eq!(feature["properties"]["adminLevels"][0]["code"], "ENG");
    assert!(feature["properties"].get("timezone").is_none());

    let collection: Value = serde_json::from_str(&GeoJson.collection(&[address(), address()])).expect("json");

    assert_eq!(collection["type"], "FeatureCollection");
    assert_eq!(collection["features"].as_array().map(Vec::len), Some(2));
}

#[test]
fn geojson_without_coordinates_has_a_null_geometry() {
    let feature: Value = serde_json::from_str(&GeoJson.dump(&Address::new("x"))).expect("json");

    assert!(feature["geometry"].is_null());
    assert!(feature.get("bbox").is_none());
}

#[test]
fn wkt_is_point_lon_lat() {
    assert_eq!(Wkt.dump(&address()), "POINT(-0.1276 51.5034)");
    assert_eq!(Wkt.dump(&Address::new("x")), "POINT EMPTY");
}

#[test]
fn wkb_is_a_little_endian_point() {
    let bytes = Wkb.bytes(&address());

    assert_eq!(bytes.len(), 21);
    assert_eq!(bytes[0], 1);
    assert_eq!(u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]), 1);
    assert_eq!(f64::from_le_bytes(bytes[5..13].try_into().expect("8 bytes")), -0.1276);
    assert_eq!(f64::from_le_bytes(bytes[13..21].try_into().expect("8 bytes")), 51.5034);
    assert_eq!(Wkb.dump(&address()).len(), 42);
    assert!(Wkb.dump(&address()).starts_with("0101000000"));
    assert!(f64::from_le_bytes(Wkb.bytes(&Address::new("x"))[5..13].try_into().expect("8 bytes")).is_nan());
}

#[test]
fn gpx_has_a_waypoint_with_escaped_text() {
    let gpx = Gpx.dump(&address());

    assert!(gpx.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(gpx.contains("xmlns=\"http://www.topografix.com/GPX/1/1\""));
    assert!(gpx.contains("version=\"1.1\""));
    assert!(gpx.contains("<wpt lat=\"51.5034\" lon=\"-0.1276\">"));
    assert!(gpx.contains("<bounds minlat=\"51\" minlon=\"-0.5\" maxlat=\"52\" maxlon=\"0.5\"/>"));
    assert!(gpx.contains("10 Downing &amp; Sons &lt;Street&gt;, SW1A 2AA, London, United Kingdom"));
    assert!(!gpx.contains("<wpt") || gpx.matches("<wpt").count() == 1);
    assert!(!Gpx.dump(&Address::new("x")).contains("<wpt"));
}

#[test]
fn kml_has_a_placemark_point_in_lon_lat_order() {
    let kml = Kml.dump(&address());

    assert!(kml.contains("xmlns=\"http://www.opengis.net/kml/2.2\""));
    assert!(kml.contains("<Point><coordinates>-0.1276,51.5034</coordinates></Point>"));
    assert!(kml.contains("<name>10 Downing &amp; Sons &lt;Street&gt;"));
    assert!(!Kml.dump(&Address::new("x")).contains("<Point>"));
}

#[test]
fn the_formatted_address_is_preferred_as_the_label() {
    let mut with_label = address();

    with_label.formatted_address = Some("Ten Downing Street".into());

    assert!(Kml.dump(&with_label).contains("<name>Ten Downing Street</name>"));
}

#[test]
fn dump_formats_parse_by_name() {
    assert_eq!("geojson".parse::<DumpFormat>().ok(), Some(DumpFormat::GeoJson));
    assert_eq!("wkt".parse::<DumpFormat>().ok(), Some(DumpFormat::Wkt));
    assert!("GEOJSON".parse::<DumpFormat>().is_err());
    assert_eq!(DumpFormat::Wkt.dump(&address()), "POINT(-0.1276 51.5034)");
}

#[test]
fn coordinates_are_validated() {
    assert!(Coordinates::new(90.0, 180.0).is_ok());
    assert!(Coordinates::new(-90.0, -180.0).is_ok());
    assert!(Coordinates::new(90.1, 0.0).is_err());
    assert!(Coordinates::new(0.0, -180.1).is_err());
    assert!(Coordinates::new(0.0, f64::INFINITY).is_err());
}

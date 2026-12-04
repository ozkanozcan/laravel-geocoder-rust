//! The service: provider selection, chain, limit, locale, caching and dumping, with in-process fake providers.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use laravel_geocoder::{
    Address, BoxFuture, CacheOptions, ChainProvider, Coordinates, Error, GeocodeCache, GeocodeQuery, Geocoder,
    MemoryCache, Provider, Result, ReverseQuery,
};

type Seen = Arc<std::sync::Mutex<Vec<(Option<String>, Option<usize>)>>>;

struct Fake {
    name: &'static str,
    calls: Arc<AtomicUsize>,
    answer: Result<usize, &'static str>,
    seen: Seen,
}

impl Fake {
    fn new(name: &'static str, answer: Result<usize, &'static str>) -> (Self, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));

        (
            Self {
                name,
                calls: calls.clone(),
                answer,
                seen: Arc::default(),
            },
            calls,
        )
    }

    fn respond(&self, label: &str) -> Result<Vec<Address>> {
        self.calls.fetch_add(1, Ordering::SeqCst);

        match &self.answer {
            Ok(count) => Ok((0..*count)
                .map(|index| {
                    let mut address = Address::new(self.name);

                    address.locality = Some(format!("{label}-{index}"));
                    address.coordinates = Coordinates::new(10.0 + index as f64, 20.0).ok();

                    address
                })
                .collect()),
            Err(message) => Err(Error::Service {
                provider: self.name.to_owned(),
                message: (*message).to_owned(),
            }),
        }
    }
}

impl Provider for Fake {
    fn name(&self) -> &str {
        self.name
    }

    fn geocode<'a>(&'a self, query: &'a GeocodeQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        self.seen
            .lock()
            .expect("lock")
            .push((query.locale.clone(), query.limit));

        Box::pin(async move { self.respond(&query.text) })
    }

    fn reverse<'a>(&'a self, query: &'a ReverseQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        self.seen
            .lock()
            .expect("lock")
            .push((query.locale.clone(), query.limit));

        Box::pin(async move { self.respond("reverse") })
    }
}

fn cached(provider: Fake) -> Geocoder {
    Geocoder::builder()
        .provider(provider)
        .cache(MemoryCache::new(), CacheOptions::default())
        .build()
}

#[tokio::test]
async fn the_first_provider_is_the_default_and_using_selects_another() {
    let (first, first_calls) = Fake::new("first", Ok(1));
    let (second, second_calls) = Fake::new("second", Ok(1));
    let geocoder = Geocoder::builder().provider(first).provider(second).build();

    assert_eq!(geocoder.name(), "first");
    assert_eq!(geocoder.provider_names(), ["first", "second"]);

    geocoder.geocode("a").await.expect("results");

    let second_only = geocoder.using("second").expect("registered");

    assert_eq!(second_only.name(), "second");

    second_only.geocode("a").await.expect("results");

    assert_eq!(first_calls.load(Ordering::SeqCst), 1);
    assert_eq!(second_calls.load(Ordering::SeqCst), 1);
    // The shared instance is untouched.
    assert_eq!(geocoder.name(), "first");
    assert!(matches!(geocoder.using("nope"), Err(Error::ProviderNotFound(name)) if name == "nope"));
}

#[tokio::test]
async fn limit_and_locale_fill_in_what_the_query_leaves_unset() {
    let (fake, _) = Fake::new("fake", Ok(10));
    let seen = fake.seen.clone();
    let geocoder = Geocoder::builder().provider(fake).locale("tr").build();

    assert_eq!(geocoder.get_limit(), 5);
    assert_eq!(geocoder.get_locale(), Some("tr"));

    let results = geocoder.geocode("a").await.expect("results");

    assert_eq!(results.len(), 5);

    let results = geocoder.limit(2).locale("de").geocode("a").await.expect("results");

    assert_eq!(results.len(), 2);

    let explicit = GeocodeQuery::new("a").with_limit(7).with_locale("fr");

    assert_eq!(geocoder.geocode_query(explicit).await.expect("results").len(), 7);

    let seen = seen.lock().expect("lock");

    assert_eq!(seen[0], (Some("tr".to_owned()), Some(5)));
    assert_eq!(seen[1], (Some("de".to_owned()), Some(2)));
    assert_eq!(seen[2], (Some("fr".to_owned()), Some(7)));
}

#[tokio::test]
async fn results_are_cached_per_provider_and_query() {
    let (fake, calls) = Fake::new("fake", Ok(1));
    let geocoder = cached(fake);

    for _ in 0..3 {
        assert_eq!(geocoder.geocode("Ankara").await.expect("results").len(), 1);
    }

    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Whitespace and case do not make a new query; a locale does.
    geocoder.geocode("  ANKARA ").await.expect("results");

    assert_eq!(calls.load(Ordering::SeqCst), 1);

    geocoder.locale("tr").geocode("Ankara").await.expect("results");

    assert_eq!(calls.load(Ordering::SeqCst), 2);

    geocoder.reverse(1.0, 2.0).await.expect("results");
    geocoder.reverse(1.0, 2.0).await.expect("results");

    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn do_not_cache_skips_the_cache_for_that_copy_only() {
    let (fake, calls) = Fake::new("fake", Ok(1));
    let geocoder = cached(fake);

    geocoder.do_not_cache().geocode("a").await.expect("results");
    geocoder.do_not_cache().geocode("a").await.expect("results");

    assert_eq!(calls.load(Ordering::SeqCst), 2);

    geocoder.geocode("a").await.expect("results");
    geocoder.geocode("a").await.expect("results");

    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn empty_answers_and_errors_are_not_cached() {
    let (empty, empty_calls) = Fake::new("empty", Ok(0));
    let geocoder = cached(empty);

    geocoder.geocode("a").await.expect("results");
    geocoder.geocode("a").await.expect("results");

    assert_eq!(empty_calls.load(Ordering::SeqCst), 2);

    let (broken, broken_calls) = Fake::new("broken", Err("boom"));
    let geocoder = cached(broken);

    assert!(geocoder.geocode("a").await.is_err());
    assert!(geocoder.geocode("a").await.is_err());
    assert_eq!(broken_calls.load(Ordering::SeqCst), 2);
}

/// Stores one value under every key, to provoke a hash collision.
struct Colliding;

impl GeocodeCache for Colliding {
    fn get<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async {
            Some(r#"{"key":"geocode|someone else","value":[{"provided_by":"x","coordinates":null,"bounds":null,"street_number":null,"street_name":null,"sub_locality":null,"locality":"wrong","postal_code":null,"admin_levels":[],"country":null,"country_code":null,"timezone":null,"formatted_address":null,"id":null}]}"#.to_owned())
        })
    }

    fn put<'a>(&'a self, _key: &'a str, _value: String, _ttl: Duration) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    fn forget<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

#[tokio::test]
async fn a_cache_entry_for_another_query_is_ignored() {
    let (fake, calls) = Fake::new("fake", Ok(1));
    let geocoder = Geocoder::builder()
        .provider(fake)
        .cache(Colliding, CacheOptions::default())
        .build();
    let results = geocoder.geocode("mine").await.expect("results");

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(results.first().and_then(|a| a.locality.as_deref()), Some("mine-0"));
}

#[tokio::test]
async fn an_expired_entry_is_fetched_again() {
    let (fake, calls) = Fake::new("fake", Ok(1));
    let geocoder = Geocoder::builder()
        .provider(fake)
        .cache(
            MemoryCache::new(),
            CacheOptions {
                ttl: Duration::from_millis(30),
            },
        )
        .build();

    geocoder.geocode("a").await.expect("results");
    tokio::time::sleep(Duration::from_millis(80)).await;
    geocoder.geocode("a").await.expect("results");

    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn the_chain_returns_the_first_non_empty_answer_and_skips_failures() {
    let (broken, _) = Fake::new("broken", Err("down"));
    let (empty, empty_calls) = Fake::new("empty", Ok(0));
    let (good, good_calls) = Fake::new("good", Ok(2));
    let (never, never_calls) = Fake::new("never", Ok(1));
    let chain = ChainProvider::new(vec![Arc::new(broken), Arc::new(empty), Arc::new(good), Arc::new(never)]);

    assert_eq!(chain.provider_names(), ["broken", "empty", "good", "never"]);

    let geocoder = Geocoder::builder().provider(chain).build();
    let results = geocoder.geocode("a").await.expect("results");

    assert_eq!(results.len(), 2);
    assert_eq!(results.first().and_then(|a| a.provided_by.as_deref()), Some("good"));
    assert_eq!(empty_calls.load(Ordering::SeqCst), 1);
    assert_eq!(good_calls.load(Ordering::SeqCst), 1);
    assert_eq!(never_calls.load(Ordering::SeqCst), 0);

    let reversed = geocoder.reverse(1.0, 2.0).await.expect("results");

    assert_eq!(reversed.len(), 2);
}

#[tokio::test]
async fn a_chain_is_empty_when_someone_answered_and_an_error_when_everyone_failed() {
    let (broken, _) = Fake::new("broken", Err("down"));
    let (empty, _) = Fake::new("empty", Ok(0));
    let answered = Geocoder::builder()
        .provider(ChainProvider::new(vec![Arc::new(broken), Arc::new(empty)]))
        .build();

    assert!(answered.geocode("a").await.expect("results").is_empty());

    let (one, _) = Fake::new("one", Err("down"));
    let (two, _) = Fake::new("two", Err("also down"));
    let failed = Geocoder::builder()
        .provider(ChainProvider::new(vec![Arc::new(one), Arc::new(two)]))
        .build();
    let error = failed.geocode("a").await.expect_err("everyone failed");

    assert!(matches!(&error, Error::ChainFailed(message) if message.contains("one") && message.contains("also down")));
}

#[tokio::test]
async fn no_provider_and_bad_coordinates_are_errors() {
    let empty = Geocoder::builder().build();

    assert_eq!(empty.name(), "");
    assert!(matches!(empty.geocode("a").await, Err(Error::NoProvider)));
    assert!(matches!(empty.reverse(91.0, 0.0).await, Err(Error::InvalidArgument(_))));
    assert!(matches!(
        empty.reverse(0.0, 181.0).await,
        Err(Error::InvalidArgument(_))
    ));
    assert!(matches!(
        empty.reverse(f64::NAN, 0.0).await,
        Err(Error::InvalidArgument(_))
    ));
}

#[tokio::test]
async fn results_dump_in_every_format() {
    let (fake, _) = Fake::new("fake", Ok(2));
    let results = Geocoder::builder()
        .provider(fake)
        .build()
        .geocode("a")
        .await
        .expect("results");

    for format in ["geojson", "gpx", "kml", "wkb", "wkt"] {
        assert_eq!(results.dump(format).expect("dump").len(), 2, "{format}");
    }

    assert_eq!(results.dump("wkt").expect("dump")[0], "POINT(20 10)");
    assert!(results.to_json().expect("json").contains("\"Feature\""));
    assert!(results.to_feature_collection().contains("FeatureCollection"));

    let error = results.dump("csv").expect_err("invalid");

    assert_eq!(
        error.to_string(),
        "The dumper specified ('csv') is invalid. Valid dumpers are: geojson, gpx, kml, wkb, wkt."
    );
    assert!(Geocoder::builder().build().using("x").is_err());
}

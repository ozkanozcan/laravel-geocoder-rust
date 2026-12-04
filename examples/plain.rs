//! Geocodes an address with Nominatim and dumps the result, without the framework.
//!
//! ```shell
//! cargo run --example plain --no-default-features
//! ```
//!
//! Sends a real request to the public Nominatim server; set a user agent that identifies your application.

use laravel_geocoder::{CacheOptions, Geocoder, HttpOptions, MemoryCache, Nominatim, endpoints};

#[tokio::main]
async fn main() -> laravel_geocoder::Result<()> {
    let nominatim = Nominatim::new(
        endpoints::NOMINATIM,
        "laravel-geocoder-example/0.1 (https://example.com/contact)",
        None,
        &HttpOptions::default(),
    )?;
    let geocoder = Geocoder::builder()
        .provider(nominatim)
        .cache(MemoryCache::new(), CacheOptions::default())
        .limit(1)
        .build();
    let results = geocoder.geocode("Anitkabir, Ankara").await?;

    for address in &results {
        println!("{:?}", address.formatted_address);
    }

    println!("{}", results.dump("wkt")?.join("\n"));

    Ok(())
}

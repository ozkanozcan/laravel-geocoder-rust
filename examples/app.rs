//! Resolves the geocoder from the Laravel Rust container.
//!
//! ```shell
//! GEOCODER_PROVIDERS=nominatim NOMINATIM_USER_AGENT="MyApp/1.0 (me@example.com)" cargo run --example app
//! ```

use laravel::Application;
use laravel_geocoder::GeocoderServiceProvider;

#[tokio::main]
async fn main() -> laravel::Result<()> {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(GeocoderServiceProvider);
        })
        .create();

    let results = app
        .scope(async || laravel_geocoder::integration::geocode("Anitkabir, Ankara").await)
        .await?;

    println!("{} result(s)", results.len());

    Ok(())
}

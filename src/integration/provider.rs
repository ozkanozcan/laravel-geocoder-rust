use std::sync::Arc;
use std::time::Duration;

use ::laravel::config::{Config, Env};
use ::laravel::container::Registrar;
use ::laravel::foundation::ServiceProvider;

use crate::error::{Error, Result};
use crate::geocoder::{CacheOptions, Geocoder};
use crate::integration::cache::FrameworkCache;
use crate::integration::config::GeocoderConfig;
use crate::provider::Provider;
use crate::providers::{BingMaps, ChainProvider, GeoPlugin, GoogleMaps, Here, Mapbox, Nominatim, OpenCage};

/// Registers the `geocoder` config section, the [`Geocoder`] singleton and the `geocoder:geocode` and
/// `geocoder:reverse` commands.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(laravel_geocoder::GeocoderServiceProvider);
/// })
/// ```
///
/// Resolve the service anywhere with `laravel::resolve::<Geocoder>().await?` or `Inject<Geocoder>`.
#[derive(Debug, Clone, Copy, Default)]
pub struct GeocoderServiceProvider;

impl ServiceProvider for GeocoderServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.singleton(async |app| {
            let settings = app.config().section::<GeocoderConfig>();

            Ok(build_geocoder(settings)?)
        });

        app.discover(env!("CARGO_CRATE_NAME"));
    }
}

/// Build the [`Geocoder`] a configuration describes.
///
/// # Errors
///
/// Fails on an empty provider list, an unknown provider name, or a provider that cannot be built (for
/// example Nominatim without `NOMINATIM_USER_AGENT`). A missing API key is reported when the provider is
/// asked, not here, so a chain can still fall back to its other providers.
pub fn build_geocoder(settings: &GeocoderConfig) -> Result<Geocoder> {
    let options = settings.http_options();
    let names = settings.provider_names();

    if names.is_empty() {
        return Err(Error::Config("GEOCODER_PROVIDERS is empty".to_owned()));
    }

    let mut providers: Vec<Arc<dyn Provider>> = Vec::new();

    for name in &names {
        let provider: Arc<dyn Provider> = match name.as_str() {
            "google_maps" | "google" => Arc::new(GoogleMaps::new(
                settings.google_maps_url.clone(),
                settings.google_maps_api_key.clone(),
                Some(settings.google_maps_region.clone()),
                &options,
            )?),
            "nominatim" | "osm" => Arc::new(
                Nominatim::new(
                    settings.nominatim_url.clone(),
                    settings.nominatim_user_agent.clone().unwrap_or_default(),
                    settings.nominatim_referer.clone(),
                    &options,
                )?
                .with_min_interval(Duration::from_millis(settings.nominatim_min_interval_ms)),
            ),
            "mapbox" => Arc::new(Mapbox::new(
                settings.mapbox_url.clone(),
                settings.mapbox_access_token.clone(),
                &options,
            )?),
            "opencage" => Arc::new(OpenCage::new(
                settings.opencage_url.clone(),
                settings.opencage_api_key.clone(),
                &options,
            )?),
            "here" => Arc::new(Here::new(
                settings.here_geocode_url.clone(),
                settings.here_revgeocode_url.clone(),
                settings.here_api_key.clone(),
                &options,
            )?),
            "bing_maps" | "bing" => Arc::new(BingMaps::new(
                settings.bing_maps_url.clone(),
                settings.bing_maps_api_key.clone(),
                &options,
            )?),
            "geo_plugin" | "geoplugin" => Arc::new(GeoPlugin::new(
                settings.geoplugin_url.clone(),
                settings.geoplugin_auth_key.clone(),
                &options,
            )?),
            other => {
                return Err(Error::Config(format!(
                    "unknown geocoder provider [{other}]; use google_maps, nominatim, mapbox, opencage, here, bing_maps or geo_plugin"
                )));
            }
        };

        providers.push(provider);
    }

    let mut builder = Geocoder::builder().limit(settings.limit.max(1) as usize);

    if providers.len() > 1 {
        builder = builder.provider(ChainProvider::new(providers.clone()));
    }

    for provider in providers {
        builder = builder.shared_provider(provider);
    }

    if let Some(locale) = settings
        .locale
        .as_deref()
        .map(str::trim)
        .filter(|locale| !locale.is_empty())
    {
        builder = builder.locale(locale);
    }

    if settings.cache && !settings.cache_ttl().is_zero() {
        builder = builder.cache_with(
            Arc::new(FrameworkCache::new(settings.cache_store.clone())),
            CacheOptions {
                ttl: settings.cache_ttl(),
            },
        );
    }

    Ok(builder.build())
}

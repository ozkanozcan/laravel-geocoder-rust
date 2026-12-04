//! The geocoding providers.

mod bing_maps;
mod chain;
mod geoplugin;
mod google_maps;
mod here;
mod mapbox;
mod nominatim;
mod opencage;

pub use bing_maps::BingMaps;
pub use chain::ChainProvider;
pub use geoplugin::GeoPlugin;
pub use google_maps::GoogleMaps;
pub use here::Here;
pub use mapbox::Mapbox;
pub use nominatim::Nominatim;
pub use opencage::OpenCage;

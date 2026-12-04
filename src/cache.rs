//! A small async cache abstraction, so results can be cached without tying the core to a framework.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A boxed, sendable future, used by the object-safe [`GeocodeCache`] and [`crate::Provider`] traits.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Where [`crate::Geocoder`] stores finished queries. Values are JSON strings.
///
/// With the `laravel` feature, `GeocoderServiceProvider` plugs in the framework's cache (and the
/// store named by `GEOCODER_CACHE_STORE`). Outside the framework use [`MemoryCache`] or implement
/// this trait for Redis, a database, and so on.
pub trait GeocodeCache: Send + Sync {
    /// The stored value for a key, if present and not expired.
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Option<String>>;

    /// Store a value for `ttl`.
    fn put<'a>(&'a self, key: &'a str, value: String, ttl: Duration) -> BoxFuture<'a, ()>;

    /// Remove a value.
    fn forget<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ()>;
}

/// An in-process cache with per-entry expiry.
#[derive(Debug, Default)]
pub struct MemoryCache {
    entries: Mutex<HashMap<String, (Instant, String)>>,
}

impl MemoryCache {
    /// An empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many entries are stored (expired ones included until they are read).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// Whether the cache holds no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl GeocodeCache for MemoryCache {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);

            match entries.get(key) {
                Some((expires, value)) if *expires > Instant::now() => Some(value.clone()),
                Some(_) => {
                    entries.remove(key);

                    None
                }
                None => None,
            }
        })
    }

    fn put<'a>(&'a self, key: &'a str, value: String, ttl: Duration) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.entries
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key.to_owned(), (Instant::now() + ttl, value));
        })
    }

    fn forget<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.entries.lock().unwrap_or_else(PoisonError::into_inner).remove(key);
        })
    }
}

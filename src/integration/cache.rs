use std::time::Duration;

use crate::cache::{BoxFuture, GeocodeCache};

/// Stores results in a store of the framework's cache manager (`laravel::cache`): the default store, or the one
/// named by `GEOCODER_CACHE_STORE` (the PHP package's `geocoder.cache.store`).
///
/// Cache failures are logged and never fail a query. Calls must run inside the application's scope, as
/// handlers, jobs and commands do.
#[derive(Debug, Clone, Default)]
pub(crate) struct FrameworkCache {
    store: Option<String>,
}

impl FrameworkCache {
    pub(crate) fn new(store: Option<String>) -> Self {
        Self {
            store: store.filter(|store| !store.trim().is_empty()),
        }
    }

    fn repository(&self) -> ::laravel::Result<::laravel::cache::Repository> {
        match &self.store {
            Some(name) => ::laravel::cache::store(name),
            None => ::laravel::cache::manager().default_store(),
        }
    }
}

impl GeocodeCache for FrameworkCache {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let result = match self.repository() {
                Ok(repository) => repository.get::<String>(key).await,
                Err(error) => Err(error),
            };

            match result {
                Ok(value) => value,
                Err(error) => {
                    tracing::warn!(%error, "geocoder cache read failed");

                    None
                }
            }
        })
    }

    fn put<'a>(&'a self, key: &'a str, value: String, ttl: Duration) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let result = match self.repository() {
                Ok(repository) => repository.put(key, value, ttl).await,
                Err(error) => Err(error),
            };

            if let Err(error) = result {
                tracing::warn!(%error, "geocoder cache write failed");
            }
        })
    }

    fn forget<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let result = match self.repository() {
                Ok(repository) => repository.forget(key).await.map(|_| ()),
                Err(error) => Err(error),
            };

            if let Err(error) = result {
                tracing::warn!(%error, "geocoder cache forget failed");
            }
        })
    }
}

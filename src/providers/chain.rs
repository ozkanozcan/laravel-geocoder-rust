use std::fmt;
use std::sync::Arc;

use crate::cache::BoxFuture;
use crate::error::{Error, Result};
use crate::model::Address;
use crate::provider::Provider;
use crate::query::{GeocodeQuery, ReverseQuery};

/// Tries its providers in order and returns the first non-empty answer.
///
/// A provider that fails is logged and skipped, like the `Chain` provider of the PHP library. When every provider
/// failed (none of them answered, not even with an empty list) the chain returns [`Error::ChainFailed`] instead
/// of pretending nothing was found; when at least one answered with an empty list the result is empty.
#[derive(Clone)]
pub struct ChainProvider {
    providers: Vec<Arc<dyn Provider>>,
}

impl fmt::Debug for ChainProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChainProvider")
            .field(
                "providers",
                &self
                    .providers
                    .iter()
                    .map(|provider| provider.name())
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl ChainProvider {
    /// A chain of providers, asked in this order.
    #[must_use]
    pub fn new(providers: Vec<Arc<dyn Provider>>) -> Self {
        Self { providers }
    }

    /// Names of the providers, in order.
    #[must_use]
    pub fn provider_names(&self) -> Vec<String> {
        self.providers
            .iter()
            .map(|provider| provider.name().to_owned())
            .collect()
    }
}

impl Provider for ChainProvider {
    fn name(&self) -> &str {
        "chain"
    }

    fn geocode<'a>(&'a self, query: &'a GeocodeQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut failures = Vec::new();
            let mut answered = false;

            for provider in &self.providers {
                match provider.geocode(query).await {
                    Ok(results) if !results.is_empty() => return Ok(results),
                    Ok(_) => answered = true,
                    Err(error) => {
                        tracing::warn!(provider = provider.name(), %error, "geocoding provider failed, trying the next one");
                        failures.push(format!("{}: {error}", provider.name()));
                    }
                }
            }

            finish(answered, &failures)
        })
    }

    fn reverse<'a>(&'a self, query: &'a ReverseQuery) -> BoxFuture<'a, Result<Vec<Address>>> {
        Box::pin(async move {
            let mut failures = Vec::new();
            let mut answered = false;

            for provider in &self.providers {
                match provider.reverse(query).await {
                    Ok(results) if !results.is_empty() => return Ok(results),
                    Ok(_) => answered = true,
                    Err(error) => {
                        tracing::warn!(provider = provider.name(), %error, "reverse geocoding provider failed, trying the next one");
                        failures.push(format!("{}: {error}", provider.name()));
                    }
                }
            }

            finish(answered, &failures)
        })
    }
}

fn finish(answered: bool, failures: &[String]) -> Result<Vec<Address>> {
    if answered || failures.is_empty() {
        Ok(Vec::new())
    } else {
        Err(Error::ChainFailed(failures.join("; ")))
    }
}

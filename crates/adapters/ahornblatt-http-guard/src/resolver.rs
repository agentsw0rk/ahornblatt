//! The port that resolves host names (replaceable in tests).

use std::net::IpAddr;

use futures_util::future::BoxFuture;

/// Port: resolves a host name to addresses (replaceable in tests).
pub trait Resolver: Send + Sync {
    /// The addresses of `host`.
    fn resolve<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Result<Vec<IpAddr>, String>>;
}

/// The system resolver.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemResolver;

impl Resolver for SystemResolver {
    fn resolve<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Result<Vec<IpAddr>, String>> {
        Box::pin(async move {
            let addresses = tokio::net::lookup_host((host, 0))
                .await
                .map_err(|error| error.to_string())?;
            Ok(addresses.map(|address| address.ip()).collect())
        })
    }
}

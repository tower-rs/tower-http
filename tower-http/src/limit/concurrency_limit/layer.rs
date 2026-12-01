use std::sync::Arc;
use tokio::sync::Semaphore;

use super::ConcurrencyLimit;

/// Limit max number of concurrent requests (per service)
///
/// The layer enforces a same concurrency limit for each inner service separately. In other words,
/// [`ConcurrencyLimit`] middleware constructed from this layer for each service will have its own
/// semaphore and will track and limit requests separately.
///
/// To track and limit multiple services together, see [`SharedConcurrencyLimitLayer`]
///
/// See the [module docs](crate::limit::concurrency_limit) for more details.
#[derive(Clone, Debug)]
pub struct ConcurrencyLimitLayer {
    max: usize,
}

impl ConcurrencyLimitLayer {
    /// Create new [`ConcurrencyLimitLayer`] with semaphore size
    pub fn new(max: usize) -> Self {
        Self { max }
    }
}

impl<S> tower_layer::Layer<S> for ConcurrencyLimitLayer {
    type Service = ConcurrencyLimit<S>;

    fn layer(&self, service: S) -> Self::Service {
        ConcurrencyLimit::new(service, Arc::new(Semaphore::new(self.max)))
    }
}

/// Limit max number of concurrent requests (shared)
///
/// The layer enforces a single concurrency limit for multiple inner services at once. In other
/// words, [`ConcurrencyLimit`] middleware constructed from this layer for each service will have
/// one shared semaphore and will track and limit requests together..
///
/// To track and limit each service separately, see [`ConcurrencyLimitLayer`].
///
/// See the [module docs](crate::limit::concurrency_limit) for more details.
#[derive(Clone, Debug)]
pub struct SharedConcurrencyLimitLayer {
    semaphore: Arc<Semaphore>,
}

impl SharedConcurrencyLimitLayer {
    /// Create new [`SharedConcurrencyLimitLayer`] with shared semaphore
    pub fn new(max: usize) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(max)),
        }
    }

    /// Create [`ConcurrencyLimitLayer`] from semaphore
    pub fn from_semaphore(semaphore: Arc<Semaphore>) -> Self {
        Self { semaphore }
    }
}

impl<S> tower_layer::Layer<S> for SharedConcurrencyLimitLayer {
    type Service = ConcurrencyLimit<S>;

    fn layer(&self, service: S) -> Self::Service {
        ConcurrencyLimit::new(service, self.semaphore.clone())
    }
}

#[cfg(test)]
mod tests {
    use http::{Request, Response};
    use tower::{BoxError, ServiceBuilder};
    use tower_service::Service;

    use crate::test_helpers::Body;

    use super::*;

    #[tokio::test]
    async fn shared_concurrency_limit() {
        let layer = SharedConcurrencyLimitLayer::new(1);
        let mut service = ServiceBuilder::new().layer(layer.clone()).service_fn(echo);

        // driving service to ready pre-acquire semaphore permit, decrease available count
        std::future::poll_fn(|cx| service.poll_ready(cx))
            .await
            .unwrap();
        assert_eq!(0, layer.semaphore.available_permits());

        // creating response future decreases number of permits
        let response_future = service.call(Request::new(Body::empty()));

        // awaiting response future moves permit to response, no change in available count
        let response = response_future.await.unwrap();
        assert_eq!(0, layer.semaphore.available_permits());

        // consuming response frees permit and increase available count
        let body = response.into_body();
        crate::test_helpers::to_bytes(body).await.unwrap();
        assert_eq!(1, layer.semaphore.available_permits());
    }

    async fn echo(req: Request<Body>) -> Result<Response<Body>, BoxError> {
        Ok(Response::new(req.into_body()))
    }
}

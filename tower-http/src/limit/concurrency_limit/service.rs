use http::{Request, Response};
use std::sync::Arc;
use std::task::{ready, Context, Poll};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::PollSemaphore;

use super::{ResponseBody, ResponseFuture};

/// Middleware that limits max number of concurrent in-flight requests.
///
/// See the [module docs](crate::limit::concurrency_limit) for more details.
#[derive(Debug)]
pub struct ConcurrencyLimit<S> {
    inner: S,
    semaphore: PollSemaphore,
    permit: Option<OwnedSemaphorePermit>,
}

impl<S> ConcurrencyLimit<S> {
    /// Create new [`ConcurrencyLimit`] with associated semaphore
    pub fn new(inner: S, semaphore: Arc<Semaphore>) -> Self {
        Self {
            inner,
            semaphore: PollSemaphore::new(semaphore),
            permit: None,
        }
    }

    define_inner_service_accessors!();
}

// Since we hold an `OwnedSemaphorePermit`, we can't derive `Clone`. Instead, when cloning the
// service, create a new service with the same semaphore, but with the permit in the un-acquired
// state.
impl<T: Clone> Clone for ConcurrencyLimit<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            semaphore: self.semaphore.clone(),
            permit: None,
        }
    }
}

impl<S, R, Body> tower_service::Service<Request<R>> for ConcurrencyLimit<S>
where
    S: tower_service::Service<Request<R>, Response = Response<Body>>,
{
    type Response = Response<ResponseBody<Body>>;
    type Error = S::Error;
    type Future = ResponseFuture<S::Future>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        if self.permit.is_none() {
            self.permit = ready!(self.semaphore.poll_acquire(cx));
        }

        self.inner.poll_ready(cx)
    }

    fn call(&mut self, request: Request<R>) -> Self::Future {
        let permit = self
            .permit
            .take()
            .expect("max requests in-flight; poll_ready must be called first");

        let future = self.inner.call(request);
        ResponseFuture {
            inner: future,
            permit: Some(permit),
        }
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
    async fn response_body_consume() {
        let inner = ServiceBuilder::new().service_fn(echo);
        let semaphore = Arc::new(Semaphore::new(1));
        let mut service = ConcurrencyLimit::new(inner, semaphore.clone());

        // driving service to ready pre-acquire semaphore permit, decrease available count
        std::future::poll_fn(|cx| service.poll_ready(cx))
            .await
            .unwrap();
        assert_eq!(0, semaphore.available_permits());

        // creating response future decreases number of permits
        let response_future = service.call(Request::new(Body::empty()));

        // awaiting response future moves permit to response, no change in available count
        let response = response_future.await.unwrap();
        assert_eq!(0, semaphore.available_permits());

        // consuming response frees permit and increase available count
        let body = response.into_body();
        crate::test_helpers::to_bytes(body).await.unwrap();
        assert_eq!(1, semaphore.available_permits());
    }

    #[tokio::test]
    async fn response_body_drop() {
        let inner = ServiceBuilder::new().service_fn(echo);
        let semaphore = Arc::new(Semaphore::new(1));
        let mut service = ConcurrencyLimit::new(inner, semaphore.clone());

        std::future::poll_fn(|cx| service.poll_ready(cx))
            .await
            .unwrap();
        assert_eq!(0, semaphore.available_permits());

        let response = service.call(Request::new(Body::empty())).await.unwrap();
        assert_eq!(0, semaphore.available_permits());

        // droping response body frees permit
        std::mem::drop(response.into_body());
        assert_eq!(1, semaphore.available_permits());
    }

    #[tokio::test]
    async fn service_error() {
        let inner = ServiceBuilder::new().service_fn(error);
        let semaphore = Arc::new(Semaphore::new(1));
        let mut service = ConcurrencyLimit::new(inner, semaphore.clone());

        std::future::poll_fn(|cx| service.poll_ready(cx))
            .await
            .unwrap();
        assert_eq!(0, semaphore.available_permits());

        // inner service error frees permit
        let result = service.call(Request::new(Body::empty())).await;
        assert!(result.is_err());
        assert_eq!(1, semaphore.available_permits());
    }

    async fn echo(req: Request<Body>) -> Result<Response<Body>, BoxError> {
        Ok(Response::new(req.into_body()))
    }

    async fn error(_req: Request<Body>) -> Result<Response<Body>, BoxError> {
        Err("ERROR".into())
    }
}

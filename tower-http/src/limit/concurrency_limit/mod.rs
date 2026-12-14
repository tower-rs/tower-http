//! Limit the max number of concurrently processed requests.
//!
//! The service sets a maximum limit to the number of concurrently processed requests. The
//! processing of a request starts when it is received by the service (`tower::Service::call` is
//! called) and is considered complete when the response body is consumed, dropped, or an error
//! happens.
//!
//! Internally, it uses semaphore to track and limit number of in-flight requests
//!
//! # Relation to `ConcurrencyLimit` from `tower` crate
//!
//! The `tower::limit::concurrency::ConcurrencyLimit` service uses a different definition of
//! 'request processing'. It starts when request is received by `tower::Service::call`, and ends
//! immediately after response is produced.
//!
//! In some cases it may not work properly with [`http::Response`], as it does not account for
//! process of consuming response body.
//!
//! When stream is used as response body, the process of consuming it (i.e. streaming to called)
//! may take longer and use more resources than just producing the response itself. And, often, it
//! is the number of streams we are processing concurrently that we want to limit.
//!
//! The service version from [`tower-http`](crate) takes response body consumption into
//! consideration and *will* limit number of concurrent streams correctly.
//!
//! ```
//! use std::convert::Infallible;
//! use bytes::Bytes;
//! use http::{Request, Response};
//! use http_body_util::Full;
//! use tower::{Service, ServiceExt, ServiceBuilder};
//! use tower_http::limit::concurrency_limit::ConcurrencyLimitLayer;
//!
//! async fn handle(req: Request<Full<Bytes>>) -> Result<Response<Full<Bytes>>, Infallible> {
//!     // ...
//!     # Ok(Response::new(Full::default()))
//! }
//!
//! # #[tokio::main]
//! # async fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut service = ServiceBuilder::new()
//!     // limit number of concurrent requests to 3
//!     .layer(ConcurrencyLimitLayer::new(3))
//!     .service_fn(handle);
//!
//! // Call the service.
//! let response = service
//!     .ready()
//!     .await?
//!     .call(Request::new(Full::default()))
//!     .await?;
//! # Ok(())
//! # }
//! ```
//!

mod body;
mod future;
mod layer;
mod service;

pub use body::ResponseBody;
pub use future::ResponseFuture;
pub use layer::ConcurrencyLimitLayer;
pub use layer::SharedConcurrencyLimitLayer;
pub use service::ConcurrencyLimit;

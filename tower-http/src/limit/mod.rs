//! Middlewares for adding limits to services.
//!
//! Supported metrics:
//!
//! - [Request body limits][]: Limit size of request body
//! - [Concurrency limits][]: Limit number of concurrent requests
//!
//! [Request body limits]: body_limit
//! [Concurrency limits]: concurrency_limit

#[cfg(feature = "limit")]
pub mod body_limit;

// Data types re-exported here provide backward-compatibility for code depending on their original
// location directly in `limits` module, before they have been moved to `body_limit` sub-module.
#[cfg(feature = "limit")]
pub use body_limit::RequestBodyLimit;
#[cfg(feature = "limit")]
pub use body_limit::RequestBodyLimitLayer;
#[cfg(feature = "limit")]
pub use body_limit::ResponseBody;
#[cfg(feature = "limit")]
pub use body_limit::ResponseFuture;

#[cfg(feature = "concurrency-limit")]
pub mod concurrency_limit;

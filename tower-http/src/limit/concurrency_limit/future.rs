use http::Response;
use pin_project_lite::pin_project;
use std::future::Future;
use std::pin::Pin;
use std::task::{ready, Context, Poll};
use tokio::sync::OwnedSemaphorePermit;

use super::ResponseBody;

pin_project! {

    /// Response future for [`ConcurrencyLimit`]
    pub struct ResponseFuture<F> {
        #[pin]
        pub(super) inner: F,

        // The permit is stored inside option, so that we can take it out from the future on its
        // completion and pass it to the ResponseBody. The permit has to be dropped only after
        // ResponseBody is consumed.
        pub(super) permit: Option<OwnedSemaphorePermit>,
    }
}

impl<F, B, E> Future for ResponseFuture<F>
where
    F: Future<Output = Result<Response<B>, E>>,
{
    type Output = Result<Response<ResponseBody<B>>, E>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.project();
        let response = ready!(this.inner.poll(cx))?;

        let permit = this.permit.take().unwrap();
        let response = response.map(move |body| ResponseBody {
            inner: body,
            permit,
        });

        Poll::Ready(Ok(response))
    }
}

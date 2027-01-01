use crate::{compression::CompressionLevel, BoxError};
#[cfg(feature = "compression-br")]
use async_compression::tokio::write::BrotliEncoder;
#[cfg(feature = "compression-gzip")]
use async_compression::tokio::write::GzipEncoder;
#[cfg(feature = "compression-deflate")]
use async_compression::tokio::write::ZlibEncoder;
#[cfg(feature = "compression-zstd")]
use async_compression::tokio::write::ZstdEncoder;
use bytes::{Buf, Bytes};
use http_body::{Body, Frame};
use pin_project_lite::pin_project;
use std::{
    io, mem,
    pin::Pin,
    task::{ready, Context, Poll},
};
use tokio::io::AsyncWrite;

use super::pin_project_cfg::pin_project_cfg;

pin_project! {
    /// Response body of [`Compression`].
    ///
    /// [`Compression`]: super::Compression
    pub struct CompressionBody<B>
    where
        B: Body,
    {
        #[pin]
        pub(crate) inner: BodyInner<B>,
    }
}

impl<B> Default for CompressionBody<B>
where
    B: Body + Default,
{
    fn default() -> Self {
        Self {
            inner: BodyInner::Identity {
                inner: B::default(),
            },
        }
    }
}

impl<B> CompressionBody<B>
where
    B: Body,
{
    pub(crate) fn new(inner: BodyInner<B>) -> Self {
        Self { inner }
    }

    /// Get a reference to the inner body
    pub fn get_ref(&self) -> &B {
        match &self.inner {
            #[cfg(feature = "compression-gzip")]
            BodyInner::Gzip { inner } => &inner.body,
            #[cfg(feature = "compression-deflate")]
            BodyInner::Deflate { inner } => &inner.body,
            #[cfg(feature = "compression-br")]
            BodyInner::Brotli { inner } => &inner.body,
            #[cfg(feature = "compression-zstd")]
            BodyInner::Zstd { inner } => &inner.body,
            BodyInner::Identity { inner } => inner,
        }
    }

    /// Get a mutable reference to the inner body
    pub fn get_mut(&mut self) -> &mut B {
        match &mut self.inner {
            #[cfg(feature = "compression-gzip")]
            BodyInner::Gzip { inner } => &mut inner.body,
            #[cfg(feature = "compression-deflate")]
            BodyInner::Deflate { inner } => &mut inner.body,
            #[cfg(feature = "compression-br")]
            BodyInner::Brotli { inner } => &mut inner.body,
            #[cfg(feature = "compression-zstd")]
            BodyInner::Zstd { inner } => &mut inner.body,
            BodyInner::Identity { inner } => inner,
        }
    }

    /// Get a pinned mutable reference to the inner body
    pub fn get_pin_mut(self: Pin<&mut Self>) -> Pin<&mut B> {
        match self.project().inner.project() {
            #[cfg(feature = "compression-gzip")]
            BodyInnerProj::Gzip { inner } => inner.project().body,
            #[cfg(feature = "compression-deflate")]
            BodyInnerProj::Deflate { inner } => inner.project().body,
            #[cfg(feature = "compression-br")]
            BodyInnerProj::Brotli { inner } => inner.project().body,
            #[cfg(feature = "compression-zstd")]
            BodyInnerProj::Zstd { inner } => inner.project().body,
            BodyInnerProj::Identity { inner } => inner,
        }
    }

    /// Consume `self`, returning the inner body
    pub fn into_inner(self) -> B {
        match self.inner {
            #[cfg(feature = "compression-gzip")]
            BodyInner::Gzip { inner } => inner.body,
            #[cfg(feature = "compression-deflate")]
            BodyInner::Deflate { inner } => inner.body,
            #[cfg(feature = "compression-br")]
            BodyInner::Brotli { inner } => inner.body,
            #[cfg(feature = "compression-zstd")]
            BodyInner::Zstd { inner } => inner.body,
            BodyInner::Identity { inner } => inner,
        }
    }
}

pin_project_cfg! {
    #[project = BodyInnerProj]
    pub(crate) enum BodyInner<B>
    where
        B: Body,
    {
        #[cfg(feature = "compression-gzip")]
        Gzip {
            #[pin]
            inner: EncodeBody<B, GzipEncoder<Vec<u8>>>,
        },
        #[cfg(feature = "compression-deflate")]
        Deflate {
            #[pin]
            inner: EncodeBody<B, ZlibEncoder<Vec<u8>>>,
        },
        #[cfg(feature = "compression-br")]
        Brotli {
            #[pin]
            inner: EncodeBody<B, BrotliEncoder<Vec<u8>>>,
        },
        #[cfg(feature = "compression-zstd")]
        Zstd {
            #[pin]
            inner: EncodeBody<B, ZstdEncoder<Vec<u8>>>,
        },
        Identity {
            #[pin]
            inner: B,
        },
    }
}

impl<B: Body> BodyInner<B> {
    #[cfg(feature = "compression-gzip")]
    pub(crate) fn gzip(body: B, quality: CompressionLevel) -> Self {
        let encoder = GzipEncoder::with_quality(Vec::new(), quality.into_async_compression());
        Self::Gzip {
            inner: EncodeBody::new(body, encoder),
        }
    }

    #[cfg(feature = "compression-deflate")]
    pub(crate) fn deflate(body: B, quality: CompressionLevel) -> Self {
        let encoder = ZlibEncoder::with_quality(Vec::new(), quality.into_async_compression());
        Self::Deflate {
            inner: EncodeBody::new(body, encoder),
        }
    }

    #[cfg(feature = "compression-br")]
    pub(crate) fn brotli(body: B, quality: CompressionLevel) -> Self {
        // Use the same default as NGINX for on-the-fly compression. Brotli's
        // default level of 11 is too slow for this use case.
        let level = match quality {
            CompressionLevel::Default => async_compression::Level::Precise(4),
            other => other.into_async_compression(),
        };
        let encoder = BrotliEncoder::with_quality(Vec::new(), level);
        Self::Brotli {
            inner: EncodeBody::new(body, encoder),
        }
    }

    #[cfg(feature = "compression-zstd")]
    pub(crate) fn zstd(body: B, quality: CompressionLevel) -> Self {
        // Chromium limits the window to 8 MB (https://issues.chromium.org/issues/41493659).
        // Level 17 is the first level with an 8 MB window. Setting the limit for
        // lower levels would increase the window size.
        let level = quality.into_async_compression();
        let encoder = if matches!(
            quality,
            CompressionLevel::Best | CompressionLevel::Precise(17..)
        ) {
            let params = [async_compression::zstd::CParameter::window_log(23)];
            ZstdEncoder::with_quality_and_params(Vec::new(), level, &params)
        } else {
            ZstdEncoder::with_quality(Vec::new(), level)
        };
        Self::Zstd {
            inner: EncodeBody::new(body, encoder),
        }
    }

    pub(crate) fn identity(inner: B) -> Self {
        Self::Identity { inner }
    }
}

impl<B> Body for CompressionBody<B>
where
    B: Body,
    B::Error: Into<BoxError>,
{
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
        match self.project().inner.project() {
            #[cfg(feature = "compression-gzip")]
            BodyInnerProj::Gzip { inner } => inner.poll_frame(cx, GzipEncoder::get_mut),
            #[cfg(feature = "compression-deflate")]
            BodyInnerProj::Deflate { inner } => inner.poll_frame(cx, ZlibEncoder::get_mut),
            #[cfg(feature = "compression-br")]
            BodyInnerProj::Brotli { inner } => inner.poll_frame(cx, BrotliEncoder::get_mut),
            #[cfg(feature = "compression-zstd")]
            BodyInnerProj::Zstd { inner } => inner.poll_frame(cx, ZstdEncoder::get_mut),
            BodyInnerProj::Identity { inner } => match ready!(inner.poll_frame(cx)) {
                Some(Ok(frame)) => {
                    let frame = frame.map_data(|mut buf| buf.copy_to_bytes(buf.remaining()));
                    Poll::Ready(Some(Ok(frame)))
                }
                Some(Err(err)) => Poll::Ready(Some(Err(err.into()))),
                None => Poll::Ready(None),
            },
        }
    }

    fn size_hint(&self) -> http_body::SizeHint {
        if let BodyInner::Identity { inner } = &self.inner {
            inner.size_hint()
        } else {
            http_body::SizeHint::new()
        }
    }

    fn is_end_stream(&self) -> bool {
        if let BodyInner::Identity { inner } = &self.inner {
            inner.is_end_stream()
        } else {
            false
        }
    }
}

pin_project! {
    pub(crate) struct EncodeBody<B, E>
    where
        B: Body,
    {
        #[pin]
        body: B,
        encoder: E,
        state: State<B::Data>,
        needs_flush: bool,
    }
}

enum State<D> {
    Reading,
    Writing(D),
    Finishing(Option<Frame<D>>),
    Trailers(Option<Frame<D>>),
    Done,
}

impl<B: Body, E: AsyncWrite + Unpin> EncodeBody<B, E> {
    fn new(body: B, encoder: E) -> Self {
        Self {
            body,
            encoder,
            state: State::Reading,
            needs_flush: false,
        }
    }

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        output: impl Fn(&mut E) -> &mut Vec<u8>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>>
    where
        B::Error: Into<BoxError>,
    {
        // Don't buffer the compressed form of an arbitrarily large body frame.
        const CHUNK_SIZE: usize = 8192;
        let mut this = self.project();
        loop {
            match this.state {
                State::Reading => match this.body.as_mut().poll_frame(cx) {
                    Poll::Ready(Some(Ok(frame))) => {
                        *this.state = match frame.into_data() {
                            Ok(data) => State::Writing(data),
                            Err(frame) => State::Finishing(Some(frame)),
                        };
                    }
                    Poll::Ready(Some(Err(err))) => return Poll::Ready(Some(Err(err.into()))),
                    Poll::Ready(None) => *this.state = State::Finishing(None),
                    Poll::Pending if *this.needs_flush => {
                        // Only flush once per stall, not between immediately ready
                        // frames or when polled again without new input.
                        ready!(Pin::new(&mut *this.encoder).poll_flush(cx))?;
                        *this.needs_flush = false;
                        if output(this.encoder).is_empty() {
                            return Poll::Pending;
                        }
                        break;
                    }
                    Poll::Pending => return Poll::Pending,
                },
                State::Writing(data) => {
                    if !data.has_remaining() {
                        *this.state = State::Reading;
                        continue;
                    }
                    let chunk = data.chunk();
                    let chunk = &chunk[..chunk.len().min(CHUNK_SIZE)];
                    let n = ready!(Pin::new(&mut *this.encoder).poll_write(cx, chunk))?;
                    if n == 0 {
                        let err = io::Error::from(io::ErrorKind::WriteZero);
                        return Poll::Ready(Some(Err(err.into())));
                    }
                    data.advance(n);
                    *this.needs_flush = true;
                    if output(this.encoder).len() >= CHUNK_SIZE {
                        break;
                    }
                }
                State::Finishing(frame) => {
                    ready!(Pin::new(&mut *this.encoder).poll_shutdown(cx))?;
                    *this.state = match frame.take() {
                        Some(frame) => State::Trailers(Some(frame)),
                        None => State::Done,
                    };
                    if !output(this.encoder).is_empty() {
                        break;
                    }
                }
                State::Trailers(frame) => {
                    let frame = match frame.take() {
                        Some(frame) => frame,
                        None => match ready!(this.body.poll_frame(cx)) {
                            Some(Ok(frame)) => frame,
                            Some(Err(err)) => return Poll::Ready(Some(Err(err.into()))),
                            None => return Poll::Ready(None),
                        },
                    };
                    if frame.data_ref().map_or(false, Buf::has_remaining) {
                        return Poll::Ready(Some(Err("unexpected data after trailers".into())));
                    }
                    return Poll::Ready(Some(Ok(
                        frame.map_data(|mut data| data.copy_to_bytes(data.remaining()))
                    )));
                }
                State::Done => return Poll::Ready(None),
            }
        }

        let bytes = mem::take(output(this.encoder));
        Poll::Ready(Some(Ok(Frame::data(Bytes::from(bytes)))))
    }
}

// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Reads the rest of a request body nobody wanted.
//!
//! A handler can answer without reading the body: no session, the wrong method, an unknown
//! page. hyper then closes the connection unless the whole body is already there. A reverse
//! proxy that is still passing the body on gets a broken pipe, and its visitor a 502 instead of
//! that answer. So an unread body is read to its end and thrown away, up to a size and a time;
//! past those the connection closes as before.

use axum::{
    body::{Body, Bytes, HttpBody},
    extract::Request,
    http::header::EXPECT,
    middleware::Next,
    response::Response,
};
use std::{
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

/// axum's own default limit for a body that is read.
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_TIME: Duration = Duration::from_secs(10);

pub async fn unread_bodies(req: Request, next: Next) -> Response {
    // A client that asked first (`Expect: 100-continue`) may never send the body after a
    // refusal, and could use the connection for its next request.
    if req.body().is_end_stream() || req.headers().contains_key(EXPECT) {
        return next.run(req).await;
    }
    next.run(req.map(|b| Body::new(Drained(Some(b))))).await
}

/// The body as it came. Dropped before its end, the rest is read in the background.
struct Drained(Option<Body>);

impl HttpBody for Drained {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, axum::Error>>> {
        let Some(body) = self.0.as_mut() else {
            return Poll::Ready(None);
        };
        let frame = Pin::new(body).poll_frame(cx);
        if let Poll::Ready(None | Some(Err(_))) = frame {
            self.0 = None;
        }
        frame
    }

    fn is_end_stream(&self) -> bool {
        self.0.as_ref().is_none_or(HttpBody::is_end_stream)
    }

    fn size_hint(&self) -> http_body::SizeHint {
        self.0
            .as_ref()
            .map_or_else(|| http_body::SizeHint::with_exact(0), HttpBody::size_hint)
    }
}

impl Drop for Drained {
    fn drop(&mut self) {
        let Some(body) = self.0.take() else { return };
        if body.is_end_stream() || body.size_hint().lower() > MAX_BYTES {
            return;
        }
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(tokio::time::timeout(MAX_TIME, discard(body)));
        }
    }
}

async fn discard(mut body: Body) {
    let mut left = MAX_BYTES;
    while let Some(Ok(frame)) = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await
    {
        let n = frame.data_ref().map_or(0, |d| d.len() as u64);
        match left.checked_sub(n) {
            Some(l) => left = l,
            None => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, http::StatusCode, routing::post};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
    };

    async fn server() -> TcpStream {
        let app = Router::new()
            .route("/echo", post(|body: String| async move { body }))
            .fallback(|| async { (StatusCode::NOT_FOUND, "no such page") });
        let bound = crate::listen::bind(&crate::listen::parse("127.0.0.1:0").unwrap())
            .await
            .unwrap();
        let port = bound.tcp_port().unwrap();
        tokio::spawn(crate::listen::serve(
            vec![bound],
            app,
            std::future::pending::<()>(),
        ));
        TcpStream::connect(("127.0.0.1", port)).await.unwrap()
    }

    /// Reads until `end` shows up; panics when the connection closes first.
    async fn read_to(s: &mut TcpStream, end: &str) -> String {
        let mut got = Vec::new();
        let mut buf = [0; 1024];
        loop {
            let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut buf))
                .await
                .expect("no answer")
                .expect("the connection broke");
            assert!(n > 0, "closed after {:?}", String::from_utf8_lossy(&got));
            got.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&got);
            if text.ends_with(end) {
                return text.into_owned();
            }
        }
    }

    fn head(path: &str, len: u64) -> String {
        format!("POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {len}\r\n\r\n")
    }

    /// What a proxy does: the head, and the body a moment later.
    #[tokio::test]
    async fn an_early_answer_keeps_the_connection() {
        let mut s = server().await;
        s.write_all(head("/graphql", 5).as_bytes()).await.unwrap();
        assert!(read_to(&mut s, "no such page").await.contains("404"));
        s.write_all(b"hello").await.unwrap();
        // The connection is still good, and starts at the next request.
        s.write_all(head("/echo", 5).as_bytes()).await.unwrap();
        s.write_all(b"again").await.unwrap();
        assert!(read_to(&mut s, "again").await.contains("200 OK"));
    }

    #[tokio::test]
    async fn a_body_past_the_limit_still_closes() {
        let mut s = server().await;
        s.write_all(head("/graphql", MAX_BYTES + 1).as_bytes())
            .await
            .unwrap();
        read_to(&mut s, "no such page").await;
        let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut [0; 16]))
            .await
            .expect("still open");
        assert_eq!(n.unwrap_or(0), 0);
    }
}

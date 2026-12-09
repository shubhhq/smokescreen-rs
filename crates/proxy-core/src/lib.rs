//! Streaming HTTP/1 forward proxy with policy-controlled, DNS-pinned dialing.
use bytes::Bytes;
use http_body_util::{BodyExt, Full, combinators::UnsyncBoxBody};
use hyper::{
    Method, Request, Response, StatusCode,
    body::Incoming,
    header::{HOST, HeaderMap, HeaderValue},
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    convert::Infallible,
    future::Future,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::{TcpListener, TcpStream, lookup_host},
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

type BoxError = Box<dyn std::error::Error + Send + Sync>;
type Body = UnsyncBoxBody<Bytes, BoxError>;

/// Both methods must fail closed. Every DNS answer is checked before dialing.
pub trait Policy: Send + Sync + 'static {
    fn allows_destination(&self, host: &str, port: u16) -> bool;
    fn allows_ip(&self, ip: IpAddr) -> bool;
}

#[derive(Clone, Debug)]
pub struct Limits {
    pub connect_timeout: Duration,
    /// Absolute lifetime, including body streaming or CONNECT tunnel activity.
    pub request_timeout: Duration,
    pub max_connections: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(10),
            request_timeout: Duration::from_secs(300),
            max_connections: 1024,
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum ProxyError {
    #[error("invalid proxy target")]
    InvalidTarget,
    #[error("egress denied")]
    Denied,
    #[error("upstream failed: {0}")]
    Upstream(#[from] std::io::Error),
    #[error("upstream HTTP failed: {0}")]
    Http(#[from] hyper::Error),
    #[error("upstream timed out")]
    Timeout,
}
impl ProxyError {
    fn status(&self) -> StatusCode {
        match self {
            Self::InvalidTarget => StatusCode::BAD_REQUEST,
            Self::Denied => StatusCode::FORBIDDEN,
            Self::Timeout => StatusCode::GATEWAY_TIMEOUT,
            _ => StatusCode::BAD_GATEWAY,
        }
    }
}

pub struct Proxy<P> {
    policy: Arc<P>,
    limits: Limits,
}
impl<P: Policy> Proxy<P> {
    pub fn new(policy: P, limits: Limits) -> Self {
        Self {
            policy: Arc::new(policy),
            limits,
        }
    }

    /// Stops accepting and cancels active connections when `shutdown` resolves.
    pub async fn serve(
        &self,
        listener: TcpListener,
        shutdown: impl Future<Output = ()>,
    ) -> std::io::Result<()> {
        if self.limits.max_connections == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "max_connections must be positive",
            ));
        }
        let permits = Arc::new(Semaphore::new(self.limits.max_connections));
        let tasks = TaskTracker::new();
        let cancel = CancellationToken::new();
        tokio::pin!(shutdown);
        let result = loop {
            let accepted = tokio::select! {
                _ = &mut shutdown => break Ok(()),
                accepted = listener.accept() => accepted,
            };
            let (stream, peer) = match accepted {
                Ok(value) => value,
                Err(err) => break Err(err),
            };
            let Ok(permit) = permits.clone().try_acquire_owned() else {
                drop(stream);
                continue;
            };
            let context = Context {
                policy: self.policy.clone(),
                limits: self.limits.clone(),
                tasks: tasks.clone(),
                cancel: cancel.clone(),
                permit: Arc::new(permit),
            };
            let stopped = cancel.clone();
            tasks.spawn(async move {
                let service = hyper::service::service_fn(move |req| {
                    let context = context.clone();
                    async move { Ok::<_, Infallible>(context.handle(req, peer).await) }
                });
                let mut builder = hyper::server::conn::http1::Builder::new();
                builder.timer(TokioTimer::new()).header_read_timeout(Duration::from_secs(10)).max_buf_size(32 * 1024);
                tokio::select! {
                    _ = stopped.cancelled() => {},
                    result = builder.serve_connection(TokioIo::new(stream), service).with_upgrades() => {
                        if let Err(err) = result { tracing::debug!(%peer, %err, "client connection ended"); }
                    }
                }
            });
        };
        cancel.cancel();
        tasks.close();
        tasks.wait().await;
        result
    }
}

struct Context<P> {
    policy: Arc<P>,
    limits: Limits,
    tasks: TaskTracker,
    cancel: CancellationToken,
    // The tunnel retains the inbound connection's capacity slot after upgrade.
    permit: Arc<OwnedSemaphorePermit>,
}
impl<P> Clone for Context<P> {
    fn clone(&self) -> Self {
        Self {
            policy: self.policy.clone(),
            limits: self.limits.clone(),
            tasks: self.tasks.clone(),
            cancel: self.cancel.clone(),
            permit: self.permit.clone(),
        }
    }
}
impl<P: Policy> Context<P> {
    async fn handle(self, req: Request<Incoming>, peer: SocketAddr) -> Response<Body> {
        let method = req.method().clone();
        // Log authority only: URLs and credentials may contain secrets.
        let authority = req
            .uri()
            .authority()
            .map(ToString::to_string)
            .unwrap_or_default();
        let result = timeout(self.limits.request_timeout, self.forward(req))
            .await
            .unwrap_or(Err(ProxyError::Timeout));
        let response = match result {
            Ok(response) => response,
            Err(err) => {
                tracing::warn!(%peer, %method, %authority, %err, "proxy request rejected");
                response(
                    err.status(),
                    err.status().canonical_reason().unwrap_or("proxy error"),
                )
            }
        };
        tracing::info!(%peer, %method, %authority, status = response.status().as_u16(), "proxy decision");
        response
    }

    async fn dial(&self, host: &str, port: u16) -> Result<TcpStream, ProxyError> {
        if !self.policy.allows_destination(host, port) {
            return Err(ProxyError::Denied);
        }
        timeout(self.limits.connect_timeout, async {
            let addresses: Vec<_> = lookup_host((host, port)).await?.collect();
            if addresses.is_empty() {
                return Err(ProxyError::Upstream(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "no DNS answers",
                )));
            }
            if addresses
                .iter()
                .any(|addr| !self.policy.allows_ip(addr.ip()))
            {
                return Err(ProxyError::Denied);
            }
            let mut last = None;
            for address in addresses {
                // A SocketAddr is passed directly: no second hostname resolution.
                match TcpStream::connect(address).await {
                    Ok(stream) => return Ok(stream),
                    Err(err) => last = Some(err),
                }
            }
            Err(ProxyError::Upstream(last.expect("non-empty DNS answers")))
        })
        .await
        .map_err(|_| ProxyError::Timeout)?
    }

    async fn forward(&self, mut req: Request<Incoming>) -> Result<Response<Body>, ProxyError> {
        let connect = req.method() == Method::CONNECT;
        let uri = req.uri().clone();
        let authority = uri.authority().ok_or(ProxyError::InvalidTarget)?;
        if authority.as_str().contains('@') || req.headers().contains_key("upgrade") {
            return Err(ProxyError::InvalidTarget);
        }
        if connect {
            if uri.scheme().is_some() || uri.path_and_query().is_some() {
                return Err(ProxyError::InvalidTarget);
            }
        } else if uri.scheme_str() != Some("http") {
            return Err(ProxyError::InvalidTarget);
        }
        let host = authority
            .host()
            .trim_start_matches('[')
            .trim_end_matches(']');
        let port = match authority.port() {
            Some(port) => port.as_u16(),
            None if connect => return Err(ProxyError::InvalidTarget),
            None => 80,
        };
        if port == 0 {
            return Err(ProxyError::InvalidTarget);
        }
        let mut stream = self.dial(host, port).await?;
        if connect {
            let upgrade = hyper::upgrade::on(&mut req);
            let cancel = self.cancel.clone();
            let lifetime = self.limits.request_timeout;
            let permit = self.permit.clone();
            self.tasks.spawn(async move {
                let _permit = permit;
                tokio::select! {
                    _ = cancel.cancelled() => {},
                    _ = timeout(lifetime, async {
                        if let Ok(upgraded) = upgrade.await {
                            let mut client = TokioIo::new(upgraded);
                            if let Err(err) = tokio::io::copy_bidirectional(&mut client, &mut stream).await {
                                tracing::debug!(%err, "tunnel ended");
                            }
                        }
                    }) => {},
                }
            });
            return Ok(response(StatusCode::OK, ""));
        }
        strip_hop_headers(req.headers_mut());
        req.headers_mut().insert(
            HOST,
            HeaderValue::from_str(authority.as_str()).map_err(|_| ProxyError::InvalidTarget)?,
        );
        *req.uri_mut() = uri
            .path_and_query()
            .map(|path| path.as_str())
            .unwrap_or("/")
            .parse()
            .map_err(|_| ProxyError::InvalidTarget)?;
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
        let cancel = self.cancel.clone();
        let lifetime = self.limits.request_timeout;
        self.tasks.spawn(async move {
            tokio::select! {
                _ = cancel.cancelled() => {},
                _ = timeout(lifetime, connection) => {},
            }
        });
        let mut res = sender.send_request(req).await?;
        strip_hop_headers(res.headers_mut());
        Ok(res.map(|body| body.map_err(|err| Box::new(err) as BoxError).boxed_unsync()))
    }
}
fn response(status: StatusCode, message: &str) -> Response<Body> {
    let mut response = Response::new(
        Full::new(Bytes::copy_from_slice(message.as_bytes()))
            .map_err(|never| match never {})
            .boxed_unsync(),
    );
    *response.status_mut() = status;
    response
}
fn strip_hop_headers(headers: &mut HeaderMap) {
    let named: Vec<_> = headers
        .get_all("connection")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|name| name.trim().to_owned())
        .collect();
    for name in named {
        headers.remove(name);
    }
    for name in [
        "connection",
        "proxy-connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ] {
        headers.remove(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removes_connection_nominated_headers_and_credentials() {
        let mut headers = HeaderMap::new();
        headers.append("connection", "x-secret, keep-alive".parse().unwrap());
        headers.append("connection", "x-other".parse().unwrap());
        headers.insert("x-secret", "secret".parse().unwrap());
        headers.insert("x-other", "secret".parse().unwrap());
        headers.insert("proxy-authorization", "Basic secret".parse().unwrap());
        headers.insert("content-type", "text/plain".parse().unwrap());
        strip_hop_headers(&mut headers);
        assert_eq!(headers.len(), 1);
        assert!(headers.contains_key("content-type"));
    }
}

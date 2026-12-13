use crate::{
    Body, BoxError, Decision, Limits, Metrics, Middleware, Policy, RequestAction, RequestContext,
    Resolver, SystemResolver, TlsSettings, io::IdleIo, response,
};
use http_body_util::BodyExt;
use hyper::{
    Method, Request, Response, StatusCode,
    body::Incoming,
    header::{HOST, HeaderMap, HeaderValue},
    upgrade::OnUpgrade,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    convert::Infallible,
    future::Future,
    io,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore},
    time::{Instant, timeout, timeout_at},
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

#[derive(Debug, thiserror::Error)]
enum ProxyError {
    #[error("invalid proxy target")]
    InvalidTarget,
    #[error("CONNECT requires a port")]
    MissingConnectPort,
    #[error("egress denied")]
    Denied,
    #[error("upstream failed: {0}")]
    Upstream(#[from] io::Error),
    #[error("upstream HTTP failed: {0}")]
    Http(#[from] hyper::Error),
    #[error("upstream timed out")]
    Timeout,
}
impl ProxyError {
    fn status(&self, smokescreen_denials: bool) -> StatusCode {
        match self {
            Self::Denied | Self::MissingConnectPort if smokescreen_denials => {
                StatusCode::PROXY_AUTHENTICATION_REQUIRED
            }
            Self::InvalidTarget | Self::MissingConnectPort => StatusCode::BAD_REQUEST,
            Self::Denied => StatusCode::FORBIDDEN,
            Self::Timeout => StatusCode::GATEWAY_TIMEOUT,
            _ => StatusCode::BAD_GATEWAY,
        }
    }
}

pub struct Proxy<P> {
    policy: Arc<P>,
    smokescreen_denials: bool,
    limits: Limits,
    resolver: Arc<dyn Resolver>,
    middleware: Vec<Arc<dyn Middleware>>,
    tls: Option<TlsSettings>,
    metrics: Arc<Metrics>,
}
impl<P: Policy> Proxy<P> {
    pub fn new(policy: P, limits: Limits) -> Self {
        Self {
            policy: Arc::new(policy),
            smokescreen_denials: false,
            limits,
            resolver: Arc::new(SystemResolver),
            middleware: Vec::new(),
            tls: None,
            metrics: Arc::new(Metrics::default()),
        }
    }
    /// Use Go Smokescreen's 407 response for local denials and missing CONNECT ports.
    /// Upstream responses and HTTP parser errors are unaffected.
    pub fn with_smokescreen_denials(mut self) -> Self {
        self.smokescreen_denials = true;
        self
    }
    pub fn with_resolver(mut self, resolver: impl Resolver) -> Self {
        self.resolver = Arc::new(resolver);
        self
    }
    pub fn with_middleware(mut self, middleware: impl Middleware) -> Self {
        self.middleware.push(Arc::new(middleware));
        self
    }
    pub fn with_tls(mut self, settings: TlsSettings) -> Self {
        self.tls = Some(settings);
        self
    }
    pub fn metrics(&self) -> Arc<Metrics> {
        self.metrics.clone()
    }

    /// Stops accepting, drains active requests/tunnels up to shutdown_grace, then
    /// cancels remaining I/O. Idle HTTP keep-alive connections close immediately.
    pub async fn serve(
        &self,
        listener: TcpListener,
        shutdown: impl Future<Output = ()>,
    ) -> io::Result<()> {
        self.limits.validate()?;
        let state = Arc::new(State {
            policy: self.policy.clone(),
            smokescreen_denials: self.smokescreen_denials,
            limits: self.limits.clone(),
            resolver: self.resolver.clone(),
            middleware: self.middleware.clone().into(),
            metrics: self.metrics.clone(),
            tasks: TaskTracker::new(),
            cancel: CancellationToken::new(),
            drain: CancellationToken::new(),
            next_request: AtomicU64::new(1),
        });
        let permits = Arc::new(Semaphore::new(self.limits.max_connections));
        tokio::pin!(shutdown);
        let result = loop {
            let accepted = tokio::select! {
                biased;
                _ = &mut shutdown => break Ok(()),
                accepted = listener.accept() => accepted,
            };
            let (stream, peer) = match accepted {
                Ok(value) => value,
                Err(err) => break Err(err),
            };
            let Ok(permit) = permits.clone().try_acquire_owned() else {
                state
                    .metrics
                    .rejected_connections
                    .fetch_add(1, Ordering::Relaxed);
                continue;
            };
            if let Err(err) = stream.set_nodelay(true) {
                tracing::debug!(%peer, %err, "socket setup failed");
                continue;
            }
            state.metrics.connections.fetch_add(1, Ordering::Relaxed);
            let lease = Arc::new(Lease {
                _permit: permit,
                metrics: state.metrics.clone(),
            });
            let connection_state = state.clone();
            let tls = self.tls.clone();
            state.tasks.spawn(async move {
                if let Some(tls) = tls {
                    let accepted = tokio::select! {
                        _ = connection_state.cancel.cancelled() => return,
                        _ = connection_state.drain.cancelled() => return,
                        accepted = timeout(connection_state.limits.tls_handshake_timeout, tokio_rustls::TlsAcceptor::from(tls.config).accept(stream)) => accepted,
                    };
                    let stream = match accepted {
                        Ok(Ok(stream)) => stream,
                        _ => { tracing::debug!(%peer, "TLS handshake rejected"); return; }
                    };
                    let Some(leaf) = stream.get_ref().1.peer_certificates().and_then(|certs| certs.first()) else { return; };
                    let identity = match tls.identity.identity(leaf.as_ref()) {
                        Ok(identity) => identity,
                        Err(err) => { tracing::debug!(%peer, %err, "certificate identity rejected"); return; }
                    };
                    serve_connection(stream, peer, Some(identity), lease, connection_state).await;
                } else { serve_connection(stream, peer, None, lease, connection_state).await; }
            });
        };
        drop(listener);
        state.drain.cancel();
        state.tasks.close();
        if timeout(self.limits.shutdown_grace, state.tasks.wait())
            .await
            .is_err()
        {
            state.cancel.cancel();
            state.tasks.wait().await;
        }
        result
    }
}

struct State<P> {
    policy: Arc<P>,
    smokescreen_denials: bool,
    limits: Limits,
    resolver: Arc<dyn Resolver>,
    middleware: Arc<[Arc<dyn Middleware>]>,
    metrics: Arc<Metrics>,
    tasks: TaskTracker,
    cancel: CancellationToken,
    drain: CancellationToken,
    next_request: AtomicU64,
}
struct Lease {
    _permit: OwnedSemaphorePermit,
    metrics: Arc<Metrics>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.metrics.connections.fetch_sub(1, Ordering::Relaxed);
    }
}
struct TunnelGuard(Arc<Metrics>);
impl Drop for TunnelGuard {
    fn drop(&mut self) {
        self.0.tunnels.fetch_sub(1, Ordering::Relaxed);
    }
}

async fn serve_connection<P: Policy, T: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    stream: T,
    peer: SocketAddr,
    identity: Option<Arc<str>>,
    lease: Arc<Lease>,
    state: Arc<State<P>>,
) {
    let service_state = state.clone();
    let service = hyper::service::service_fn(move |req| {
        let state = service_state.clone();
        let lease = lease.clone();
        let identity = identity.clone();
        async move { Ok::<_, Infallible>(state.handle(req, peer, identity, lease).await) }
    });
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(state.limits.header_read_timeout)
        .max_buf_size(32 * 1024);
    let connection = builder
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades();
    tokio::pin!(connection);
    tokio::select! {
        _ = state.cancel.cancelled() => {},
        _ = state.drain.cancelled() => {
            connection.as_mut().graceful_shutdown();
            tokio::select! {
                _ = state.cancel.cancelled() => {},
                _ = &mut connection => {},
            }
        },
        result = &mut connection => { if let Err(err) = result { tracing::debug!(%peer, %err, "client connection ended"); } }
    }
}
struct Tunnel {
    upgrade: OnUpgrade,
    stream: IdleIo<TcpStream>,
}
struct Forwarded {
    response: Response<Body>,
    tunnel: Option<Tunnel>,
}
impl<P: Policy> State<P> {
    async fn handle(
        self: Arc<Self>,
        req: Request<Incoming>,
        peer: SocketAddr,
        identity: Option<Arc<str>>,
        lease: Arc<Lease>,
    ) -> Response<Body> {
        self.metrics.requests.fetch_add(1, Ordering::Relaxed);
        let mut context = RequestContext {
            request_id: self.next_request.fetch_add(1, Ordering::Relaxed),
            peer,
            identity,
            extensions: http::Extensions::new(),
        };
        let snapshot = self.policy.snapshot();
        let policy: &dyn Policy = snapshot.as_deref().unwrap_or(self.policy.as_ref());
        let deadline = Instant::now() + self.limits.request_timeout;
        let result = timeout_at(deadline, async {
            let mut req =
                req.map(|body| body.map_err(|err| Box::new(err) as BoxError).boxed_unsync());
            for middleware in self.middleware.iter() {
                match middleware.on_request(&mut context, req).await {
                    RequestAction::Forward(next) => req = next,
                    RequestAction::Respond(response) => {
                        return Ok(Forwarded {
                            response,
                            tunnel: None,
                        });
                    }
                }
            }
            self.forward(req, &context, policy, deadline).await
        })
        .await
        .unwrap_or(Err(ProxyError::Timeout));
        let (mut res, tunnel) = match result {
            Ok(value) => {
                self.metrics.allowed.fetch_add(1, Ordering::Relaxed);
                (value.response, value.tunnel)
            }
            Err(err) => {
                if matches!(err, ProxyError::Denied) {
                    self.metrics.denied.fetch_add(1, Ordering::Relaxed);
                } else {
                    self.metrics.errors.fetch_add(1, Ordering::Relaxed);
                }
                tracing::debug!(request_id = context.request_id, %peer, %err, "proxy request failed");
                let status = err.status(self.smokescreen_denials);
                (
                    response(status, status.canonical_reason().unwrap_or("proxy error")),
                    None,
                )
            }
        };
        for middleware in self.middleware.iter() {
            res = match timeout_at(deadline, middleware.on_response(&mut context, res)).await {
                Ok(response) => response,
                Err(_) => {
                    self.metrics.errors.fetch_add(1, Ordering::Relaxed);
                    res = response(StatusCode::GATEWAY_TIMEOUT, "Gateway Timeout");
                    break;
                }
            };
        }
        if tunnel.is_some() && res.status().is_success() && res.status() != StatusCode::OK {
            self.metrics.errors.fetch_add(1, Ordering::Relaxed);
            res = response(
                StatusCode::BAD_GATEWAY,
                "CONNECT hook changed success status",
            );
        }
        strip_hop_headers(res.headers_mut());
        if let Some(Tunnel {
            upgrade,
            mut stream,
        }) = tunnel
            && res.status() == StatusCode::OK
        {
            // A successful CONNECT response has no body or framing headers.
            *res.body_mut() = crate::full_body(Bytes::new());
            res.headers_mut().remove("content-length");
            self.metrics.tunnels.fetch_add(1, Ordering::Relaxed);
            let guard = TunnelGuard(self.metrics.clone());
            let cancel = self.cancel.clone();
            self.tasks.spawn(async move {
                    let (_lease, _guard) = (lease, guard);
                    tokio::select! {
                        _ = cancel.cancelled() => {},
                        _ = timeout_at(deadline, async {
                            if let Ok(upgraded) = upgrade.await {
                                let mut client = TokioIo::new(upgraded);
                                if let Err(err) = tokio::io::copy_bidirectional(&mut client, &mut stream).await { tracing::debug!(%err, "tunnel ended"); }
                            }
                        }) => {},
                    }
                });
        }
        tracing::debug!(request_id = context.request_id, %peer, identity = context.identity.as_deref().unwrap_or(""), status = res.status().as_u16(), "proxy response");
        res
    }

    async fn dial(
        &self,
        host: &str,
        port: u16,
        policy: &dyn Policy,
    ) -> Result<IdleIo<TcpStream>, ProxyError> {
        timeout(self.limits.connect_timeout, async {
            let addresses = self.resolver.resolve(host, port).await?;
            if addresses.is_empty() {
                return Err(ProxyError::Upstream(io::Error::new(
                    io::ErrorKind::NotFound,
                    "no DNS answers",
                )));
            }
            if addresses.iter().any(|addr| !policy.allows_ip(addr.ip())) {
                return Err(ProxyError::Denied);
            }
            let mut last = None;
            for address in addresses {
                // Pin the IP and enforce the requested port even for custom resolvers.
                match TcpStream::connect(SocketAddr::new(address.ip(), port)).await {
                    Ok(stream) => {
                        stream.set_nodelay(true)?;
                        return Ok(IdleIo::new(
                            stream,
                            self.limits.idle_timeout,
                            self.metrics.clone(),
                        ));
                    }
                    Err(err) => last = Some(err),
                }
            }
            Err(ProxyError::Upstream(last.expect("non-empty DNS answers")))
        })
        .await
        .map_err(|_| ProxyError::Timeout)?
    }

    async fn forward(
        &self,
        mut req: Request<Body>,
        context: &RequestContext,
        policy: &dyn Policy,
        deadline: Instant,
    ) -> Result<Forwarded, ProxyError> {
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
            None if connect => return Err(ProxyError::MissingConnectPort),
            None => 80,
        };
        if port == 0 {
            return Err(ProxyError::InvalidTarget);
        }
        let Decision {
            allowed,
            would_deny,
            reason,
            project,
        } = policy.authorize(context, host, port);
        tracing::info!(request_id = context.request_id, peer = %context.peer, identity = context.identity.as_deref().unwrap_or(""), %host, port, project = project.as_deref().unwrap_or(""), allowed, would_deny, reason, "egress policy decision");
        if !allowed {
            return Err(ProxyError::Denied);
        }
        if would_deny {
            self.metrics.reported.fetch_add(1, Ordering::Relaxed);
        }
        let stream = self.dial(host, port, policy).await?;
        if connect {
            let upgrade = hyper::upgrade::on(&mut req);
            return Ok(Forwarded {
                response: response(StatusCode::OK, ""),
                tunnel: Some(Tunnel { upgrade, stream }),
            });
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
        self.tasks.spawn(async move { tokio::select! { _ = cancel.cancelled() => {}, _ = timeout_at(deadline, connection) => {}, } });
        let res = sender.send_request(req).await?;
        Ok(Forwarded {
            response: res.map(|body| body.map_err(|err| Box::new(err) as BoxError).boxed_unsync()),
            tunnel: None,
        })
    }
}
use bytes::Bytes;

pub(crate) fn strip_hop_headers(headers: &mut HeaderMap) {
    // The common single-value case needs no temporary vector or token strings.
    if headers.get_all("connection").iter().nth(1).is_none() {
        if let Some(value) = headers.remove("connection") {
            remove_nominated(headers, &value);
        }
    } else {
        let values: Vec<_> = headers.get_all("connection").iter().cloned().collect();
        headers.remove("connection");
        for value in values {
            remove_nominated(headers, &value);
        }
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

fn remove_nominated(headers: &mut HeaderMap, connection: &HeaderValue) {
    if let Ok(value) = connection.to_str() {
        for name in value.split(',') {
            headers.remove(name.trim());
        }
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

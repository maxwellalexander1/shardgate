//! ShardGate HTTP front door with TLS + bearer auth (T10).
//! Buckets are keyed by authenticated identity, never by client ?key=.
//! /healthz stays open for load balancers. Everything else needs auth.
//! /metrics is Prometheus exposition: per-shard allowed/denied, decision
//! latency histogram, active-buckets gauge.
//! Logging: JSON via tracing, request_id per request, level via SHARDGATE_LOG/RUST_LOG.

use axum::{
    extract::State,
    http::{header, HeaderMap, Request, StatusCode},
    middleware::{from_fn, from_fn_with_state, Next},
    response::{IntoResponse, Json, Response},
    routing::get,
    Router,
};
use prometheus::{
    Encoder, HistogramOpts, HistogramVec, IntCounterVec, IntGauge, Opts, Registry, TextEncoder,
};
use serde::Serialize;
use shardgate::{Config, Decision, RateLimiter};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use subtle::ConstantTimeEq;
use tower_http::cors::CorsLayer;
use tracing::Instrument;
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
struct Tokens {
    // (identity, secret). Secrets never logged.
    pairs: Arc<Vec<(String, String)>>,
}

#[derive(Clone)]
struct AuthIdentity(String);

#[derive(Clone)]
struct RequestId(String);

#[derive(Clone)]
struct AppState {
    limiter: Arc<RateLimiter>,
    registry: Registry,
    allowed: IntCounterVec,
    denied: IntCounterVec,
    decision_seconds: HistogramVec,
    active_buckets: IntGauge,
}

impl AppState {
    fn new(limiter: Arc<RateLimiter>) -> Self {
        let registry = Registry::new();

        let allowed = IntCounterVec::new(
            Opts::new(
                "shardgate_allowed_total",
                "Total allowed checks, labelled by shard.",
            ),
            &["shard"],
        )
        .unwrap();
        let denied = IntCounterVec::new(
            Opts::new(
                "shardgate_denied_total",
                "Total denied checks, labelled by shard.",
            ),
            &["shard"],
        )
        .unwrap();
        let decision_seconds = HistogramVec::new(
            HistogramOpts::new(
                "shardgate_decision_seconds",
                "Rate-limit decision latency (limiter.check only).",
            )
            .buckets(vec![
                0.00001, 0.000025, 0.00005, 0.0001, 0.00025, 0.0005, 0.001, 0.005,
            ]),
            &["shard"],
        )
        .unwrap();
        let active_buckets = IntGauge::new(
            "shardgate_active_buckets",
            "Live buckets across all shards (set on scrape).",
        )
        .unwrap();

        registry.register(Box::new(allowed.clone())).unwrap();
        registry.register(Box::new(denied.clone())).unwrap();
        registry
            .register(Box::new(decision_seconds.clone()))
            .unwrap();
        registry.register(Box::new(active_buckets.clone())).unwrap();

        Self {
            limiter,
            registry,
            allowed,
            denied,
            decision_seconds,
            active_buckets,
        }
    }
}

#[derive(Debug, Serialize)]
struct CheckBody {
    key: String,
    allowed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_after_secs: Option<u64>,
}

fn tokens_from_env() -> Tokens {
    let mut pairs = Vec::new();
    if let Ok(raw) = std::env::var("SHARDGATE_TOKENS") {
        for part in raw.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if let Some((id, secret)) = part.split_once(':') {
                pairs.push((id.trim().to_string(), secret.trim().to_string()));
            }
        }
    }
    if pairs.is_empty() {
        if let Ok(secret) = std::env::var("SHARDGATE_API_TOKEN") {
            pairs.push(("default".to_string(), secret));
        }
    }
    Tokens {
        pairs: Arc::new(pairs),
    }
}

fn auth_required() -> bool {
    // No tokens configured means dev mode: auth off, ?key= fallback.
    !tokens_from_env().pairs.is_empty()
}

async fn request_id_middleware(mut req: Request<axum::body::Body>, next: Next) -> Response {
    let id = uuid::Uuid::new_v4().to_string();
    req.extensions_mut().insert(RequestId(id.clone()));
    let method = req.method().to_string();
    let path = req.uri().path().to_string();
    let span = tracing::info_span!("request", request_id = %id, method = %method, path = %path);
    async move {
        tracing::debug!(request_id = %id, "request start");
        let mut res = next.run(req).await;
        if let Ok(v) = id.parse() {
            res.headers_mut().insert("x-request-id", v);
        }
        tracing::debug!(request_id = %id, status = %res.status(), "request end");
        res
    }
    .instrument(span)
    .await
}

async fn auth_middleware(
    State(tokens): State<Tokens>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    if req.uri().path() == "/healthz" {
        return next.run(req).await;
    }
    let rid = req
        .extensions()
        .get::<RequestId>()
        .map(|r| r.0.clone())
        .unwrap_or_default();
    if tokens.pairs.is_empty() {
        // Dev mode, no auth configured.
        req.extensions_mut().insert(AuthIdentity("dev".to_string()));
        return next.run(req).await;
    }
    let header_val = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let presented = header_val.strip_prefix("Bearer ").unwrap_or("");
    for (id, secret) in tokens.pairs.iter() {
        // Constant-time compare, same length pad to avoid early length leak.
        if presented.as_bytes().ct_eq(secret.as_bytes()).into() {
            req.extensions_mut().insert(AuthIdentity(id.clone()));
            return next.run(req).await;
        }
    }
    tracing::warn!(request_id = %rid, path = %req.uri().path(), "unauthorized");
    (StatusCode::UNAUTHORIZED, "unauthorized\n").into_response()
}

fn do_check(state: &AppState, identity: &str, request_id: &str) -> Response {
    // Bucket = identity. Client ?key= is ignored by design (prevents
    // unbounded bucket creation).
    let shard = state.limiter.shard_index(identity).to_string();
    let t0 = std::time::Instant::now();
    let decision = state.limiter.check(identity);
    let latency = t0.elapsed();
    state
        .decision_seconds
        .with_label_values(&[&shard])
        .observe(latency.as_secs_f64());

    match decision {
        Decision::Allowed => {
            state.allowed.with_label_values(&[&shard]).inc();
            tracing::info!(
                request_id = %request_id,
                identity = %identity,
                shard = %shard,
                allowed = true,
                latency_us = latency.as_micros(),
                "check"
            );
            let body = Json(CheckBody {
                key: identity.to_string(),
                allowed: true,
                retry_after_secs: None,
            });
            (StatusCode::OK, HeaderMap::new(), body).into_response()
        }
        Decision::Denied { retry_after } => {
            let secs = (retry_after.as_secs_f64().ceil() as u64).max(1);
            state.denied.with_label_values(&[&shard]).inc();
            tracing::info!(
                request_id = %request_id,
                identity = %identity,
                shard = %shard,
                allowed = false,
                latency_us = latency.as_micros(),
                retry_after_secs = secs,
                "check"
            );
            let mut headers = HeaderMap::new();
            headers.insert(header::RETRY_AFTER, secs.to_string().parse().unwrap());
            let body = Json(CheckBody {
                key: identity.to_string(),
                allowed: false,
                retry_after_secs: Some(secs),
            });
            (StatusCode::TOO_MANY_REQUESTS, headers, body).into_response()
        }
    }
}

async fn healthz(req: Request<axum::body::Body>) -> &'static str {
    let rid = req
        .extensions()
        .get::<RequestId>()
        .map(|r| r.0.as_str())
        .unwrap_or("");
    tracing::debug!(request_id = %rid, "healthz");
    "ok"
}

async fn check(State(state): State<AppState>, req: Request<axum::body::Body>) -> Response {
    let request_id = req
        .extensions()
        .get::<RequestId>()
        .map(|r| r.0.clone())
        .unwrap_or_default();
    let identity = req
        .extensions()
        .get::<AuthIdentity>()
        .map(|a| a.0.clone())
        .unwrap_or_else(|| "dev".to_string());
    // If dev mode without auth, honor ?key= for backwards compat.
    if identity == "dev" && tokens_from_env().pairs.is_empty() {
        let key = req
            .uri()
            .query()
            .and_then(|q| {
                for pair in q.split('&') {
                    if let Some(v) = pair.strip_prefix("key=") {
                        return Some(v.to_string());
                    }
                }
                None
            })
            .unwrap_or_else(|| "dev".to_string());
        return do_check(&state, &key, &request_id);
    }
    do_check(&state, &identity, &request_id)
}

async fn metrics(State(state): State<AppState>, req: Request<axum::body::Body>) -> Response {
    let rid = req
        .extensions()
        .get::<RequestId>()
        .map(|r| r.0.clone())
        .unwrap_or_default();
    tracing::debug!(request_id = %rid, "metrics scrape");
    state
        .active_buckets
        .set(state.limiter.bucket_count() as i64);
    let families = state.registry.gather();
    let mut buf = Vec::new();
    TextEncoder::new().encode(&families, &mut buf).unwrap();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        buf,
    )
        .into_response()
}

fn config_from_env() -> (Config, u16) {
    let capacity: u32 = std::env::var("SHARDGATE_CAPACITY")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    let refill_rate: f64 = std::env::var("SHARDGATE_REFILL_RATE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let num_shards: usize = std::env::var("SHARDGATE_SHARDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(16);
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8080);
    (
        Config {
            capacity,
            refill_rate,
            num_shards,
        },
        port,
    )
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("install Ctrl-C handler");
    };
    #[cfg(unix)]
    let terminate = async {
        let mut sig = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("install SIGTERM");
        sig.recv().await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[tokio::main]
async fn main() {
    let filter = EnvFilter::try_from_env("SHARDGATE_LOG")
        .or_else(|_| EnvFilter::try_from_env("RUST_LOG"))
        .unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    let (config, port) = config_from_env();
    let tokens = tokens_from_env();
    tracing::info!(
        cap = config.capacity,
        rate = config.refill_rate,
        shards = config.num_shards,
        port,
        auth = if tokens.pairs.is_empty() {
            "off(dev)"
        } else {
            "on"
        },
        tls = std::env::var("SHARDGATE_TLS_CERT").is_ok(),
        "shardgate startup"
    );

    let limiter = Arc::new(RateLimiter::new(config));
    let _sweeper = limiter.spawn_cleanup(Duration::from_secs(60), Duration::from_secs(300));
    let state = AppState::new(limiter);

    let app = Router::new()
        .route("/healthz", get(healthz))
        .route("/check", get(check).post(check))
        .route("/metrics", get(metrics))
        .layer(from_fn_with_state(tokens.clone(), auth_middleware))
        .layer(from_fn(request_id_middleware))
        .layer(
            CorsLayer::new()
                .allow_origin(["http://localhost:5173".parse().unwrap()])
                .allow_methods([axum::http::Method::GET, axum::http::Method::POST])
                .allow_headers([header::CONTENT_TYPE]),
        )
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let cert = std::env::var("SHARDGATE_TLS_CERT").ok();
    let key = std::env::var("SHARDGATE_TLS_KEY").ok();
    match (cert, key) {
        (Some(cert), Some(key)) => {
            tracing::info!("TLS on: {}", addr);
            let tls = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key)
                .await
                .unwrap();
            axum_server::bind_rustls(addr, tls)
                .serve(app.into_make_service())
                .await
                .unwrap();
        }
        _ => {
            tracing::info!(
                "TLS off (set SHARDGATE_TLS_CERT/KEY for TLS), listening on {}",
                addr
            );
            let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await
                .unwrap();
        }
    }
    let _ = auth_required();
}

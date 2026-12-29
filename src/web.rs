//! Unprivileged HTTP/static front end. Privileged validation lives in the broker.
use crate::{
    Result,
    control::{
        ApiError,
        protocol::{self, Envelope, Reply, Request},
    },
};
use axum::{
    Router,
    body::Body,
    extract::{Request as HttpRequest, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::{path::PathBuf, sync::Arc, time::Duration};

#[derive(Clone)]
pub struct Config {
    pub origins: Vec<String>,
    pub socket: PathBuf,
    pub assets: PathBuf,
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        if self.origins.is_empty() {
            return Err("at least one allowed origin is required".into());
        }
        for origin in &self.origins {
            let uri: axum::http::Uri = origin.parse()?;
            if !matches!(uri.scheme_str(), Some("http" | "https"))
                || uri.authority().is_none()
                || uri.path_and_query().is_some_and(|p| p.as_str() != "/")
                || origin.ends_with('/')
                || origin.contains('@')
            {
                return Err("origins must be exact scheme://host[:port] values".into());
            }
        }
        Ok(())
    }
    fn allowed_host(&self, host: &str) -> bool {
        self.origins.iter().any(|o| {
            o.parse::<axum::http::Uri>()
                .ok()
                .and_then(|u| u.authority().map(|a| a.as_str().to_string()))
                .as_deref()
                == Some(host)
        })
    }
}
fn error(status: u16, code: &str, message: &str) -> Response {
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        axum::Json(json!({"code":code,"message":message,"retryable":status==503})),
    )
        .into_response()
}
async fn boundary(State(config): State<Arc<Config>>, req: HttpRequest, next: Next) -> Response {
    let headers = req.headers();
    let get = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    let mut response = if !config.allowed_host(get("host")) {
        error(403, "host_denied", "Host is not configured")
    } else if req.method() == axum::http::Method::OPTIONS {
        error(
            403,
            "origin_denied",
            "Cross-origin requests are not supported",
        )
    } else if req.method() == axum::http::Method::POST
        && (!config.origins.iter().any(|o| o == get("origin"))
            || get("x-ark-control") != "1"
            || matches!(get("sec-fetch-site"), "cross-site" | "same-site"))
    {
        error(
            403,
            "origin_denied",
            "Use the configured application origin",
        )
    } else if req.method() == axum::http::Method::POST
        && get("content-type").split(';').next() != Some("application/json")
    {
        error(415, "json_required", "Use application/json")
    } else {
        next.run(req).await
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        "x-content-type-options",
        header::HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert("content-security-policy",header::HeaderValue::from_static("default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"));
    response
}
fn call(config: &Config, request: Request) -> Result<Reply> {
    let mut stream = std::os::unix::net::UnixStream::connect(&config.socket)?;
    stream.set_read_timeout(Some(Duration::from_secs(35)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    protocol::write_frame(
        &mut stream,
        &Envelope {
            version: 1,
            request,
        },
        protocol::REQUEST_LIMIT,
    )?;
    protocol::read_frame(&mut stream, protocol::RESPONSE_LIMIT)
}
async fn api(State(config): State<Arc<Config>>, req: HttpRequest) -> Response {
    let method = req.method().clone();
    let path = req
        .uri()
        .path()
        .strip_prefix("/api/v1/")
        .unwrap_or("")
        .split('/')
        .collect::<Vec<_>>()
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    let get = method == axum::http::Method::GET;
    let request = match path
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["status"] if get => Ok(Request::Status),
        ["maps", map, "logs"] if get => Ok(Request::Logs {
            map: map.to_string(),
        }),
        ["maps", map, "snapshots"] if get => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Params {
                cursor: Option<String>,
                limit: Option<usize>,
            }
            match axum::extract::Query::<Params>::try_from_uri(req.uri()) {
                Ok(axum::extract::Query(params)) => Ok(Request::Snapshots {
                    map: map.to_string(),
                    cursor: params.cursor,
                    limit: params.limit.unwrap_or(50),
                }),
                Err(_) => Err(ApiError::bad("Invalid snapshot query")),
            }
        }
        ["operations", id] if get => Ok(Request::Operation { id: id.to_string() }),
        ["requests", id] if get => Ok(Request::Lookup { id: id.to_string() }),
        ["previews"] | ["operations"] if method == axum::http::Method::POST => {
            match axum::body::to_bytes(req.into_body(), protocol::REQUEST_LIMIT).await {
                Err(_) => return error(413, "body_limit", "Request body exceeds 16 KiB"),
                Ok(bytes) => {
                    if path[0] == "previews" {
                        #[derive(serde::Deserialize)]
                        #[serde(deny_unknown_fields)]
                        struct PreviewBody {
                            action: protocol::Action,
                        }
                        serde_json::from_slice::<PreviewBody>(&bytes)
                            .map(|b| Request::Preview { action: b.action })
                            .map_err(|_| ApiError::bad("Invalid preview request"))
                    } else {
                        serde_json::from_slice(&bytes)
                            .map(|submission| Request::Submit { submission })
                            .map_err(|_| ApiError::bad("Invalid operation request"))
                    }
                }
            }
        }
        _ => return error(404, "not_found", "Unknown API route"),
    };
    let request = match request {
        Ok(r) => r,
        Err(e) => return error(e.status, e.code, &e.message),
    };
    match tokio::task::spawn_blocking(move || call(&config, request)).await {
        Ok(Ok(reply)) => {
            let mut response = (
                StatusCode::from_u16(reply.status).unwrap_or(StatusCode::BAD_GATEWAY),
                axum::Json(reply.data.clone()),
            )
                .into_response();
            if reply.status == 202
                && let Some(id) = reply.data["id"].as_str()
                && let Ok(value) = format!("/api/v1/operations/{id}").parse()
            {
                response.headers_mut().insert(header::LOCATION, value);
            }
            response
        }
        _ => error(503, "broker_unavailable", "Control broker is unavailable"),
    }
}
async fn asset(State(config): State<Arc<Config>>, req: HttpRequest) -> Response {
    if req.method() != axum::http::Method::GET {
        return error(405, "method_denied", "Use GET");
    }
    let (file, mime) = match req.uri().path() {
        "/" => ("index.html", "text/html; charset=utf-8"),
        "/main.js" => ("main.js", "application/javascript"),
        "/bootstrap.js" => ("bootstrap.js", "application/javascript"),
        "/style.css" => ("style.css", "text/css"),
        _ => return error(404, "not_found", "Unknown asset"),
    };
    match tokio::fs::read(config.assets.join(file)).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, mime)], Body::from(bytes)).into_response(),
        Err(_) => error(503, "assets_unavailable", "Frontend assets are unavailable"),
    }
}
pub fn router(config: Config) -> Result<Router> {
    config.validate()?;
    let config = Arc::new(config);
    Ok(Router::new()
        .route("/api/v1/{*path}", axum::routing::any(api))
        .fallback(asset)
        .layer(middleware::from_fn_with_state(config.clone(), boundary))
        .with_state(config))
}
pub async fn serve() -> Result<()> {
    if nix::unistd::Uid::effective().is_root() {
        return Err("HTTP service must run as an unprivileged user".into());
    }
    let config = Config {
        origins: std::env::var("ARK_WEB_ORIGINS")?
            .split_whitespace()
            .map(str::to_string)
            .collect(),
        socket: std::env::var("ARK_CONTROL_SOCKET")
            .unwrap_or_else(|_| "/run/ark-control/control.sock".into())
            .into(),
        assets: std::env::var("ARK_WEB_ASSETS")?.into(),
    };
    let listener = tokio::net::TcpListener::bind(
        std::env::var("ARK_WEB_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".into()),
    )
    .await?;
    axum::serve(listener, router(config)?).await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_origins_and_ipv6_authorities() {
        let mut config = Config {
            origins: vec!["http://[::1]:8080".into()],
            socket: "/tmp/socket".into(),
            assets: "/tmp/assets".into(),
        };
        assert!(config.validate().is_ok());
        assert!(config.allowed_host("[::1]:8080"));
        assert!(!config.allowed_host("evil:8080"));
        config.origins = vec!["http://name:8080/extra".into()];
        assert!(config.validate().is_err());
    }
}

//! The local server behind both the app window and "Open in browser".
//! It listens on 127.0.0.1 only, reads only open files, and every address holds a secret token.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Path, Query, Request, State as Ctx};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use csv_lite_api::{Layout, Loaded, SavedLayout};
use serde_json::Value;
use tokio::sync::broadcast::error::RecvError;

use crate::files::OpenFile;
use crate::state::{State, View};
use crate::pages;

type Params = Query<HashMap<String, String>>;
type Failure = (StatusCode, String);

/// What the server asks of the desktop.
pub trait Desktop: Send + Sync + 'static {
    fn pick_files(&self);
    fn show_in_browser(&self, file: String);
    fn open_browser_page(&self);
    fn open_as_text(&self, path: &std::path::Path);
}

pub struct Server {
    pub state: Arc<State>,
    pub desktop: Box<dyn Desktop>,
    pub token: String,
    pub port: u16,
}

impl Server {
    pub fn url(&self, view: View) -> String {
        let view = match view {
            View::App => "app",
            View::Browser => "browser",
        };
        format!("http://127.0.0.1:{}/{}/{view}/", self.port, self.token)
    }

    fn file(&self, view: View, query: &HashMap<String, String>) -> Result<OpenFile, Failure> {
        query
            .get("id")
            .and_then(|id| self.state.lock().file(view, id))
            .ok_or_else(|| (StatusCode::NOT_FOUND, "This file is no longer open".into()))
    }
}

fn view_of(name: &str) -> Result<View, Failure> {
    View::parse(name).ok_or_else(not_found)
}

fn not_found() -> Failure {
    (StatusCode::NOT_FOUND, "Not found".into())
}

/// Checks the Host (stops other websites reaching the server through a renamed address) and the token.
async fn guard(Ctx(server): Ctx<Arc<Server>>, request: Request, next: Next) -> Response {
    let host = request.headers().get(header::HOST).and_then(|h| h.to_str().ok());
    let token = request.uri().path().split('/').nth(1);
    if host != Some(&format!("127.0.0.1:{}", server.port)) || token != Some(&server.token) {
        return not_found().into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    headers.insert(header::REFERRER_POLICY, header::HeaderValue::from_static("no-referrer"));
    response
}

async fn shell(Path((_, view)): Path<(String, String)>) -> Result<Html<String>, Failure> {
    Ok(Html(pages::shell(view_of(&view)?)))
}

/// The interface: the WebAssembly program and the loader generated with it.
async fn script() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], pages::SCRIPT)
}

async fn program() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/wasm")], pages::PROGRAM)
}

async fn viewer(
    Ctx(server): Ctx<Arc<Server>>,
    Path((_, view)): Path<(String, String)>,
    Query(query): Params,
) -> Result<Html<String>, Failure> {
    let view = view_of(&view)?;
    Ok(Html(pages::viewer(view, &server.file(view, &query)?)))
}

/// The rows of a file, with the saved layout.
async fn data(
    Ctx(server): Ctx<Arc<Server>>,
    Path((_, view)): Path<(String, String)>,
    Query(query): Params,
) -> Result<Response, Failure> {
    let file = server.file(view_of(&view)?, &query)?;
    let sheet = query.get("sheet").and_then(|s| s.parse().ok()).unwrap_or(0);
    let table = tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&file.path).map_err(|e| e.to_string())?;
        csv_lite_table::read(&file.name(), &bytes, sheet)
    })
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let inner = server.state.lock();
    let prefs = &inner.prefs.data;
    let body = Loaded {
        sheets: table.sheets,
        sheet: table.sheet,
        rows: table.rows,
        layout: SavedLayout { orders: prefs.orders.clone(), hidden: prefs.hidden.clone(), fit: prefs.fit },
    };
    drop(inner);
    Ok(Json(body).into_response())
}

async fn events(
    Ctx(server): Ctx<Arc<Server>>,
    Path((_, view)): Path<(String, String)>,
) -> Result<impl IntoResponse, Failure> {
    let view = view_of(&view)?;
    let receiver = server.state.subscribe(view);
    let first = server.state.tabs(view, None);
    let later = futures_util::stream::unfold(receiver, |mut receiver| async move {
        loop {
            match receiver.recv().await {
                Ok(message) => return Some((message, receiver)),
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return None,
            }
        }
    });
    let stream = futures_util::StreamExt::map(
        futures_util::StreamExt::chain(futures_util::stream::once(async { first }), later),
        |message| {
            Event::default().retry(Duration::from_secs(1)).json_data(message)
        },
    );
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

async fn layout(Ctx(server): Ctx<Arc<Server>>, Json(change): Json<Layout>) -> StatusCode {
    server.state.lock().prefs.set_layout(change);
    StatusCode::NO_CONTENT
}

async fn close(
    Ctx(server): Ctx<Arc<Server>>,
    Path((_, view)): Path<(String, String)>,
    Query(query): Params,
) -> Result<StatusCode, Failure> {
    let view = view_of(&view)?;
    server.state.close(view, &server.file(view, &query)?.id());
    Ok(StatusCode::NO_CONTENT)
}

async fn pick(Ctx(server): Ctx<Arc<Server>>) -> StatusCode {
    server.desktop.pick_files();
    StatusCode::NO_CONTENT
}

/// "Open in browser": add the file to the browser page, starting from the sent viewer state.
async fn to_browser(
    Ctx(server): Ctx<Arc<Server>>,
    Path((_, view)): Path<(String, String)>,
    Query(query): Params,
    Json(state): Json<Value>,
) -> Result<StatusCode, Failure> {
    let file = server.file(view_of(&view)?, &query)?;
    server.state.open(View::Browser, file.path.clone(), state);
    server.desktop.show_in_browser(file.name());
    Ok(StatusCode::NO_CONTENT)
}

async fn browser_page(Ctx(server): Ctx<Arc<Server>>) -> StatusCode {
    server.desktop.open_browser_page();
    StatusCode::NO_CONTENT
}

async fn as_text(
    Ctx(server): Ctx<Arc<Server>>,
    Path((_, view)): Path<(String, String)>,
    Query(query): Params,
) -> Result<StatusCode, Failure> {
    let file = server.file(view_of(&view)?, &query)?;
    if !file.excel() {
        server.desktop.open_as_text(&file.path);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn serve(server: Arc<Server>, listener: std::net::TcpListener) -> std::io::Result<()> {
    listener.set_nonblocking(true)?;
    let routes = Router::new()
        .route("/", get(shell))
        .route("/view", get(viewer))
        .route("/app.js", get(script))
        .route("/app_bg.wasm", get(program))
        .route("/data", get(data))
        .route("/events", get(events))
        .route("/layout", post(layout))
        .route("/close", post(close))
        .route("/pick", post(pick))
        .route("/browser", post(to_browser))
        .route("/page", post(browser_page))
        .route("/astext", post(as_text));
    let app = Router::new()
        .nest("/{token}/{view}", routes)
        .route("/{token}/{view}/", get(shell))
        .layer(DefaultBodyLimit::max(1_000_000))
        .layer(middleware::from_fn_with_state(server.clone(), guard))
        .with_state(server);
    axum::serve(tokio::net::TcpListener::from_std(listener)?, app).await
}

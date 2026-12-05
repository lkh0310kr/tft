//! The HTTP client for remote images: a plain `GET` with no cookies or
//! referrer, on a worker thread, never the UI thread.

#[cfg(not(target_arch = "wasm32"))]
use futures::future::BoxFuture;
#[cfg(not(target_arch = "wasm32"))]
use http_client::http::{HeaderValue, Request, Response};
#[cfg(not(target_arch = "wasm32"))]
use http_client::{AsyncBody, HttpClient, Url};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

/// What an image request accepts: Chromium's own list for `<img>`, which is
/// what Obsidian's requests carry.
#[cfg(not(target_arch = "wasm32"))]
const ACCEPT: &str = "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8";

/// The largest body read. A remote image bigger than this is a failed load,
/// drawn as its alt text, rather than an unbounded allocation.
#[cfg(not(target_arch = "wasm32"))]
const MAX_BODY: u64 = 64 * 1024 * 1024;

#[cfg(not(target_arch = "wasm32"))]
pub struct RemoteClient {
    agent: ureq::Agent,
    user_agent: HeaderValue,
}

#[cfg(not(target_arch = "wasm32"))]
impl RemoteClient {
    pub fn new() -> RemoteClient {
        let user_agent = format!("TFT/{}", env!("CARGO_PKG_VERSION"));
        let agent = ureq::Agent::config_builder()
            // A 404 is an answer with a status, not a transport error: the
            // loader reads the status and fails the image itself.
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent(user_agent.as_str())
            .build()
            .into();
        RemoteClient {
            agent,
            user_agent: HeaderValue::from_str(&user_agent).expect("an ASCII user agent"),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl HttpClient for RemoteClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        Some(&self.user_agent)
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let agent = self.agent.clone();
        let uri = req.uri().to_string();
        let method = req.method().clone();
        let (tx, rx) = futures::channel::oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("tft-remote-fetch".into())
            .spawn(move || {
                let _ = tx.send(fetch(&agent, &method, &uri));
            });
        Box::pin(async move {
            spawned?;
            rx.await?
        })
    }
}

/// One `GET` of an `http:` or `https:` URL; anything else is refused, so a
/// `file:` or `data:` destination can never reach the network layer here.
#[cfg(not(target_arch = "wasm32"))]
fn fetch(
    agent: &ureq::Agent,
    method: &http_client::http::Method,
    uri: &str,
) -> anyhow::Result<Response<AsyncBody>> {
    if method != http_client::http::Method::GET {
        anyhow::bail!("only GET is supported, not {method}");
    }
    if !is_remote(uri) {
        anyhow::bail!("not an http(s) URL: {uri}");
    }
    let response = agent.get(uri).header("Accept", ACCEPT).call()?;
    let status = response.status().as_u16();
    let body = response
        .into_body()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()?;
    Ok(Response::builder()
        .status(status)
        .body(AsyncBody::from(body))?)
}

pub use tft_reading::remote::is_remote;

//! Outgoing HTTPS, shared by everything that asks other servers.

use std::time::Duration;

use axum::{
    body::{Body, Bytes},
    http::{HeaderName, HeaderValue, Method, Request, StatusCode, Uri, header},
};
use http_body_util::{BodyExt, Full, Limited};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::{client::legacy, client::legacy::connect::HttpConnector, rt::TokioExecutor};
use serde_json::Value;

pub type Client = legacy::Client<HttpsConnector<HttpConnector>, Full<Bytes>>;

const CONNECT: Duration = Duration::from_secs(10);
const WHOLE: Duration = Duration::from_secs(20);
const MAX_JSON: usize = 16 << 20;

/// Only https; plain http for this machine. The error does not repeat the address.
pub fn address(url: &str) -> Result<Uri, String> {
    checked(url, false)
}

/// The address of a file that the source made for one answer: the same rules, but a query is
/// allowed, because storage links are signed in it. Never put into a log.
pub fn file_address(url: &str) -> Result<Uri, String> {
    checked(url, true)
}

fn checked(url: &str, query: bool) -> Result<Uri, String> {
    let url: Uri = url.trim().parse().map_err(|_| "the address is not valid")?;
    let local = matches!(url.host(), Some("127.0.0.1" | "localhost" | "[::1]"));
    let secure = url.scheme_str() == Some("https") || url.scheme_str() == Some("http") && local;
    if !secure
        || (!query && url.query().is_some())
        || url.authority().is_none_or(|a| a.as_str().contains('@'))
    {
        return Err("the address must be https://, without a query or a password".into());
    }
    Ok(url)
}

pub fn client(connect: Duration) -> Result<Client, String> {
    let mut tcp = HttpConnector::new();
    tcp.enforce_http(false);
    tcp.set_nodelay(true);
    tcp.set_connect_timeout(Some(connect));
    let connector = HttpsConnectorBuilder::new()
        .with_native_roots()
        .map_err(|_| "the system has no certificates (package ca-certificates)")?
        .https_or_http()
        .enable_http1()
        .wrap_connector(tcp);
    Ok(legacy::Client::builder(TokioExecutor::new()).build(connector))
}

pub async fn read(body: Body, max: usize) -> Option<Bytes> {
    Limited::new(body, max)
        .collect()
        .await
        .ok()
        .map(|b| b.to_bytes())
}

/// Small JSON questions to public services: the chain, the GRAM rate.
#[derive(Clone)]
pub struct Json {
    client: Client,
    key: Option<HeaderValue>,
}

impl Json {
    /// `key` goes out as `X-API-Key`.
    pub fn new(key: Option<&str>) -> Result<Self, String> {
        let key = key
            .map(|k| {
                let mut v = HeaderValue::from_str(k.trim())
                    .map_err(|_| "the key has characters a key cannot have")?;
                v.set_sensitive(true);
                Ok::<_, String>(v)
            })
            .transpose()?;
        Ok(Self {
            client: client(CONNECT)?,
            key,
        })
    }

    /// With a `body` it is a POST. The error is a few words of ours for the log.
    pub async fn ask(&self, url: &str, body: Option<&Value>) -> Result<Value, String> {
        let mut request = Request::builder()
            .method(if body.is_some() {
                Method::POST
            } else {
                Method::GET
            })
            .uri(url)
            .header(header::ACCEPT, "application/json")
            .header(header::USER_AGENT, "gateway");
        if body.is_some() {
            request = request.header(header::CONTENT_TYPE, "application/json");
        }
        if let Some(key) = &self.key {
            request = request.header(HeaderName::from_static("x-api-key"), key.clone());
        }
        let body = Full::from(body.map(Value::to_string).unwrap_or_default());
        let request = request.body(body).map_err(|_| "the address is not valid")?;
        let answer = async {
            let answer = self
                .client
                .request(request)
                .await
                .map_err(|_| "no connection")?;
            let status = answer.status();
            let bytes = read(Body::new(answer.into_body()), MAX_JSON)
                .await
                .ok_or("the answer broke off")?;
            if status != StatusCode::OK {
                return Err(format!("error {}", status.as_u16()));
            }
            serde_json::from_slice(&bytes).map_err(|_| "the answer is not JSON".to_string())
        };
        tokio::time::timeout(WHOLE, answer)
            .await
            .unwrap_or_else(|_| Err("no answer in time".into()))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_signed_file_link_may_carry_a_query_but_an_api_address_may_not() {
        let link = "https://files.example.com/a/b.png?sig=abc&t=1";
        assert!(super::address(link).is_err());
        assert!(super::file_address(link).is_ok());
        assert!(super::file_address("http://files.example.com/a.png?x=1").is_err());
        assert!(super::file_address("https://user@files.example.com/a.png?x=1").is_err());
    }
}

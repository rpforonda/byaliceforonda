//! A plain request/response pair, so the handlers run natively in tests and in the Worker.

#[derive(Debug, Clone, Default)]
pub struct ApiRequest {
    pub method: String,
    /// Path without the query, e.g. "/api/orders/status".
    pub path: String,
    /// Raw query string without "?".
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl ApiRequest {
    pub fn new(method: &str, path_and_query: &str) -> Self {
        let (path, query) = path_and_query
            .split_once('?')
            .unwrap_or((path_and_query, ""));
        ApiRequest {
            method: method.to_string(),
            path: path.to_string(),
            query: query.to_string(),
            ..Default::default()
        }
    }
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }
    pub fn json<T: serde::Serialize>(self, v: &T) -> Self {
        self.header("content-type", "application/json")
            .body(serde_json::to_vec(v).unwrap_or_default())
    }
    pub fn get_header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn query_param(&self, name: &str) -> Option<String> {
        self.query
            .split('&')
            .filter_map(|kv| kv.split_once('=').or(Some((kv, ""))))
            .find_map(|(k, v)| (percent_decode(k) == name).then(|| percent_decode(v)))
    }
}

#[derive(Debug, Clone)]
pub struct ApiResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl ApiResponse {
    pub fn get_header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn json_value(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or(serde_json::Value::Null)
    }
}

/// The Strict-Transport-Security value for every response the site sends over https, the same as
/// public/_headers sends with the static pages. No includeSubDomains: the zone's other names (such
/// as mail.catchupwithalice.com, the email sending domain) aren't checked to serve https. No
/// preload.
pub const HSTS: &str = "max-age=31536000";

/// Where a plain-http request is sent instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsRedirect {
    /// 301 for GET and HEAD; 308 for any other method, so the browser repeats the same method
    /// and body on https rather than turning it into a GET.
    pub status: u16,
    /// The same host, path and query (an empty one keeps its "?") on https, without the port.
    pub location: String,
}

/// The redirect for a request that came over plain http: the same address on https.
///
/// `None` when the request already came over https, so the redirect can never loop, and for a
/// loopback host (`wrangler dev` serves over http). `path` is the URL's path as sent
/// (percent-encoded) and `query` its query without the "?".
pub fn https_redirect(
    scheme: &str,
    host: &str,
    path: &str,
    query: Option<&str>,
    method: &str,
) -> Option<HttpsRedirect> {
    if !scheme.eq_ignore_ascii_case("http") || host.is_empty() || is_loopback(host) {
        return None;
    }
    let path = if path.starts_with('/') { path } else { "/" };
    let mut location = format!("https://{host}{path}");
    // An empty query keeps its "?", so the address stays exactly as sent.
    if let Some(q) = query {
        location.push('?');
        location.push_str(q);
    }
    // Methods are case-sensitive (RFC 9110): only "GET" and "HEAD" are GET and HEAD.
    let status = if method == "GET" || method == "HEAD" {
        301
    } else {
        308
    };
    Some(HttpsRedirect { status, location })
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
}

/// application/x-www-form-urlencoded decoding ('+' is a space); invalid escapes stay as typed.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16)
                {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query() {
        let r = ApiRequest::new(
            "GET",
            "/x?note=Hi+there%2C%20Sam%21&status=ready&bad=%zz&end=%4",
        );
        assert_eq!(r.query_param("note").as_deref(), Some("Hi there, Sam!"));
        assert_eq!(r.query_param("status").as_deref(), Some("ready"));
        assert_eq!(r.query_param("bad").as_deref(), Some("%zz"));
        assert_eq!(r.query_param("end").as_deref(), Some("%4"));
        assert_eq!(r.query_param("missing"), None);
    }
}

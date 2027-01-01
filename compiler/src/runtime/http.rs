use crate::runtime::network::{NetworkError, TcpServer};
use crate::runtime::security::Capability;
use crate::runtime::security::CapabilitySet;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpRequest {
    pub fn text_body(&self) -> Option<&str> {
        std::str::from_utf8(&self.body).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub reason: &'static str,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn text(status: u16, body: impl Into<String>) -> Self {
        let reason = reason_for_status(status);
        let body = body.into().into_bytes();
        let mut headers = BTreeMap::new();
        headers.insert(
            "Content-Type".to_string(),
            "text/plain; charset=utf-8".to_string(),
        );
        headers.insert("Content-Length".to_string(), body.len().to_string());
        headers.insert("Connection".to_string(), "close".to_string());
        Self {
            status,
            reason,
            headers,
            body,
        }
    }

    pub fn json(status: u16, body: impl AsRef<str>) -> Self {
        let reason = reason_for_status(status);
        let body = body.as_ref().as_bytes().to_vec();
        let mut headers = BTreeMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        headers.insert("Content-Length".to_string(), body.len().to_string());
        headers.insert("Connection".to_string(), "close".to_string());
        Self {
            status,
            reason,
            headers,
            body,
        }
    }

    pub fn not_found() -> Self {
        Self::text(404, "Not Found")
    }

    pub fn method_not_allowed() -> Self {
        let mut response = Self::text(405, "Method Not Allowed");
        response
            .headers
            .insert("Allow".to_string(), "GET, POST, OPTIONS".to_string());
        response
    }

    fn serialize(&self) -> Vec<u8> {
        let mut response = format!("HTTP/1.1 {} {}\r\n", self.status, self.reason).into_bytes();
        for (name, value) in &self.headers {
            response.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
        }
        response.extend_from_slice(b"\r\n");
        response.extend_from_slice(&self.body);
        response
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpParseError {
    pub message: String,
}

pub fn parse_http_request(bytes: &[u8]) -> Result<HttpRequest, HttpParseError> {
    let head_end = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| HttpParseError {
            message: "missing HTTP header terminator".to_string(),
        })?;
    let head = std::str::from_utf8(&bytes[..head_end]).map_err(|error| HttpParseError {
        message: format!("HTTP headers are not valid UTF-8: {error}"),
    })?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().ok_or_else(|| HttpParseError {
        message: "missing HTTP request line".to_string(),
    })?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| HttpParseError {
            message: "missing HTTP method".to_string(),
        })?
        .to_uppercase();
    let target = parts.next().ok_or_else(|| HttpParseError {
        message: "missing HTTP target".to_string(),
    })?;
    let version = parts.next().ok_or_else(|| HttpParseError {
        message: "missing HTTP version".to_string(),
    })?;
    if version != "HTTP/1.1" {
        return Err(HttpParseError {
            message: format!("unsupported HTTP version '{version}'"),
        });
    }

    let mut headers = BTreeMap::new();
    for line in lines {
        let (name, value) = line.split_once(':').ok_or_else(|| HttpParseError {
            message: format!("malformed HTTP header '{line}'"),
        })?;
        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
    }

    let (path, query) = split_target(target);
    let body = if let Some(length) = headers.get("content-length") {
        let length = length.parse::<usize>().map_err(|error| HttpParseError {
            message: format!("invalid Content-Length: {error}"),
        })?;
        if bytes.len() < head_end + 4 + length {
            return Err(HttpParseError {
                message: "HTTP request body is incomplete".to_string(),
            });
        }
        bytes[head_end + 4..head_end + 4 + length].to_vec()
    } else {
        Vec::new()
    };

    Ok(HttpRequest {
        method,
        path,
        query,
        headers,
        body,
    })
}

fn split_target(target: &str) -> (String, BTreeMap<String, String>) {
    let mut parts = target.splitn(2, '?');
    let path = parts.next().unwrap_or("/").to_string();
    let mut query = BTreeMap::new();
    if let Some(raw_query) = parts.next() {
        for pair in raw_query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            query.insert(percent_decode(name), percent_decode(value));
        }
    }
    (path, query)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (
                (bytes[index + 1] as char).to_digit(16),
                (bytes[index + 2] as char).to_digit(16),
            ) {
                output.push(((high << 4) | low) as u8);
                index += 3;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn reason_for_status(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        405 => "Method Not Allowed",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Response",
    }
}

pub type RouteHandler = fn(&HttpRequest) -> HttpResponse;

pub struct HttpServer {
    tcp: TcpServer,
    routes: BTreeMap<String, RouteHandler>,
}

impl HttpServer {
    pub fn bind(capabilities: &CapabilitySet, address: &str) -> Result<Self, NetworkError> {
        Ok(Self {
            tcp: TcpServer::bind(capabilities, address)?,
            routes: BTreeMap::new(),
        })
    }

    pub fn route(&mut self, method: &str, path: &str, handler: RouteHandler) {
        self.routes
            .insert(format!("{} {}", method.to_ascii_uppercase(), path), handler);
    }

    pub fn local_address(&self) -> Result<std::net::SocketAddr, NetworkError> {
        self.tcp.local_address()
    }

    pub fn serve_once(&mut self) -> Result<(), HttpServerError> {
        let mut endpoint = self.tcp.accept().map_err(HttpServerError::Network)?;
        let bytes = endpoint
            .read_until(b"\r\n\r\n", 64 * 1024)
            .map_err(HttpServerError::Network)?;
        let response = match parse_http_request(&bytes) {
            Ok(request) => match_route(&self.routes, &request),
            Err(error) => {
                let mut response = HttpResponse::text(400, error.message);
                response
                    .headers
                    .insert("Connection".to_string(), "close".to_string());
                response
            }
        };
        endpoint
            .send(&response.serialize())
            .map_err(HttpServerError::Network)?;
        Ok(())
    }
}

#[derive(Debug)]
pub enum HttpServerError {
    Network(NetworkError),
    Io(std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpClientResponse {
    pub status: u16,
    pub reason: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpClientResponse {
    pub fn text(&self) -> Option<&str> {
        std::str::from_utf8(&self.body).ok()
    }
}

pub struct HttpClient;

impl HttpClient {
    pub fn get(
        capabilities: &CapabilitySet,
        address: &str,
        path: &str,
    ) -> Result<HttpClientResponse, NetworkError> {
        crate::runtime::security::require(capabilities, Capability::Network)
            .map_err(NetworkError::Permission)?;
        Self::request(address, "GET", path, None)
    }

    pub fn post(
        capabilities: &CapabilitySet,
        address: &str,
        path: &str,
        body: &[u8],
        content_type: &str,
    ) -> Result<HttpClientResponse, NetworkError> {
        crate::runtime::security::require(capabilities, Capability::Network)
            .map_err(NetworkError::Permission)?;
        let mut headers = BTreeMap::new();
        headers.insert("Content-Type".to_string(), content_type.to_string());
        headers.insert("Content-Length".to_string(), body.len().to_string());
        Self::request(address, "POST", path, Some((headers, body)))
    }

    fn request(
        address: &str,
        method: &str,
        path: &str,
        body: Option<(BTreeMap<String, String>, &[u8])>,
    ) -> Result<HttpClientResponse, NetworkError> {
        if address.starts_with("https://") {
            let url = format!("{}{}", address.trim_end_matches('/'), path);
            if method == "POST" {
                let (headers, body) = body.unwrap_or_default();
                let mut request = ureq::post(&url);
                for (name, value) in headers {
                    request = request.header(&name, &value);
                }
                let mut response = request
                    .send(std::str::from_utf8(body).unwrap_or(""))
                    .map_err(|error| {
                        NetworkError::Address(format!("HTTPS request failed: {error}"))
                    })?;
                let status: u16 = response.status().into();
                let reason = response
                    .status()
                    .canonical_reason()
                    .unwrap_or("")
                    .to_string();
                let mut headers = BTreeMap::new();
                for (name, value) in response.headers() {
                    headers.insert(
                        name.as_str().to_string(),
                        value.to_str().unwrap_or("").to_string(),
                    );
                }
                let mut body = Vec::new();
                response
                    .body_mut()
                    .as_reader()
                    .read_to_end(&mut body)
                    .map_err(NetworkError::Io)?;
                return Ok(HttpClientResponse {
                    status,
                    reason,
                    headers,
                    body,
                });
            } else {
                let mut response = ureq::get(&url).call().map_err(|error| {
                    NetworkError::Address(format!("HTTPS request failed: {error}"))
                })?;
                let status: u16 = response.status().into();
                let reason = response
                    .status()
                    .canonical_reason()
                    .unwrap_or("")
                    .to_string();
                let mut headers = BTreeMap::new();
                for (name, value) in response.headers() {
                    headers.insert(
                        name.as_str().to_string(),
                        value.to_str().unwrap_or("").to_string(),
                    );
                }
                let mut body = Vec::new();
                response
                    .body_mut()
                    .as_reader()
                    .read_to_end(&mut body)
                    .map_err(NetworkError::Io)?;
                return Ok(HttpClientResponse {
                    status,
                    reason,
                    headers,
                    body,
                });
            };
        }
        let address = address.strip_prefix("http://").unwrap_or(address);
        let mut stream = TcpStream::connect(address)?;
        let mut request =
            format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n");
        if let Some((headers, body)) = body {
            for (name, value) in headers {
                request.push_str(&format!("{name}: {value}\r\n"));
            }
            request.push_str("\r\n");
            request.push_str(std::str::from_utf8(body).unwrap_or(""));
        } else {
            request.push_str("\r\n");
        }
        stream.write_all(request.as_bytes())?;
        stream.flush()?;
        let mut response = Vec::new();
        stream.read_to_end(&mut response)?;
        parse_http_client_response(&response)
    }
}

fn parse_http_client_response(bytes: &[u8]) -> Result<HttpClientResponse, NetworkError> {
    let head_end = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| {
            NetworkError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "HTTP response missing header terminator",
            ))
        })?;
    let head = std::str::from_utf8(&bytes[..head_end]).map_err(|error| {
        NetworkError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("HTTP response headers are not UTF-8: {error}"),
        ))
    })?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let mut status_parts = status_line.split_whitespace();
    let _version = status_parts.next().unwrap_or("");
    let status = status_parts
        .next()
        .and_then(|status| status.parse::<u16>().ok())
        .ok_or_else(|| {
            NetworkError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "HTTP response has an invalid status line",
            ))
        })?;
    let reason = status_parts.collect::<Vec<_>>().join(" ");
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let body = bytes[head_end + 4..].to_vec();
    Ok(HttpClientResponse {
        status,
        reason,
        headers,
        body,
    })
}

fn match_route(routes: &BTreeMap<String, RouteHandler>, request: &HttpRequest) -> HttpResponse {
    let mut request = request.clone();
    let mut path_matched = false;
    for (route, handler) in routes {
        let Some((method, pattern)) = route.split_once(' ') else {
            continue;
        };
        if let Some(params) = match_route_pattern(pattern, &request.path) {
            path_matched = true;
            if method == request.method {
                request.query.extend(params);
                return handler(&request);
            }
        }
    }
    if path_matched {
        HttpResponse::method_not_allowed()
    } else {
        HttpResponse::not_found()
    }
}

fn match_route_pattern(pattern: &str, path: &str) -> Option<BTreeMap<String, String>> {
    let pattern_segments: Vec<_> = pattern.trim_matches('/').split('/').collect();
    let path_segments: Vec<_> = path.trim_matches('/').split('/').collect();
    if pattern_segments.len() != path_segments.len() {
        return None;
    }
    let mut params = BTreeMap::new();
    for (pattern_segment, path_segment) in pattern_segments.iter().zip(path_segments) {
        if let Some(name) = pattern_segment.strip_prefix(':') {
            if name.is_empty() || path_segment.is_empty() {
                return None;
            }
            params.insert(name.to_string(), percent_decode(path_segment));
        } else if *pattern_segment != path_segment {
            return None;
        }
    }
    Some(params)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::security::Capability;
    use std::io::{Read, Write};

    fn hello(_request: &HttpRequest) -> HttpResponse {
        HttpResponse::json(200, r#"{"message":"hello"}"#)
    }

    fn echo(request: &HttpRequest) -> HttpResponse {
        HttpResponse::text(200, request.text_body().unwrap_or(""))
    }

    #[test]
    fn parses_get_request_query_and_headers() {
        let request =
            parse_http_request(b"GET /hello?name=Vykro&empty= HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .unwrap();
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/hello");
        assert_eq!(request.query.get("name"), Some(&"Vykro".to_string()));
        assert_eq!(request.query.get("empty"), Some(&"".to_string()));
        assert_eq!(request.headers.get("host"), Some(&"localhost".to_string()));
    }

    #[test]
    fn parses_post_body() {
        let request =
            parse_http_request(b"POST /echo HTTP/1.1\r\nContent-Length: 5\r\n\r\nhello").unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.text_body(), Some("hello"));
    }

    #[test]
    fn rejects_malformed_requests() {
        assert!(parse_http_request(b"GET / HTTP/1.0\r\n\r\n").is_err());
        assert!(parse_http_request(b"GET /").is_err());
    }

    #[test]
    fn serves_real_loopback_http_request() {
        let capabilities = CapabilitySet::none().grant(Capability::Network);
        let mut server = HttpServer::bind(&capabilities, "127.0.0.1:0").unwrap();
        server.route("GET", "/hello", hello);
        server.route("POST", "/echo", echo);
        let address = server.local_address().unwrap();

        let task = std::thread::spawn(move || {
            server.serve_once().unwrap();
        });

        let mut stream = std::net::TcpStream::connect(address).unwrap();
        stream
            .write_all(b"GET /hello HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .unwrap();
        stream.flush().unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        task.join().unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains(r#"{"message":"hello"}"#));
    }

    #[test]
    fn returns_not_found_for_unknown_route() {
        let response = HttpResponse::not_found();
        assert_eq!(response.status, 404);
        assert_eq!(response.reason, "Not Found");
    }

    fn greeting(request: &HttpRequest) -> HttpResponse {
        let name = request
            .query
            .get("name")
            .map(String::as_str)
            .unwrap_or("world");
        HttpResponse::text(200, format!("hello {name}"))
    }

    #[test]
    fn matches_dynamic_route_parameters_and_405() {
        let routes = BTreeMap::from([("GET /users/:name".to_string(), greeting as RouteHandler)]);
        let mut request =
            parse_http_request(b"GET /users/Vykro HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let response = match_route(&routes, &request);
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"hello Vykro");

        request.method = "POST".to_string();
        assert_eq!(match_route(&routes, &request).status, 405);
    }

    #[test]
    fn http_client_performs_real_loopback_request() {
        let capabilities = CapabilitySet::none().grant(Capability::Network);
        let mut server = HttpServer::bind(&capabilities, "127.0.0.1:0").unwrap();
        server.route("GET", "/health", hello);
        let address = server.local_address().unwrap();
        let task = std::thread::spawn(move || server.serve_once().unwrap());
        let response = HttpClient::get(&capabilities, &address.to_string(), "/health").unwrap();
        task.join().unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.text(), Some(r#"{"message":"hello"}"#));
    }

    #[test]
    fn https_connection_reports_errors() {
        let capabilities = CapabilitySet::none().grant(Capability::Network);
        let result = HttpClient::get(&capabilities, "https://127.0.0.1:1", "/");
        assert!(result.is_err());
    }
}

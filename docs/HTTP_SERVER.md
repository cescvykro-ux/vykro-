# Vykro HTTP Server Status

## Implemented and tested

- HTTP/1.1 request parsing.
- GET, POST, and arbitrary method preservation.
- Query parameter parsing.
- Header parsing.
- Content-Length body parsing.
- Text and JSON responses.
- Exact route dispatch by method and path.
- Dynamic `:name` route parameters.
- Plain HTTP GET and POST client.
- HTTPS GET and POST client through ureq/rustls.
- 400, 404, and 405 responses.
- Capability-gated loopback TCP serving.
- Real loopback integration test.

## Not implemented

- Middleware.
- Persistent keep-alive connection pools.
- Chunked transfer encoding.
- Streaming request bodies.
- WebSockets.
- TLS is implemented for HTTPS client requests through ureq/rustls; HTTPS server TLS is not implemented.
- Authentication and authorization framework.
- Database integration.
- Production server hardening and concurrency pool.

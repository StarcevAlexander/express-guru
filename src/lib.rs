//! Express-style HTTP routing: pattern routes with parameters, mounted
//! sub-routers, middleware chains and request/response helpers over a
//! zero-dependency HTTP server.
//!
//! ```rust
//! use express_guru::{Request, Response, Router};
//!
//! let app = Router::new().get("/users/:id", |_request, _next| {
//!     Response::text(200, "user profile")
//! });
//! let mut request = Request::new("GET", "/users/42");
//! let response = app.dispatch(&mut request);
//! assert_eq!(response.status, 200);
//! assert_eq!(String::from_utf8_lossy(&response.body), "user profile");
//! ```

pub mod http;
pub mod router;
pub mod server;

pub use http::{Request, Response, status_text, url_decode, url_encode};
pub use router::{Handler, Next, Router};
pub use server::Server;

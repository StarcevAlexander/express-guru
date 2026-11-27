use crate::http::{Request, Response};
use std::collections::BTreeMap;

pub type Next = Box<dyn FnOnce(&mut Request) -> Response + Send>;
pub type Handler = Box<dyn Fn(&mut Request, Next) -> Response + Send + Sync>;

#[derive(Default)]
pub struct Router {
    routes: Vec<Route>,
    mounts: Vec<(String, Router)>,
    global: Vec<Handler>,
}

struct Route {
    method: String,
    segments: Vec<Segment>,
    handler: Handler,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    Literal(String),
    Param(String),
    Wildcard,
}

impl Router {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn route(
        mut self,
        method: impl Into<String>,
        pattern: impl Into<String>,
        handler: impl Fn(&mut Request, Next) -> Response + Send + Sync + 'static,
    ) -> Self {
        let method = method.into().to_uppercase();
        let pattern = pattern.into();
        let segments = parse_pattern(&pattern);
        self.routes.push(Route {
            method,
            segments,
            handler: Box::new(handler),
        });
        self
    }

    pub fn get(
        self,
        pattern: impl Into<String>,
        handler: impl Fn(&mut Request, Next) -> Response + Send + Sync + 'static,
    ) -> Self {
        self.route("GET", pattern, handler)
    }

    pub fn post(
        self,
        pattern: impl Into<String>,
        handler: impl Fn(&mut Request, Next) -> Response + Send + Sync + 'static,
    ) -> Self {
        self.route("POST", pattern, handler)
    }

    pub fn put(
        self,
        pattern: impl Into<String>,
        handler: impl Fn(&mut Request, Next) -> Response + Send + Sync + 'static,
    ) -> Self {
        self.route("PUT", pattern, handler)
    }

    pub fn delete(
        self,
        pattern: impl Into<String>,
        handler: impl Fn(&mut Request, Next) -> Response + Send + Sync + 'static,
    ) -> Self {
        self.route("DELETE", pattern, handler)
    }

    pub fn patch(
        self,
        pattern: impl Into<String>,
        handler: impl Fn(&mut Request, Next) -> Response + Send + Sync + 'static,
    ) -> Self {
        self.route("PATCH", pattern, handler)
    }

    pub fn use_middleware(
        mut self,
        middleware: impl Fn(&mut Request, Next) -> Response + Send + Sync + 'static,
    ) -> Self {
        self.global.push(Box::new(middleware));
        self
    }

    pub fn mount(mut self, prefix: impl Into<String>, nested: Router) -> Self {
        let prefix = prefix.into();
        self.mounts.push((normalize_prefix(&prefix), nested));
        self
    }

    pub fn dispatch(&self, request: &mut Request) -> Response {
        self.dispatch_in(request, false)
    }

    fn dispatch_in(&self, request: &mut Request, from_mount: bool) -> Response {
        let mut matched: Option<(usize, BTreeMap<String, String>)> = None;
        let mut method_exists = false;
        for (route_index, route) in self.routes.iter().enumerate() {
            if let Some(params) = match_segments(&route.segments, &request.path) {
                if route.method == request.method {
                    matched = Some((route_index, params));
                    break;
                }
                method_exists = true;
            }
        }

        if let Some((route_index, params)) = matched {
            request.params = params;
            let route = &self.routes[route_index];
            let handler: &Handler = &route.handler;
            let next: Next = Box::new(|_request: &mut Request| {
                Response::text(404, String::from("next() past the end of the chain"))
            });
            let response = (handler)(request, next);
            return apply_global(&self.global, request, response, from_mount);
        }

        for (prefix, nested) in &self.mounts {
            let Some(rest) = request.path.strip_prefix(prefix.as_str()) else {
                continue;
            };
            let rest = if rest.starts_with('/') {
                rest.to_string()
            } else if rest.is_empty() {
                String::from("/")
            } else {
                format!("/{rest}")
            };
            let original_path = request.path.clone();
            request.path = rest;
            let response = nested.dispatch_in(request, true);
            request.path = original_path;
            if response.status != 404 {
                let response = if from_mount {
                    response
                } else {
                    apply_global(&self.global, request, response, true)
                };
                return response;
            }
        }

        let mut response =
            Response::text(404, format!("Cannot {} {}", request.method, request.path));
        if method_exists {
            response.status = 405;
        }
        if from_mount {
            response
        } else {
            apply_global(&self.global, request, response, false)
        }
    }
}

fn apply_global(
    middlewares: &[Handler],
    request: &mut Request,
    mut response: Response,
    skip_all: bool,
) -> Response {
    if skip_all || middlewares.is_empty() {
        return response;
    }
    for middleware in middlewares.iter().rev() {
        let previous = response.clone();
        let next: Next = Box::new(move |_request: &mut Request| previous.clone());
        response = middleware(request, next);
    }
    response
}

fn normalize_prefix(prefix: &str) -> String {
    let trimmed = prefix.trim_end_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

fn parse_pattern(pattern: &str) -> Vec<Segment> {
    pattern
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            if segment == "*" {
                Segment::Wildcard
            } else if let Some(name) = segment.strip_prefix(':') {
                Segment::Param(name.to_string())
            } else {
                Segment::Literal(segment.to_string())
            }
        })
        .collect()
}

fn match_segments(pattern: &[Segment], path: &str) -> Option<BTreeMap<String, String>> {
    let path_segments: Vec<&str> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let mut params = BTreeMap::new();
    for (index, segment) in pattern.iter().enumerate() {
        match segment {
            Segment::Wildcard => {
                if index + 1 == pattern.len() {
                    return Some(params);
                }
                let rest = path_segments.get(index)?;
                params.insert(String::from("0"), (*rest).to_string());
            }
            Segment::Param(name) => {
                let value = path_segments.get(index)?;
                params.insert(name.clone(), (*value).to_string());
            }
            Segment::Literal(literal) => {
                if path_segments.get(index) != Some(&literal.as_str()) {
                    return None;
                }
            }
        }
    }
    if pattern.len() != path_segments.len() && !matches!(pattern.last(), Some(Segment::Wildcard)) {
        return None;
    }
    Some(params)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn next_stub() -> Next {
        Box::new(|_request| Response::text(404, "end"))
    }

    #[test]
    fn routes_match_methods_and_params() {
        let router = Router::new()
            .get("/users/:id", |_request, next| {
                let _ = next;
                Response::text(200, "user")
            })
            .post("/users/:id/posts", |_request, next| {
                let _ = next;
                Response::text(201, "post")
            });

        let mut request = Request::new("GET", "/users/42");
        let response = router.dispatch(&mut request);
        assert_eq!(response.status, 200);
        assert_eq!(request.param("id"), Some("42"));

        let mut request = Request::new("POST", "/users/7/posts");
        let response = router.dispatch(&mut request);
        assert_eq!(response.status, 201);

        let mut request = Request::new("GET", "/users/7/posts");
        let response = router.dispatch(&mut request);
        assert_eq!(response.status, 405);
    }

    #[test]
    fn unmatched_path_is_404() {
        let router = Router::new().get("/only", |_request, next| {
            let _ = next;
            Response::text(200, "only")
        });
        let mut request = Request::new("GET", "/other");
        let response = router.dispatch(&mut request);
        assert_eq!(response.status, 404);
        assert!(response.body_str().contains("Cannot GET /other"));
    }

    #[test]
    fn middleware_wraps_handler() {
        let router = Router::new()
            .use_middleware(|request, next| {
                let mut response = next(request);
                response
                    .headers
                    .insert(String::from("x-middleware"), String::from("ran"));
                response
            })
            .get("/thing", |_request, next| {
                let _ = next;
                Response::text(200, "thing")
            });
        let mut request = Request::new("GET", "/thing");
        let response = router.dispatch(&mut request);
        assert_eq!(response.header("x-middleware"), Some("ran"));
        assert_eq!(response.body_str(), "thing");
        let _ = next_stub();
    }

    #[test]
    fn middleware_short_circuits() {
        let router = Router::new()
            .use_middleware(|_request, _next| Response::text(401, "denied"))
            .get("/secret", |_request, next| {
                let _ = next;
                Response::text(200, "secret")
            });
        let mut request = Request::new("GET", "/secret");
        let response = router.dispatch(&mut request);
        assert_eq!(response.status, 401);
        assert_eq!(response.body_str(), "denied");
    }

    #[test]
    fn wildcard_matches_rest() {
        let router = Router::new().get("/files/*", |_request, next| {
            let _ = next;
            Response::text(200, "file")
        });
        let mut request = Request::new("GET", "/files/a/b/c.txt");
        let response = router.dispatch(&mut request);
        assert_eq!(response.status, 200);
    }

    #[test]
    fn mounted_router_keeps_prefix_stripped() {
        let mut api = Router::new();
        api = api.get("/ping", |_request, next| {
            let _ = next;
            Response::json(200, &json!({"pong": true}))
        });
        let router = Router::new().mount("/api", api);
        let mut request = Request::new("GET", "/api/ping");
        let response = router.dispatch(&mut request);
        assert_eq!(response.status, 200);
        assert_eq!(request.path, "/api/ping");
    }
}

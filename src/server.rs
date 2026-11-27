use crate::http::{Request, Response};
use crate::router::Router;
use std::io::{BufRead as _, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};

pub struct Server {
    listener: TcpListener,
}

#[derive(Debug)]
pub enum ServerError {
    Io(std::io::Error),
    MalformedRequestLine(String),
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServerError::Io(error) => write!(f, "io error: {error}"),
            ServerError::MalformedRequestLine(line) => {
                write!(f, "malformed request line: {line:?}")
            }
        }
    }
}

impl std::error::Error for ServerError {}

impl From<std::io::Error> for ServerError {
    fn from(error: std::io::Error) -> Self {
        ServerError::Io(error)
    }
}

pub struct Bound {
    pub port: u16,
}

impl Server {
    pub fn bind(port: u16) -> Result<(Self, Bound), ServerError> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let bound = Bound {
            port: listener.local_addr()?.port(),
        };
        Ok((Self { listener }, bound))
    }

    pub fn local_addr(&self) -> Result<std::net::SocketAddr, ServerError> {
        Ok(self.listener.local_addr()?)
    }

    pub fn serve_forever(&self, router: &Router) -> Result<(), ServerError> {
        for stream in self.listener.incoming() {
            let Ok(stream) = stream else {
                continue;
            };
            let _ = handle_connection(stream, router);
        }
        Ok(())
    }

    pub fn serve_one(&self, router: &Router) -> Result<Response, ServerError> {
        let (stream, _) = self.listener.accept()?;
        handle_connection(stream, router)
    }
}

pub fn handle_connection(mut stream: TcpStream, router: &Router) -> Result<Response, ServerError> {
    let request = match read_request(&mut stream) {
        Ok(Some(request)) => request,
        Ok(None) => return Ok(Response::new(400)),
        Err(error) => return Err(error),
    };
    let mut mutable_request = request;
    let response = router.dispatch(&mut mutable_request);
    write_response(&mut stream, &response)?;
    Ok(response)
}

fn read_request(stream: &mut TcpStream) -> Result<Option<Request>, ServerError> {
    let mut reader = std::io::BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(None);
    }
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target), Some(_version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(ServerError::MalformedRequestLine(request_line));
    };

    let mut headers = std::collections::BTreeMap::new();
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_lowercase();
            let value = value.trim().to_string();
            if name == "content-length" {
                content_length = value.parse().unwrap_or(0);
            }
            headers.insert(name, value);
        }
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }

    let mut request = crate::http::Request::new(method, target);
    request.headers = headers;
    request.body = body;
    Ok(Some(request))
}

fn write_response(stream: &mut TcpStream, response: &Response) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        response.status,
        response.status_text()
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if !response.headers.contains_key("content-length") {
        head.push_str(&format!("content-length: {}\r\n", response.body.len()));
    }
    if !response.headers.contains_key("connection") {
        head.push_str("connection: close\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(&response.body)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::Router;
    use serde_json::json;

    #[test]
    fn end_to_end_request_response() {
        let (server, bound) = Server::bind(0).unwrap();
        let router = Router::new()
            .get("/ping", |_request, next| {
                let _ = next;
                Response::json(200, &json!({"pong": true}))
            })
            .post("/echo", |request, next| {
                let _ = next;
                let body = request.body_json().unwrap_or(json!(null));
                Response::json(200, &body)
            });

        let handle = std::thread::spawn(move || {
            let _ = server.serve_one(&router);
        });

        let address = format!("127.0.0.1:{}", bound.port);
        let mut stream = TcpStream::connect(&address).unwrap();
        let request = format!("GET /ping HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("\"pong\":true"));

        handle.join().unwrap();
    }

    #[test]
    fn serves_post_body() {
        let (server, bound) = Server::bind(0).unwrap();
        let router = Router::new().post("/echo", |request, next| {
            let _ = next;
            let body = request.body_json().unwrap_or(json!(null));
            Response::json(200, &body)
        });

        let handle = std::thread::spawn(move || {
            let _ = server.serve_one(&router);
        });

        let address = format!("127.0.0.1:{}", bound.port);
        let mut stream = TcpStream::connect(&address).unwrap();
        let body = serde_json::to_string(&json!({"hello": "world"})).unwrap();
        let request = format!(
            "POST /echo HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.contains("\"hello\":\"world\""));

        handle.join().unwrap();
    }
}

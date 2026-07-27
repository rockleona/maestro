use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::header::{HOST, HeaderValue};
use hyper::{Request, Response, StatusCode, Uri};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use log::warn;
use tokio::time::timeout;

use crate::router::{ParsedRoute, find_route};
use crate::utils::{error_response, not_found_response, success_response};

pub async fn handle_proxy_request(
    mut req: Request<hyper::body::Incoming>,
    client: Arc<Client<HttpConnector, hyper::body::Incoming>>,
    client_addr: SocketAddr,
    routes: Arc<Vec<ParsedRoute>>,
) -> Result<Response<Full<Bytes>>, std::convert::Infallible> {
    let client_ip = client_addr.ip().to_string();
    let x_forwarded_for = match req.headers().get("X-Forwarded-For") {
        Some(existing) => format!("{}, {}", existing.to_str().unwrap_or(""), &client_ip),
        None => client_ip.clone(),
    };
    req.headers_mut().insert(
        "X-Forwarded-For",
        HeaderValue::from_str(&x_forwarded_for).unwrap(),
    );
    req.headers_mut()
        .insert("X-Real-IP", HeaderValue::from_str(&client_ip).unwrap());

    let request_path = req.uri().path().to_string();
    let route = match find_route(&routes, &request_path) {
        Some(route) => route.clone(),
        None => return Ok(not_found_response(&client_ip, &request_path)),
    };

    let path_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let new_uri = format!("{}://{}{}", route.scheme, route.authority, path_query)
        .parse::<Uri>()
        .unwrap();
    *req.uri_mut() = new_uri.clone();

    req.headers_mut()
        .insert(HOST, route.authority.parse().unwrap());

    let request_timeout = Duration::from_secs(5);

    match timeout(request_timeout, client.request(req)).await {
        Ok(Ok(resp)) => {
            let (_parts, body) = resp.into_parts();

            match body.collect().await {
                Ok(collected) => Ok(success_response(
                    StatusCode::OK,
                    &client_ip,
                    &new_uri.to_string(),
                    &String::from_utf8_lossy(&collected.to_bytes()),
                )),
                Err(_) => Ok(error_response(
                    StatusCode::BAD_GATEWAY,
                    "Failed to read response body",
                    &new_uri.to_string(),
                    &std::io::Error::other("Body read error"),
                )),
            }
        }

        Ok(Err(e)) => {
            warn!("Proxy request failed: {:?}", e);
            Ok(error_response(
                StatusCode::BAD_GATEWAY,
                "Unable to connect to backend server (502 Bad Gateway)",
                &route.authority,
                &std::io::Error::other("Connection error"),
            ))
        }

        Err(_) => Ok(error_response(
            StatusCode::GATEWAY_TIMEOUT,
            "Backend server response timed out (504 Gateway Timeout)",
            &new_uri.to_string(),
            &std::io::Error::new(std::io::ErrorKind::TimedOut, "Timeout error"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::Empty;
    use hyper::body::Incoming;
    use hyper::server::conn::http1;
    use hyper::service::service_fn;
    use hyper_util::rt::{TokioExecutor, TokioIo};
    use tokio::net::TcpListener;

    async fn spawn_echo_backend() -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let service = service_fn(|req: Request<Incoming>| async move {
                        let path = req.uri().path_and_query().map(|pq| pq.as_str()).unwrap_or("/");
                        Ok::<_, std::convert::Infallible>(Response::new(Full::new(Bytes::from(
                            path.to_string(),
                        ))))
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });

        (addr.to_string(), handle)
    }

    async fn send_request(target_addr: SocketAddr, routes: Vec<ParsedRoute>, path: &str) -> Response<Full<Bytes>> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = listener.local_addr().unwrap();
        let routes = Arc::new(routes);

        let accept_handle = tokio::spawn(async move {
            let (stream, client_addr) = listener.accept().await.unwrap();
            let client = Arc::new(Client::builder(TokioExecutor::new()).build_http::<Incoming>());
            let service = service_fn(move |req| {
                handle_proxy_request(req, Arc::clone(&client), client_addr, Arc::clone(&routes))
            });
            let _ = http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await;
        });

        let stream = tokio::net::TcpStream::connect(proxy_addr).await.unwrap();
        let (mut sender, conn) = hyper::client::conn::http1::handshake::<_, Empty<Bytes>>(TokioIo::new(stream))
            .await
            .unwrap();
        tokio::spawn(conn);

        let req = Request::builder()
            .uri(path)
            .body(Empty::<Bytes>::new())
            .unwrap();
        let resp = sender.send_request(req).await.unwrap();
        let (parts, body) = resp.into_parts();
        let body_bytes = body.collect().await.unwrap().to_bytes();
        accept_handle.abort();
        let _ = target_addr; // kept for signature symmetry across tests

        Response::from_parts(parts, Full::new(body_bytes))
    }

    #[tokio::test]
    async fn matched_route_reaches_correct_backend_with_forwarded_path() {
        let (backend_addr, _backend) = spawn_echo_backend().await;
        let routes = vec![ParsedRoute {
            path: "/api".to_string(),
            scheme: "http".to_string(),
            authority: backend_addr.clone(),
        }];

        let resp = send_request(
            backend_addr.parse().unwrap(),
            routes,
            "/api/widgets?x=1",
        )
        .await;

        assert_eq!(resp.status(), StatusCode::OK);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&body[..], b"/api/widgets?x=1");
    }

    #[tokio::test]
    async fn unmatched_path_returns_404() {
        let routes = vec![ParsedRoute {
            path: "/api".to_string(),
            scheme: "http".to_string(),
            authority: "127.0.0.1:1".to_string(),
        }];

        let resp = send_request("127.0.0.1:1".parse().unwrap(), routes, "/nope").await;

        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn closed_backend_port_returns_502() {
        // Bind then immediately drop, guaranteeing the port is closed but not
        // in use by anything else for the duration of the test.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dead_addr = listener.local_addr().unwrap();
        drop(listener);

        let routes = vec![ParsedRoute {
            path: "/".to_string(),
            scheme: "http".to_string(),
            authority: dead_addr.to_string(),
        }];

        let resp = send_request(dead_addr, routes, "/anything").await;

        assert_eq!(resp.status(), StatusCode::BAD_GATEWAY);
    }
}

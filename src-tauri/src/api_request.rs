//! Sends the API Tester's requests. From the page itself, a server that doesn't allow
//! requests from other websites (CORS) couldn't be reached.

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_LENGTH};
use reqwest::redirect::Policy;
use reqwest::{Method, Url};
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::time::{Duration, Instant};

const USER_AGENT: &str = concat!("DevToolkit/", env!("CARGO_PKG_VERSION"));

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiRequest {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    follow_redirects: bool,
    timeout_ms: u64,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ApiResponse {
    status: u16,
    status_text: String,
    /// A list, as there can be several with the same name, like Set-Cookie.
    headers: Vec<(String, String)>,
    body: String,
    time: u64,
    size: usize,
}

#[tauri::command]
pub async fn send_api_request(request: ApiRequest) -> Result<ApiResponse, String> {
    let url = Url::parse(&request.url).map_err(|_| format!("{} isn't a valid address.", request.url))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("Only http and https addresses work here, not {}.", url.scheme()));
    }
    let method = Method::from_bytes(request.method.as_bytes()).map_err(|_| format!("{} isn't a valid method.", request.method))?;
    let headers = header_map(&request.headers)?;
    let server = match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (host, _) => host.unwrap_or_default().to_string(),
    };
    let explain = |e: reqwest::Error| explain(e, &server, request.timeout_ms);

    let mut client = reqwest::Client::builder()
        // Some servers turn down requests without one. A header of the request goes first.
        .user_agent(USER_AGENT)
        .timeout(Duration::from_millis(request.timeout_ms))
        .redirect(if request.follow_redirects { Policy::limited(20) } else { Policy::none() });
    if is_this_computer(&url) {
        // A proxy would look for the server on its own computer.
        client = client.no_proxy();
    }
    let client = client.build().map_err(explain)?;

    let start = Instant::now();
    let mut sending = client.request(method, url.clone()).headers(headers);
    if let Some(body) = request.body {
        sending = sending.body(body);
    }
    let response = sending.send().await.map_err(explain)?;
    let status = response.status();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| (name.to_string(), String::from_utf8_lossy(value.as_bytes()).into_owned()))
        .collect();
    let bytes = response.bytes().await.map_err(explain)?;

    Ok(ApiResponse {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or_default().to_string(),
        headers,
        body: String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).into_owned(),
        time: start.elapsed().as_millis() as u64,
        size: bytes.len(),
    })
}

fn header_map(headers: &[(String, String)]) -> Result<HeaderMap, String> {
    let mut map = HeaderMap::new();
    for (name, value) in headers {
        let key = HeaderName::from_bytes(name.trim().as_bytes()).map_err(|_| format!("\"{name}\" can't be the name of a header."))?;
        let value = HeaderValue::from_bytes(value.trim().as_bytes())
            .map_err(|_| format!("The value of the {name} header has a character in it that isn't allowed, such as a line break."))?;
        // The length of the body is filled in by itself. A wrong one, such as from a request
        // that was copied, would have the server wait for more.
        if key != CONTENT_LENGTH {
            map.append(key, value);
        }
    }
    Ok(map)
}

fn is_this_computer(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']);
    host == "localhost" || host.ends_with(".localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// What went wrong, in words that say what to do about it.
fn explain(error: reqwest::Error, server: &str, timeout_ms: u64) -> String {
    if error.is_timeout() {
        return format!("{server} didn't answer within {} seconds. The time limit is in Settings, under API Tester.", timeout_ms as f64 / 1000.0);
    }
    if error.is_redirect() {
        return "The server kept sending the request on to other addresses.".into();
    }
    let connecting = error.is_connect();
    // The first ones only say that sending it failed.
    let mut causes = Vec::new();
    let mut refused = false;
    let mut cause = error.source();
    while let Some(e) = cause {
        refused |= e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::ConnectionRefused);
        causes.push(e.to_string());
        cause = e.source();
    }
    let detail = causes.last().cloned().unwrap_or_else(|| error.to_string());
    if refused {
        format!("Nothing is answering at {server}. Is the server running?")
    } else if causes.iter().any(|c| c.contains("dns error")) {
        format!("Couldn't find {server}. Check the address and your internet connection.")
    } else if connecting {
        format!("Couldn't connect to {server}: {detail}")
    } else {
        format!("The request to {server} didn't work: {detail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    const ZIPPED: &[u8] = &[31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 171, 86, 170, 202, 44, 40, 72, 77, 81, 178, 42, 41, 42, 77, 173, 5, 0, 132, 40, 188, 8, 15, 0, 0, 0];

    /// Gives each request the next of these answers, and returns what it was sent.
    fn serve(answers: Vec<Vec<u8>>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut received = Vec::new();
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let n = stream.read(&mut buffer).unwrap();
                    request.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&request).to_lowercase();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head.split("content-length: ").nth(1).and_then(|l| l.lines().next()?.parse().ok()).unwrap_or(0);
                        if body.len() >= length {
                            break;
                        }
                    }
                }
                received.push(String::from_utf8(request).unwrap());
                stream.write_all(&answer).unwrap();
            }
            received
        });
        (address, server)
    }

    fn request(method: &str, url: String) -> ApiRequest {
        ApiRequest { method: method.into(), url, headers: vec![], body: None, follow_redirects: true, timeout_ms: 10_000 }
    }

    fn send(request: ApiRequest) -> Result<ApiResponse, String> {
        tauri::async_runtime::block_on(send_api_request(request))
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.into(), value.into())
    }

    #[test]
    fn the_whole_request_is_sent_and_the_whole_answer_comes_back() {
        // Without any of the headers that a web page would need to be allowed to read this.
        let answer = "HTTP/1.1 201 Created\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\nContent-Length: 4\r\nConnection: close\r\n\r\nh\u{e9}y";
        let (address, server) = serve(vec![answer.into()]);
        let sent = ApiRequest {
            headers: vec![pair("Authorization", "Bearer abc"), pair("Content-Length", "999"), pair("X-Twice", "1"), pair("X-Twice", "2")],
            body: Some("{\"n\":5}".into()),
            ..request("POST", format!("{address}/users?limit=5"))
        };
        let response = send(sent).unwrap();
        let received = server.join().unwrap().remove(0);
        assert!(received.starts_with("POST /users?limit=5 HTTP/1.1\r\n") && received.ends_with("\r\n\r\n{\"n\":5}"), "{received}");
        for line in ["authorization: Bearer abc", "content-length: 7", "x-twice: 1", "x-twice: 2", "user-agent: DevToolkit/"] {
            assert!(received.contains(line), "{line} is not in {received}");
        }
        assert!(!received.contains("999"));
        assert_eq!((response.status, response.status_text.as_str(), response.body.as_str(), response.size), (201, "Created", "h\u{e9}y", 4));
        let cookies: Vec<_> = response.headers.iter().filter(|(name, _)| name == "set-cookie").map(|(_, value)| value.as_str()).collect();
        assert_eq!(cookies, ["a=1", "b=2"]);
    }

    #[test]
    fn redirects_are_only_followed_when_asked_to() {
        let moved = || b"HTTP/1.1 302 Found\r\nLocation: /new\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
        let done = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_vec();
        let (address, server) = serve(vec![moved(), done]);
        assert_eq!(send(request("GET", address)).unwrap().body, "ok");
        assert!(server.join().unwrap()[1].starts_with("GET /new "));

        let (address, _server) = serve(vec![moved()]);
        let response = send(ApiRequest { follow_redirects: false, ..request("GET", address) }).unwrap();
        assert_eq!(response.status, 302);
        assert!(response.headers.contains(&pair("location", "/new")));
    }

    #[test]
    fn a_compressed_answer_is_unpacked() {
        let mut answer = format!("HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", ZIPPED.len()).into_bytes();
        answer.extend_from_slice(ZIPPED);
        let (address, _server) = serve(vec![answer]);
        assert_eq!(send(request("GET", address)).unwrap().body, "{\"zipped\":true}");
    }

    #[test]
    fn problems_are_explained() {
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert_eq!(send(request("GET", format!("http://{closed}"))).unwrap_err(), format!("Nothing is answering at {closed}. Is the server running?"));

        // Takes the connection, but never answers.
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let slow = ApiRequest { timeout_ms: 300, ..request("GET", format!("http://{}", silent.local_addr().unwrap())) };
        assert!(send(slow).unwrap_err().contains("didn't answer within 0.3 seconds"));

        assert!(send(request("GET", "nonsense".into())).unwrap_err().contains("isn't a valid address"));
        assert!(send(request("GET", "file:///C:/Windows/win.ini".into())).unwrap_err().contains("Only http and https"));
        let bad = ApiRequest { headers: vec![pair("My Header", "x")], ..request("GET", "http://localhost".into()) };
        assert!(send(bad).unwrap_err().contains("can't be the name of a header"));
    }

    #[test]
    fn this_computer_is_recognized() {
        let check = |url: &str| is_this_computer(&Url::parse(url).unwrap());
        assert!(check("http://localhost:3000") && check("http://127.0.0.1") && check("http://[::1]:80") && check("http://app.localhost"));
        assert!(!check("https://example.com") && !check("http://192.168.1.5") && !check("http://localhost.example.com"));
    }

    /// Needs the internet: cargo test --lib over_the_internet -- --ignored --nocapture
    #[test]
    #[ignore]
    fn over_the_internet() {
        let response = send(request("GET", "https://example.com".into())).unwrap();
        println!("{} {} {} bytes in {} ms", response.status, response.status_text, response.size, response.time);
        assert!(response.body.contains("Example Domain"));
        println!("{}", send(request("GET", "https://no-such-server.invalid".into())).unwrap_err());
    }
}

//! What a new connection to the server turns out to be, decided by its first words.
//!
//! The game speaks its own framed messages and starts with a length, which is never as big
//! as the letters `GET `. A browser starts with an HTTP request: asking for the game's
//! files (served from the server's `web` folder, so the browser version can be played from
//! the server itself) or asking to switch to a WebSocket, which then carries the same
//! messages as the game's TCP connection does. Both kinds of player share one port.

use crate::conn::Conn;
use crate::crypto;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// How long a new connection has to say something, so idle ones cannot pile up.
const PATIENCE: Duration = Duration::from_secs(5);
const MAX_REQUEST: usize = 16 * 1024;

/// Works out what `stream` is. A game or WebSocket player gives a `Conn`; a browser that
/// only wanted a file gets it and nothing comes back.
pub fn accept(stream: TcpStream, web: &Path, server_name: &str) -> Option<Conn> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(PATIENCE));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let started = Instant::now();
    let mut first = [0u8; 4];
    loop {
        match stream.peek(&mut first) {
            Ok(4) => break,
            Ok(0) | Err(_) => return None,
            Ok(_) => {
                if started.elapsed() > PATIENCE {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    if &first != b"GET " {
        return Conn::new(stream).ok();
    }
    let request = read_request(&stream)?;
    let mut stream = stream;
    let lines: Vec<&str> = request.split("\r\n").collect();
    let path = lines.first()?.split(' ').nth(1).unwrap_or("/").to_string();
    let header = |name: &str| lines.iter().skip(1).find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
    let upgrade = header("upgrade").is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    if upgrade {
        let Some(key) = header("sec-websocket-key") else {
            let _ = respond(&mut stream, "400 Bad Request", "text/plain", b"missing Sec-WebSocket-Key");
            return None;
        };
        let accept = crypto::base64(&crypto::sha1(format!("{key}{GUID}").as_bytes()));
        let reply = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
        stream.write_all(reply.as_bytes()).ok()?;
        stream.flush().ok()?;
        return Conn::new_websocket(stream).ok();
    }
    let _ = serve_file(&mut stream, web, &path, server_name);
    None
}

/// The request line and headers, up to the blank line.
fn read_request(mut stream: &TcpStream) -> Option<String> {
    let mut data = vec![];
    let mut buf = [0u8; 1024];
    while !data.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 || data.len() + n > MAX_REQUEST {
            return None;
        }
        data.extend(&buf[..n]);
    }
    String::from_utf8(data).ok()
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "css" => "text/css; charset=utf-8",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Tells the game that its page came from a server, not an ordinary website: it then
/// offers only that server (see `web/net.js`).
const SERVER_MARK: &str = "<meta name=\"jurtgame-server\">";

fn mark_page(page: Vec<u8>) -> Vec<u8> {
    match String::from_utf8(page) {
        Ok(text) => match text.find("<head>") {
            Some(at) => format!("{}{SERVER_MARK}{}", &text[..at + 6], &text[at + 6..]),
            None => format!("{SERVER_MARK}{text}"),
        }
        .into_bytes(),
        Err(e) => e.into_bytes(),
    }
}

/// A file of the web game. Only plain names inside the `web` folder are served.
fn serve_file(stream: &mut TcpStream, web: &Path, path: &str, server_name: &str) -> std::io::Result<()> {
    let path = path.split(['?', '#']).next().unwrap_or("/");
    let name = path.trim_start_matches('/');
    let name = if name.is_empty() { "index.html" } else { name };
    let plain = !name.contains("..") && !name.contains('\\') && !name.contains("//") && !name.contains('\0') && name.split('/').all(|p| !p.starts_with('.'));
    if plain {
        if let Ok(mut bytes) = std::fs::read(web.join(name)) {
            if name == "index.html" {
                bytes = mark_page(bytes);
            }
            return respond(stream, "200 OK", content_type(name), &bytes);
        }
    }
    if name == "index.html" {
        let page = format!(
            "<!DOCTYPE html><meta charset=utf-8><title>{n}</title><body style=\"font:18px monospace;background:#1a0618;color:#ffb8e6;text-align:center;padding-top:20vh\"><h1>{n}</h1>\
             <p>This is a jurtgame server. Join it from the game with this computer's address.</p>\
             <p>The browser version is not set up here: put the web build in the server's <b>web</b> folder.</p>",
            n = server_name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
        );
        return respond(stream, "200 OK", "text/html; charset=utf-8", page.as_bytes());
    }
    respond(stream, "404 Not Found", "text/plain", b"not found")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn serve_once(web: std::path::PathBuf) -> (u16, std::thread::JoinHandle<Option<Conn>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        (port, std::thread::spawn(move || accept(l.accept().unwrap().0, &web, "Test <Server>")))
    }

    fn get(port: u16, request: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut out = vec![];
        s.read_to_end(&mut out).unwrap();
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn files_come_from_the_web_folder_only() {
        let dir = std::env::temp_dir().join(format!("jurtgame-web-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("web")).unwrap();
        std::fs::write(dir.join("web/index.html"), "<head></head><p>the game</p>").unwrap();
        std::fs::write(dir.join("web/game.wasm"), [0, 97, 115, 109]).unwrap();
        std::fs::write(dir.join("secret.txt"), "no").unwrap();
        let web = dir.join("web");
        for (request, status, has) in [
            // The page is marked as a server's own.
            ("GET / HTTP/1.1\r\nHost: x\r\n\r\n", "200 OK", "<head><meta name=\"jurtgame-server\"></head><p>the game</p>"),
            ("GET /game.wasm?v=3 HTTP/1.1\r\n\r\n", "200 OK", "application/wasm"),
            ("GET /nothing HTTP/1.1\r\n\r\n", "404", "not found"),
            ("GET /../secret.txt HTTP/1.1\r\n\r\n", "404", "not found"),
            ("GET /%2e%2e/secret.txt HTTP/1.1\r\n\r\n", "404", "not found"),
        ] {
            let (port, t) = serve_once(web.clone());
            let reply = get(port, request);
            assert!(reply.starts_with(&format!("HTTP/1.1 {status}")) && reply.contains(has), "{request}: {reply}");
            assert!(t.join().unwrap().is_none());
        }
        // With no web folder the front page says what the server is (and escapes its name).
        let (port, t) = serve_once(dir.join("none"));
        let reply = get(port, "GET / HTTP/1.1\r\n\r\n");
        assert!(reply.contains("Test &lt;Server&gt;") && reply.contains("web</b> folder"), "{reply}");
        t.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_browser_can_switch_to_a_websocket_and_talk() {
        let (port, t) = serve_once(std::env::temp_dir());
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /play HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n").unwrap();
        let mut head = vec![0u8; 1024];
        let mut n = 0;
        while !head[..n].windows(4).any(|w| w == b"\r\n\r\n") {
            n += s.read(&mut head[n..]).unwrap();
        }
        let head = String::from_utf8_lossy(&head[..n]).into_owned();
        assert!(head.starts_with("HTTP/1.1 101") && head.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "{head}");
        let mut conn = t.join().unwrap().expect("a connection");
        // A masked binary message from the browser arrives whole (also split in two, and long).
        let mask = [1u8, 2, 3, 4];
        let frame = |fin: bool, op: u8, data: &[u8]| {
            let mut f = vec![if fin { 0x80 } else { 0 } | op];
            match data.len() {
                n if n < 126 => f.push(0x80 | n as u8),
                n => {
                    f.push(0x80 | 126);
                    f.extend((n as u16).to_be_bytes());
                }
            }
            f.extend(mask);
            f.extend(data.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
            f
        };
        let long: Vec<u8> = (0..300u32).map(|i| i as u8).collect();
        s.write_all(&frame(true, 2, b"hello")).unwrap();
        s.write_all(&frame(false, 2, b"two ")).unwrap();
        s.write_all(&frame(true, 0, b"parts")).unwrap();
        s.write_all(&frame(true, 9, b"ping")).unwrap();
        s.write_all(&frame(true, 2, &long)).unwrap();
        let mut got = vec![];
        let end = Instant::now() + Duration::from_secs(5);
        while got.len() < 3 && Instant::now() < end {
            got.extend(conn.frames());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(got, vec![b"hello".to_vec(), b"two parts".to_vec(), long.clone()]);
        // Replies are unmasked binary frames; the ping was answered with a pong first.
        conn.send_raw(vec![7; 200]);
        let mut reply = vec![0u8; 6 + 4 + 200];
        s.read_exact(&mut reply).unwrap();
        assert_eq!(&reply[..6], &[0x8A, 4, b'p', b'i', b'n', b'g']);
        assert_eq!(&reply[6..10], &[0x82, 126, 0, 200]);
        assert!(reply[10..].iter().all(|b| *b == 7));
        // A close ends it, and is answered with a close.
        s.write_all(&frame(true, 8, &[])).unwrap();
        let mut bye = [0u8; 2];
        s.read_exact(&mut bye).unwrap();
        assert_eq!(bye, [0x88, 0]);
        let end = Instant::now() + Duration::from_secs(5);
        while conn.closed.is_none() && Instant::now() < end {
            conn.frames();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(conn.closed.is_some());
    }

    #[test]
    fn a_game_connection_is_still_a_game_connection() {
        let (port, t) = serve_once(std::env::temp_dir());
        let mut c = Conn::connect(&format!("127.0.0.1:{port}")).unwrap();
        c.send_raw(vec![1, 2, 3]);
        let mut theirs = t.join().unwrap().expect("a connection");
        theirs.send_raw(vec![9, 9]);
        let (mut a, mut b) = (vec![], vec![]);
        let end = Instant::now() + Duration::from_secs(5);
        while (a.is_empty() || b.is_empty()) && Instant::now() < end {
            a.extend(theirs.frames());
            b.extend(c.frames());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!((a, b), (vec![vec![1, 2, 3]], vec![vec![9, 9]]));
        // Dropping one end, after what it queued, ends the other.
        theirs.send_raw(vec![5]);
        drop(theirs);
        let end = Instant::now() + Duration::from_secs(5);
        let mut last = vec![];
        while c.closed.is_none() && Instant::now() < end {
            last.extend(c.frames());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(last, vec![vec![5]]);
        assert!(c.closed.is_some(), "the other end hung up");
    }
}

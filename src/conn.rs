//! A connection carrying whole messages (frames), in the three ways one is made:
//!
//! - a player's game (or a test) connecting over plain TCP: each frame is its length
//!   (u32, little endian) and its bytes;
//! - the server holding a web player's connection: a WebSocket, where each frame is one
//!   binary message (the handshake is done by `webserve` first);
//! - a game running in a browser, which hands the work to the page's own WebSocket
//!   (`web/net.js`).
//!
//! Each native connection has a thread reading and a thread writing, so neither the game
//! nor the server ever waits for the network.

use crate::net::{Down, Up, DEFAULT_PORT};

#[cfg(not(target_arch = "wasm32"))]
pub use native::Conn;
#[cfg(target_arch = "wasm32")]
pub use web::{server_page, Conn};

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
mod native {
    use super::*;
    use crate::net::MAX_FRAME;
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
    use std::sync::Arc;
    use std::time::Duration;

    /// What the writing thread is asked to send.
    enum Out {
        Frame(Vec<u8>),
        /// A WebSocket pong, answering the other end's ping.
        Pong(Vec<u8>),
        /// The other end asked to close: answer and finish.
        Close,
    }

    /// One end of a connection. Sending queues the message for the writing thread; received
    /// messages wait in `inbox` until taken.
    pub struct Conn {
        out: Sender<Out>,
        inbox: Receiver<Result<Vec<u8>, String>>,
        /// Bytes queued but not written yet.
        backlog: Arc<AtomicUsize>,
        stream: TcpStream,
        /// Why it ended, once it has.
        pub closed: Option<String>,
        /// Set by `abort` (tests hang up this way, as a crashed game would).
        #[cfg_attr(not(test), allow(dead_code))]
        done: Arc<AtomicBool>,
    }

    /// A WebSocket frame header for a server's binary message of `n` bytes (servers do not
    /// mask what they send).
    fn ws_header(opcode: u8, n: usize) -> Vec<u8> {
        let mut h = vec![0x80 | opcode];
        if n < 126 {
            h.push(n as u8);
        } else if n <= 0xFFFF {
            h.push(126);
            h.extend((n as u16).to_be_bytes());
        } else {
            h.push(127);
            h.extend((n as u64).to_be_bytes());
        }
        h
    }

    fn bad(why: &str) -> std::io::Error {
        std::io::Error::new(std::io::ErrorKind::InvalidData, why)
    }

    /// The next whole message from a web player. Pings are answered on the way; a close or
    /// anything that is not a binary message ends the connection.
    fn read_websocket(reader: &mut impl Read, pong: &Sender<Out>) -> std::io::Result<Vec<u8>> {
        let mut message = vec![];
        let mut started = false;
        loop {
            let mut h = [0u8; 2];
            reader.read_exact(&mut h)?;
            let (fin, opcode) = (h[0] & 0x80 != 0, h[0] & 15);
            if h[0] & 0x70 != 0 || h[1] & 0x80 == 0 {
                return Err(bad("not a WebSocket frame from a browser"));
            }
            let mut len = (h[1] & 0x7F) as u64;
            if len == 126 {
                let mut b = [0u8; 2];
                reader.read_exact(&mut b)?;
                len = u16::from_be_bytes(b) as u64;
            } else if len == 127 {
                let mut b = [0u8; 8];
                reader.read_exact(&mut b)?;
                len = u64::from_be_bytes(b);
            }
            if len > (MAX_FRAME - message.len().min(MAX_FRAME)) as u64 || (opcode >= 8 && len > 125) {
                return Err(bad("frame too big"));
            }
            let mut mask = [0u8; 4];
            reader.read_exact(&mut mask)?;
            let mut buf = vec![0u8; len as usize];
            reader.read_exact(&mut buf)?;
            for (i, b) in buf.iter_mut().enumerate() {
                *b ^= mask[i % 4];
            }
            match opcode {
                0 | 2 => {
                    if (opcode == 2) == started {
                        return Err(bad("broken message"));
                    }
                    started = true;
                    message.extend(buf);
                    if fin {
                        return Ok(message);
                    }
                }
                8 => {
                    let _ = pong.send(Out::Close);
                    return Err(std::io::ErrorKind::UnexpectedEof.into());
                }
                9 => {
                    let _ = pong.send(Out::Pong(buf));
                }
                10 => {}
                _ => return Err(bad("only binary messages are used")),
            }
        }
    }

    fn read_tcp(reader: &mut impl Read) -> std::io::Result<Vec<u8>> {
        let mut len = [0u8; 4];
        reader.read_exact(&mut len)?;
        let n = u32::from_le_bytes(len) as usize;
        if n == 0 || n > MAX_FRAME {
            return Err(bad("bad frame"));
        }
        let mut buf = vec![0u8; n];
        reader.read_exact(&mut buf)?;
        Ok(buf)
    }

    impl Conn {
        /// A player connected over TCP (or this end of it).
        pub fn new(stream: TcpStream) -> std::io::Result<Conn> {
            Conn::start(stream, false)
        }

        /// A web player's connection, once the WebSocket handshake is done.
        pub fn new_websocket(stream: TcpStream) -> std::io::Result<Conn> {
            Conn::start(stream, true)
        }

        fn start(stream: TcpStream, websocket: bool) -> std::io::Result<Conn> {
            let _ = stream.set_nodelay(true);
            stream.set_read_timeout(None)?;
            let (out, outbox) = channel::<Out>();
            let pong = out.clone();
            let (inbox_tx, inbox) = channel();
            let backlog = Arc::new(AtomicUsize::new(0));
            let done = Arc::new(AtomicBool::new(false));
            let mut writer = std::io::BufWriter::with_capacity(1 << 16, stream.try_clone()?);
            let (bl, d) = (backlog.clone(), done.clone());
            std::thread::Builder::new().name("net-write".into()).spawn(move || {
                while let Ok(item) = outbox.recv() {
                    let ok = match item {
                        Out::Close => break,
                        Out::Frame(frame) => {
                            let n = frame.len();
                            let head = if websocket { ws_header(2, n) } else { (n as u32).to_le_bytes().to_vec() };
                            let ok = writer.write_all(&head).and_then(|_| writer.write_all(&frame));
                            bl.fetch_sub(n, Ordering::Relaxed);
                            ok
                        }
                        Out::Pong(data) => writer.write_all(&ws_header(10, data.len())).and_then(|_| writer.write_all(&data)),
                    };
                    if ok.is_err() || d.load(Ordering::Relaxed) {
                        break;
                    }
                    // Sent off as soon as nothing else is waiting.
                    if bl.load(Ordering::Relaxed) == 0 && writer.flush().is_err() {
                        break;
                    }
                }
                // A WebSocket ends with a close message, so the browser sees an ordinary end.
                if websocket {
                    let _ = writer.write_all(&[0x88, 0]);
                }
                let _ = writer.flush();
                if let Ok(s) = writer.into_inner() {
                    let _ = s.shutdown(std::net::Shutdown::Both);
                }
            })?;
            let mut reader = std::io::BufReader::with_capacity(1 << 16, stream.try_clone()?);
            std::thread::Builder::new().name("net-read".into()).spawn(move || loop {
                let res = if websocket { read_websocket(&mut reader, &pong).and_then(|m| if m.is_empty() { Err(bad("bad frame")) } else { Ok(m) }) } else { read_tcp(&mut reader) };
                let failed = res.is_err();
                if inbox_tx
                    .send(res.map_err(|e| match e.kind() {
                        std::io::ErrorKind::UnexpectedEof => "the connection was closed".to_string(),
                        _ => e.to_string(),
                    }))
                    .is_err()
                    || failed
                {
                    break;
                }
            })?;
            Ok(Conn { out, inbox, backlog, stream, closed: None, done })
        }

        /// Connects to `address` ("host", "host:port" or "[ipv6]:port"), waiting up to five
        /// seconds for each address the name stands for.
        pub fn connect(address: &str) -> Result<Conn, String> {
            let address = address.trim();
            if address.is_empty() {
                return Err("no address".into());
            }
            let with_port = if address.parse::<std::net::SocketAddr>().is_ok() {
                address.to_string()
            } else if address.parse::<std::net::Ipv6Addr>().is_ok() {
                format!("[{address}]:{DEFAULT_PORT}")
            } else if address.contains(':') {
                address.to_string()
            } else {
                format!("{address}:{DEFAULT_PORT}")
            };
            let addrs: Vec<_> = with_port.to_socket_addrs().map_err(|e| format!("could not find {address}: {e}"))?.collect();
            let mut last = format!("could not find {address}");
            for a in addrs {
                match TcpStream::connect_timeout(&a, Duration::from_secs(5)) {
                    Ok(s) => return Conn::new(s).map_err(|e| e.to_string()),
                    Err(e) => last = e.to_string(),
                }
            }
            Err(last)
        }

        pub fn send_raw(&self, frame: Vec<u8>) {
            if self.closed.is_none() {
                self.backlog.fetch_add(frame.len(), Ordering::Relaxed);
                let _ = self.out.send(Out::Frame(frame));
            }
        }

        pub fn send(&self, m: &Up) {
            self.send_raw(m.encode());
        }

        pub fn send_down(&self, m: &Down) {
            self.send_raw(m.encode());
        }

        /// Bytes still waiting to be written.
        pub fn backlog(&self) -> usize {
            self.backlog.load(Ordering::Relaxed)
        }

        /// The frames that came in since the last call. A connection that ended sets `closed`.
        pub fn frames(&mut self) -> Vec<Vec<u8>> {
            let mut v = vec![];
            while self.closed.is_none() && v.len() < 4096 {
                match self.inbox.try_recv() {
                    Ok(Ok(f)) => v.push(f),
                    Ok(Err(e)) => self.closed = Some(e),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => self.closed = Some("the connection was closed".into()),
                }
            }
            v
        }

        /// The other end's address.
        pub fn peer(&self) -> Option<std::net::SocketAddr> {
            self.stream.peer_addr().ok()
        }

        /// Ends the connection once what is queued has been written.
        pub fn close(&mut self) {
            if self.closed.is_none() {
                self.closed = Some("closed".into());
            }
            // Dropping `out` (with the Conn) ends the writer after the queue; reading stops
            // when the other end hangs up.
        }

        /// Ends the connection now.
        #[cfg_attr(not(test), allow(dead_code))]
        pub fn abort(&mut self) {
            self.done.store(true, Ordering::Relaxed);
            let _ = self.stream.shutdown(std::net::Shutdown::Both);
            self.closed.get_or_insert_with(|| "closed".into());
        }
    }

    impl Drop for Conn {
        /// What was queued goes out, then the writer ends the connection. (The reading
        /// thread holds a way to queue too, so the queue closing is not enough.)
        fn drop(&mut self) {
            let _ = self.out.send(Out::Close);
        }
    }
}

/// In a browser the page's WebSocket does the work: see `web/net.js`.
#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
mod web {
    use super::*;

    #[link(wasm_import_module = "env")]
    extern "C" {
        fn jurt_ws_open(url: *const u8, len: usize);
        /// 0 connecting, 1 open, 2 over.
        fn jurt_ws_state() -> i32;
        fn jurt_ws_send(data: *const u8, len: usize);
        /// The size of the next message waiting, or -1.
        fn jurt_ws_next() -> i32;
        fn jurt_ws_take(out: *mut u8);
        fn jurt_ws_close();
        fn jurt_ws_error(out: *mut u8, cap: usize) -> usize;
        fn jurt_ws_server_page(out: *mut u8, cap: usize) -> usize;
        /// "http://host:port" of the page, to tell whether it is encrypted.
        fn jurt_ws_origin(out: *mut u8, cap: usize) -> usize;
    }

    fn text(f: unsafe extern "C" fn(*mut u8, usize) -> usize) -> String {
        let mut buf = vec![0u8; 512];
        let n = unsafe { f(buf.as_mut_ptr(), buf.len()) }.min(buf.len());
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }

    /// The server this page came from (`host` or `host:port`), when a jurtgame server served
    /// it. Such a page plays on that server and nothing else.
    pub fn server_page() -> Option<String> {
        Some(text(jurt_ws_server_page)).filter(|host| !host.is_empty())
    }

    pub struct Conn {
        pub closed: Option<String>,
    }

    impl Conn {
        /// Starts connecting; the page's WebSocket finishes in the background, and what is
        /// sent meanwhile waits for it. `address` is "host", "host:port" or a ws:// or
        /// wss:// address. On a page served over https the connection must be encrypted
        /// (wss), which the browser insists on.
        pub fn connect(address: &str) -> Result<Conn, String> {
            let address = address.trim();
            if address.is_empty() {
                return Err("no address".into());
            }
            let secure_page = text(jurt_ws_origin).starts_with("https://");
            let url = if address.starts_with("ws://") || address.starts_with("wss://") {
                address.to_string()
            } else if secure_page {
                format!("wss://{address}")
            } else if server_page().as_deref() == Some(address) {
                // The page's own server, whatever port that is.
                format!("ws://{address}")
            } else if address.contains(':') && !address.parse::<std::net::Ipv6Addr>().is_ok() {
                format!("ws://{address}")
            } else {
                format!("ws://{address}:{DEFAULT_PORT}")
            };
            unsafe { jurt_ws_open(url.as_ptr(), url.len()) };
            Ok(Conn { closed: None })
        }

        pub fn send_raw(&self, frame: Vec<u8>) {
            if self.closed.is_none() {
                unsafe { jurt_ws_send(frame.as_ptr(), frame.len()) };
            }
        }

        pub fn send(&self, m: &Up) {
            self.send_raw(m.encode());
        }

        pub fn send_down(&self, m: &Down) {
            self.send_raw(m.encode());
        }

        pub fn backlog(&self) -> usize {
            0
        }

        pub fn frames(&mut self) -> Vec<Vec<u8>> {
            let mut v = vec![];
            if self.closed.is_some() {
                return v;
            }
            unsafe {
                while v.len() < 4096 {
                    let n = jurt_ws_next();
                    if n < 0 {
                        break;
                    }
                    let mut buf = vec![0u8; n as usize];
                    jurt_ws_take(buf.as_mut_ptr());
                    v.push(buf);
                }
                // Messages that arrived before it ended are still delivered first.
                if jurt_ws_state() == 2 && jurt_ws_next() < 0 {
                    self.closed = Some(text(jurt_ws_error));
                }
            }
            v
        }

        pub fn close(&mut self) {
            if self.closed.is_none() {
                self.closed = Some("closed".into());
                unsafe { jurt_ws_close() };
            }
        }

        pub fn abort(&mut self) {
            self.close();
        }
    }

    impl Drop for Conn {
        fn drop(&mut self) {
            self.close();
        }
    }
}

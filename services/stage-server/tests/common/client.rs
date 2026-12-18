//! Test clients for the loopback API: a WebSocket client (tokio-tungstenite) and a raw
//! HTTP/1.1 GET client over `std::net` (so the tests control the `Host` header and can send
//! unnormalized paths).

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream as StdStream;
use std::time::Duration;

use cs_live::{Action, Command, CommandId, SessionId};
use cs_protocol::{
    ClientMessage, ClientView, Hello, LoadShow, LoopbackState, ServerMessage, Welcome, parse_server,
};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};
use uuid::Uuid;

pub const RECV_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Ws {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

/// Connects to `ws://127.0.0.1:<port>/ws` with optional extra headers.
pub async fn connect_with(port: u16, headers: &[(&str, &str)]) -> Result<Ws, tungstenite::Error> {
    let mut req = format!("ws://127.0.0.1:{port}/ws")
        .into_client_request()
        .expect("request");
    for (k, v) in headers {
        req.headers_mut().insert(
            tungstenite::http::HeaderName::from_bytes(k.as_bytes()).expect("name"),
            HeaderValue::from_str(v).expect("value"),
        );
    }
    let (ws, _) = connect_async_with_config(req, None, true).await?;
    Ok(Ws { ws })
}

pub async fn connect(port: u16) -> Ws {
    connect_with(port, &[]).await.expect("connect")
}

/// The HTTP status of a refused WebSocket handshake.
pub fn refused_status(e: &tungstenite::Error) -> Option<u16> {
    match e {
        tungstenite::Error::Http(res) => Some(res.status().as_u16()),
        _ => None,
    }
}

impl Ws {
    pub async fn send(&mut self, msg: &ClientMessage) {
        self.send_raw(&msg.to_json()).await;
    }

    pub async fn send_raw(&mut self, text: &str) {
        self.ws
            .send(Message::Text(text.into()))
            .await
            .expect("send");
    }

    /// The next server message (WS ping/pong frames skipped).
    pub async fn recv(&mut self) -> ServerMessage {
        loop {
            let frame = timeout(RECV_TIMEOUT, self.ws.next())
                .await
                .expect("a message within the timeout")
                .expect("connection open")
                .expect("frame");
            match frame {
                Message::Text(t) => return parse_server(t.as_str()).expect("server message"),
                Message::Ping(_) | Message::Pong(_) => {}
                other => panic!("unexpected frame {other:?}"),
            }
        }
    }

    /// `None` if nothing arrives within `ms`.
    pub async fn try_recv(&mut self, ms: u64) -> Option<ServerMessage> {
        timeout(Duration::from_millis(ms), self.recv()).await.ok()
    }

    pub async fn expect_silence(&mut self, ms: u64) {
        if let Some(m) = self.try_recv(ms).await {
            panic!("unexpected message: {m:?}");
        }
    }

    /// Whether the server closed the connection within the timeout.
    pub async fn closed_by_server(&mut self) -> bool {
        loop {
            match timeout(RECV_TIMEOUT, self.ws.next()).await {
                Err(_) => return false,
                Ok(None | Some(Err(_)) | Some(Ok(Message::Close(_)))) => return true,
                Ok(Some(Ok(_))) => {}
            }
        }
    }

    pub async fn hello(&mut self, view: ClientView) -> (Welcome, LoopbackState) {
        self.send(&ClientMessage::Hello(Hello {
            client_id: Uuid::now_v7(),
            protocol_versions: vec![1],
            view,
        }))
        .await;
        let welcome = match self.recv().await {
            ServerMessage::Welcome(w) => w,
            other => panic!("expected welcome, got {other:?}"),
        };
        (welcome, self.state().await)
    }

    pub async fn state(&mut self) -> LoopbackState {
        match self.recv().await {
            ServerMessage::State(s) => *s,
            other => panic!("expected state, got {other:?}"),
        }
    }

    pub async fn result(&mut self) -> cs_protocol::CommandResult {
        match self.recv().await {
            ServerMessage::Result(r) => r,
            other => panic!("expected result, got {other:?}"),
        }
    }

    pub async fn error(&mut self) -> cs_protocol::ErrorMessage {
        match self.recv().await {
            ServerMessage::Error(e) => e,
            other => panic!("expected error, got {other:?}"),
        }
    }

    /// Sends `load_show` and returns the `load_result`.
    pub async fn load_show(&mut self, show_id: cs_domain::id::ShowId) -> cs_protocol::LoadResult {
        let request_id = Uuid::now_v7();
        self.send(&ClientMessage::LoadShow(LoadShow {
            request_id,
            show_id,
        }))
        .await;
        match self.recv().await {
            ServerMessage::LoadResult(r) => {
                assert_eq!(r.request_id, request_id);
                r
            }
            other => panic!("expected load_result, got {other:?}"),
        }
    }

    pub async fn close(mut self) {
        let _ = self.ws.close(None).await;
    }
}

/// A command for `state` (fresh ID, current session and revision).
pub fn command(state: &LoopbackState, action: Action) -> Command {
    Command {
        command_id: CommandId(Uuid::now_v7()),
        session_id: SessionId(state.session_id.0),
        expected_revision: state.revision,
        action,
    }
}

pub struct HttpResponse {
    pub status: u16,
    /// Lower-case header names.
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).expect("JSON body")
    }
}

/// Sends one raw request (`<method> <target> HTTP/1.1`, given `Host`) and reads the response.
pub fn http(port: u16, method: &str, target: &str, host: &str) -> HttpResponse {
    let mut s = StdStream::connect(("127.0.0.1", port)).expect("connect");
    s.set_read_timeout(Some(RECV_TIMEOUT)).expect("timeout");
    write!(
        s,
        "{method} {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    )
    .expect("write request");
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).expect("read response");
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("header end");
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut body = raw[split + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|c| c.parse().ok())
        .expect("status line");
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    if headers
        .get("transfer-encoding")
        .is_some_and(|t| t.eq_ignore_ascii_case("chunked"))
    {
        body = dechunk(&body);
    }
    HttpResponse {
        status,
        headers,
        body,
    }
}

/// `GET <target>` with the correct `Host`.
pub fn get(port: u16, target: &str) -> HttpResponse {
    http(port, "GET", target, &format!("127.0.0.1:{port}"))
}

fn dechunk(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(end) = data.windows(2).position(|w| w == b"\r\n") else {
            return out;
        };
        let size = usize::from_str_radix(
            String::from_utf8_lossy(&data[..end])
                .split(';')
                .next()
                .unwrap_or("0")
                .trim(),
            16,
        )
        .unwrap_or(0);
        if size == 0 {
            return out;
        }
        let start = end + 2;
        out.extend_from_slice(&data[start..start + size]);
        data = &data[start + size + 2..];
    }
}

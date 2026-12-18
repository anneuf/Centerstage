//! WebSocket `/ws`: one task per connection.
//!
//! - Origin check on upgrade ([`super::http::origin_allowed`]); messages ≤ 16 KiB (a larger
//!   one ends the connection).
//! - Nothing but `hello` before `welcome` (`error not_ready`); a `hello` without protocol 1 →
//!   `error unsupported_version`. Invalid messages → `error`, the connection stays open.
//! - At most one `command`/`load_show` in flight per connection: another one before its
//!   `result`/`load_result` → `error busy` (not queued, never replayed).
//! - `ping` is answered here (`pong`); everything touching the stage state goes to the writer.
//! - Server WS ping every 5 s; closed after 15 s without any frame from the client.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use cs_protocol::{
    ClientMessage, ErrorCode, MAX_MESSAGE_BYTES, Pong, SERVER_IDLE_TIMEOUT_MS,
    SERVER_PING_INTERVAL_MS, ServerMessage, parse_client,
};
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior};

use super::http::{AppContext, origin_allowed};
use super::writer::{ConnId, OUTBOUND_CAPACITY, Outbound, Work, now_ms};

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

pub(crate) async fn upgrade(
    State(ctx): State<AppContext>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    if !origin_allowed(&headers, ctx.port) {
        return (StatusCode::FORBIDDEN, "forbidden: Origin not allowed\n").into_response();
    }
    ws.max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| connection(socket, ctx))
}

async fn send(socket: &mut WebSocket, text: &str) -> bool {
    socket.send(Message::Text(text.into())).await.is_ok()
}

async fn send_error(socket: &mut WebSocket, code: ErrorCode, message: &str) -> bool {
    send(socket, &ServerMessage::error(code, message).to_json()).await
}

async fn next_outbound(rx: &mut Option<mpsc::Receiver<Outbound>>) -> Option<Outbound> {
    match rx.as_mut() {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

async fn connection(mut socket: WebSocket, ctx: AppContext) {
    let conn: ConnId = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
    let mut stop = ctx.stop.clone();
    let mut outbound: Option<mpsc::Receiver<Outbound>> = None;
    let mut in_flight = false;
    let mut ticker = tokio::time::interval(Duration::from_millis(SERVER_PING_INTERVAL_MS));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticker.tick().await; // the first tick is immediate
    let idle = Duration::from_millis(SERVER_IDLE_TIMEOUT_MS);
    let mut last_inbound = Instant::now();

    loop {
        tokio::select! {
            inbound = socket.recv() => {
                // `None`/error: closed, broken, or a message over the size cap.
                let Some(Ok(msg)) = inbound else { break };
                last_inbound = Instant::now();
                let ok = match msg {
                    Message::Text(text) => {
                        on_text(&mut socket, &ctx, conn, text.as_str(), &mut outbound, &mut in_flight)
                            .await
                    }
                    Message::Binary(_) => {
                        send_error(&mut socket, ErrorCode::BadMessage, "binary messages are not supported").await
                    }
                    Message::Close(_) => break,
                    // Pings are answered by the WebSocket layer; any frame counts as life.
                    Message::Ping(_) | Message::Pong(_) => true,
                };
                if !ok { break; }
            }
            out = next_outbound(&mut outbound) => {
                // `None`: the writer dropped this connection (too slow) or stopped.
                let Some(out) = out else { break };
                if out.completes {
                    in_flight = false;
                }
                if !send(&mut socket, &out.text).await { break; }
            }
            _ = ticker.tick() => {
                if last_inbound.elapsed() > idle {
                    break;
                }
                if socket.send(Message::Ping(Default::default())).await.is_err() {
                    break;
                }
            }
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    break;
                }
            }
        }
    }
    if outbound.is_some() {
        let _ = ctx.work.send(Work::Disconnect { conn });
    }
    let _ = socket.send(Message::Close(None)).await;
}

/// Handles one text message; `false` ends the connection (socket broken).
async fn on_text(
    socket: &mut WebSocket,
    ctx: &AppContext,
    conn: ConnId,
    text: &str,
    outbound: &mut Option<mpsc::Receiver<Outbound>>,
    in_flight: &mut bool,
) -> bool {
    let msg = match parse_client(text) {
        Ok(m) => m,
        Err(e) => return send(socket, &e.to_message().to_json()).await,
    };
    let welcomed = outbound.is_some();
    let gone = "the stage server is shutting down";
    match msg {
        ClientMessage::Hello(hello) => {
            if welcomed {
                return send_error(socket, ErrorCode::BadMessage, "hello was already sent").await;
            }
            if !hello.supports_current() {
                return send_error(
                    socket,
                    ErrorCode::UnsupportedVersion,
                    "no common protocol version (server: 1)",
                )
                .await;
            }
            let (tx, rx) = mpsc::channel(OUTBOUND_CAPACITY);
            if ctx.work.send(Work::Hello { conn, hello, tx }).is_err() {
                return send_error(socket, ErrorCode::Internal, gone).await;
            }
            *outbound = Some(rx);
            true
        }
        _ if !welcomed => send_error(socket, ErrorCode::NotReady, "send hello first").await,
        ClientMessage::Ping { t } => {
            let pong = ServerMessage::Pong(Pong {
                t,
                server_time_ms: now_ms(),
            });
            send(socket, &pong.to_json()).await
        }
        ClientMessage::Resync => {
            if ctx.work.send(Work::Resync { conn }).is_err() {
                return send_error(socket, ErrorCode::Internal, gone).await;
            }
            true
        }
        ClientMessage::Command(_) | ClientMessage::LoadShow(_) if *in_flight => {
            send_error(
                socket,
                ErrorCode::Busy,
                "previous request not answered yet (one at a time)",
            )
            .await
        }
        ClientMessage::Command(cmd) => {
            if ctx.work.send(Work::Command { conn, cmd }).is_err() {
                return send_error(socket, ErrorCode::Internal, gone).await;
            }
            *in_flight = true;
            true
        }
        ClientMessage::LoadShow(req) => {
            if ctx.work.send(Work::LoadShow { conn, req }).is_err() {
                return send_error(socket, ErrorCode::Internal, gone).await;
            }
            *in_flight = true;
            true
        }
    }
}

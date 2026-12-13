use std::net::SocketAddr;
use std::time::Duration;

use app::models::User;
use app::services::redis_ns;
use futures_util::{SinkExt, StreamExt};
use laravel::axum::http::Uri;
use laravel::redis;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::Error as WsError;
use tokio_tungstenite::tungstenite::http::header as ws_header;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

type LiveWsStream = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

fn extract_cookie_header(res: &TestResponse) -> String {
    res.headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|raw| raw.split(';').next().map(str::trim))
        .filter(|pair| !pair.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}

fn allowed_origin(app: &Application) -> String {
    let uri: Uri = app.config().app.url.parse().expect("valid APP_URL for WS origin");
    let scheme = uri.scheme_str().unwrap_or("http");
    let authority = uri.authority().expect("APP_URL must have authority").as_str();
    format!("{scheme}://{authority}")
}

fn build_ws_request(
    url: &str,
    origin: Option<&str>,
    cookie: Option<&str>,
) -> tokio_tungstenite::tungstenite::http::Request<()> {
    let mut req = url.into_client_request().expect("valid WS URL");
    if let Some(orig) = origin {
        req.headers_mut()
            .insert(ws_header::ORIGIN, orig.parse().expect("valid Origin header"));
    }
    if let Some(cookie_hdr) = cookie {
        req.headers_mut()
            .insert(ws_header::COOKIE, cookie_hdr.parse().expect("valid Cookie header"));
    }
    req
}

async fn next_text_json(ws: &mut LiveWsStream, label: &str) -> serde_json::Value {
    let deadline = Duration::from_secs(3);
    tokio::time::timeout(deadline, async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => {
                    return serde_json::from_str::<serde_json::Value>(&text)
                        .unwrap_or_else(|e| panic!("{label}: invalid JSON frame `{text}`: {e}"));
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                Some(Ok(other)) => panic!("{label}: unexpected non-text WS frame: {other:?}"),
                Some(Err(err)) => panic!("{label}: WS stream error: {err}"),
                None => panic!("{label}: WS stream closed unexpectedly"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{label}: timed out waiting for WS text frame"))
}

async fn sync_barrier(ws: &mut LiveWsStream, tag: &[u8]) {
    ws.send(Message::Ping(tag.to_vec().into()))
        .await
        .expect("send WS ping barrier");

    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Pong(payload))) if payload.as_ref() == tag => return,
                Some(Ok(Message::Pong(_) | Message::Ping(_))) => continue,
                Some(Ok(Message::Text(text))) => {
                    panic!(
                        "unexpected WS text frame during barrier `{}`: {text}",
                        String::from_utf8_lossy(tag)
                    );
                }
                Some(Ok(other)) => panic!("unexpected WS frame during barrier: {other:?}"),
                Some(Err(err)) => panic!("WS stream error during barrier: {err}"),
                None => panic!("WS closed during barrier"),
            }
        }
    })
    .await
    .expect("timed out waiting for WS pong barrier");
}

async fn assert_no_text_frame(ws: &mut LiveWsStream, wait: Duration, label: &str) {
    let result = tokio::time::timeout(wait, async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => return Some(text.to_string()),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                Some(Ok(_)) => continue,
                Some(Err(err)) => panic!("{label}: WS error while asserting silence: {err}"),
                None => return None,
            }
        }
    })
    .await;

    if let Ok(Some(unexpected)) = result {
        panic!("{label}: expected no WS text frame, but received: {unexpected}");
    }
}

#[laravel::test]
async fn ws_live_enforces_auth_and_origin_guards(app: Application) -> laravel::Result<()> {
    let user = User::factory()
        .create()
        .email("ws-guard@example.com")
        .password("SecretPass123!")
        .await?;

    let login_res = app
        .post("/login")
        .form(json!({
            "email": "ws-guard@example.com",
            "password": "SecretPass123!",
        }))
        .await;
    login_res.assert_redirect_to("/dashboard");
    let cookie = extract_cookie_header(&login_res);
    let origin = allowed_origin(&app);

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let ws_url = format!("ws://{addr}/ws");
    let router = app.clone().into_router();

    let server = tokio::spawn(async move {
        let _ = laravel::axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await;
    });

    // Unauthenticated upgrade redirects to /login (302)
    let unauth_err = connect_async(build_ws_request(&ws_url, Some(&origin), None))
        .await
        .expect_err("unauthenticated WS must be rejected");
    match unauth_err {
        WsError::Http(resp) => assert_eq!(resp.status().as_u16(), 302),
        other => panic!("expected HTTP 302 rejection, got: {other:?}"),
    }

    // Authenticated without Origin header -> 403
    let missing_origin_err = connect_async(build_ws_request(&ws_url, None, Some(&cookie)))
        .await
        .expect_err("missing Origin WS must be rejected");
    match missing_origin_err {
        WsError::Http(resp) => assert_eq!(resp.status().as_u16(), 403),
        other => panic!("expected HTTP 403 rejection, got: {other:?}"),
    }

    // Authenticated with mismatched Origin -> 403
    let evil_origin_err = connect_async(build_ws_request(
        &ws_url,
        Some("https://evil.example.com"),
        Some(&cookie),
    ))
    .await
    .expect_err("mismatched Origin WS must be rejected");
    match evil_origin_err {
        WsError::Http(resp) => assert_eq!(resp.status().as_u16(), 403),
        other => panic!("expected HTTP 403 rejection, got: {other:?}"),
    }

    // Authenticated with matching Origin -> 101 Switching Protocols
    let (mut ws, resp) = connect_async(build_ws_request(&ws_url, Some(&origin), Some(&cookie)))
        .await
        .expect("matching Origin WS must upgrade");
    assert_eq!(resp.status().as_u16(), 101);
    let _ = ws.close(None).await;

    server.abort();
    let _ = server.await;
    let _ = user;

    Ok(())
}

#[laravel::test]
async fn ws_live_subscribe_unsubscribe_max_cap_injection_and_cross_user_isolation(
    app: Application,
) -> laravel::Result<()> {
    let user_a = User::factory()
        .create()
        .email("ws-user-a@example.com")
        .password("SecretPass123!")
        .await?;
    let user_b = User::factory()
        .create()
        .email("ws-user-b@example.com")
        .password("SecretPass123!")
        .await?;

    let login_a = app
        .post("/login")
        .form(json!({
            "email": "ws-user-a@example.com",
            "password": "SecretPass123!",
        }))
        .await;
    login_a.assert_redirect_to("/dashboard");

    let login_b = app
        .post("/login")
        .form(json!({
            "email": "ws-user-b@example.com",
            "password": "SecretPass123!",
        }))
        .await;
    login_b.assert_redirect_to("/dashboard");

    let cookie_a = extract_cookie_header(&login_a);
    let cookie_b = extract_cookie_header(&login_b);
    let origin = allowed_origin(&app);

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let ws_url = format!("ws://{addr}/ws");
    let router = app.clone().into_router();

    let server = tokio::spawn(async move {
        let _ = laravel::axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await;
    });

    let (mut ws_a, resp_a) = connect_async(build_ws_request(&ws_url, Some(&origin), Some(&cookie_a)))
        .await
        .expect("User A WS upgrade");
    assert_eq!(resp_a.status().as_u16(), 101);

    let (mut ws_b, resp_b) = connect_async(build_ws_request(&ws_url, Some(&origin), Some(&cookie_b)))
        .await
        .expect("User B WS upgrade");
    assert_eq!(resp_b.status().as_u16(), 101);

    sync_barrier(&mut ws_a, b"init-a").await;
    sync_barrier(&mut ws_b, b"init-b").await;

    // 1. Subscribe and unsubscribe for candle:BTCUSDT:1m and ticker:BTCUSDT
    ws_a.send(Message::Text(
        json!({
            "action": "subscribe",
            "channel": "candle",
            "symbol": "BTCUSDT",
            "tf": "1m",
        })
        .to_string()
        .into(),
    ))
    .await
    .expect("subscribe candle");

    ws_a.send(Message::Text(
        json!({
            "action": "subscribe",
            "channel": "ticker",
            "symbol": "BTCUSDT",
        })
        .to_string()
        .into(),
    ))
    .await
    .expect("subscribe ticker");

    sync_barrier(&mut ws_a, b"sub-1").await;

    let candle_payload = json!({
        "symbol": "BTCUSDT",
        "tf": "1m",
        "time": 1_767_300_000_i64,
        "close": "95123.4",
    });
    let ticker_payload = json!({
        "symbol": "BTCUSDT",
        "mark_price": "95125.0",
    });

    let conn = redis::default_connection()?;
    let _: usize = conn
        .publish(&redis_ns::channel("candle:BTCUSDT:1m"), candle_payload.to_string())
        .await?;
    let _: usize = conn
        .publish(&redis_ns::channel("ticker:BTCUSDT"), ticker_payload.to_string())
        .await?;

    let mut received_public = Vec::new();
    for idx in 0..2 {
        received_public.push(next_text_json(&mut ws_a, &format!("public frame {idx}")).await);
    }
    assert!(
        received_public
            .iter()
            .any(|v| v["symbol"] == "BTCUSDT" && v["tf"] == "1m" && v["close"] == "95123.4"),
        "expected candle:BTCUSDT:1m frame, got: {received_public:?}"
    );
    assert!(
        received_public
            .iter()
            .any(|v| v["symbol"] == "BTCUSDT" && v["mark_price"] == "95125.0"),
        "expected ticker:BTCUSDT frame, got: {received_public:?}"
    );
    assert_no_text_frame(&mut ws_b, Duration::from_millis(120), "ws_b public isolation").await;

    // Unsubscribe both channels and verify subsequent messages are not delivered
    ws_a.send(Message::Text(
        json!({
            "action": "unsubscribe",
            "channel": "candle",
            "symbol": "BTCUSDT",
            "tf": "1m",
        })
        .to_string()
        .into(),
    ))
    .await
    .expect("unsubscribe candle");
    ws_a.send(Message::Text(
        json!({
            "action": "unsubscribe",
            "channel": "ticker",
            "symbol": "BTCUSDT",
        })
        .to_string()
        .into(),
    ))
    .await
    .expect("unsubscribe ticker");

    sync_barrier(&mut ws_a, b"unsub-1").await;

    let _: usize = conn
        .publish(
            &redis_ns::channel("candle:BTCUSDT:1m"),
            json!({ "symbol": "BTCUSDT", "tf": "1m", "close": "99999.0" }).to_string(),
        )
        .await?;
    let _: usize = conn
        .publish(
            &redis_ns::channel("ticker:BTCUSDT"),
            json!({ "symbol": "BTCUSDT", "mark_price": "99999.0" }).to_string(),
        )
        .await?;
    assert_no_text_frame(&mut ws_a, Duration::from_millis(180), "after unsubscribe").await;

    // 2. Private channel injection attempts must be rejected with error frames
    for payload in [
        json!({ "action": "subscribe", "channel": "alert:user:999" }),
        json!({ "action": "subscribe", "channel": "trade:user:999" }),
        json!({ "action": "subscribe", "channel": "alert:user:999", "symbol": "BTCUSDT" }),
        json!({ "action": "subscribe", "channel": "trade:user:999", "symbol": "BTCUSDT" }),
    ] {
        ws_a.send(Message::Text(payload.to_string().into()))
            .await
            .expect("send injection payload");
        let err_frame = next_text_json(&mut ws_a, "injection error frame").await;
        assert_eq!(err_frame["action"], "error", "expected error frame, got {err_frame}");
        assert!(
            err_frame["error"].as_str().is_some_and(|s| !s.is_empty()),
            "expected non-empty error message, got {err_frame}"
        );
    }

    // 3. MAX_SUBSCRIPTIONS = 64 cap rejects 65th distinct subscription with error frame
    for idx in 0..64 {
        ws_a.send(Message::Text(
            json!({
                "action": "subscribe",
                "channel": "ticker",
                "symbol": format!("CAP{idx:02}USDT"),
            })
            .to_string()
            .into(),
        ))
        .await
        .expect("send cap subscription");
    }
    sync_barrier(&mut ws_a, b"cap-64").await;

    ws_a.send(Message::Text(
        json!({
            "action": "subscribe",
            "channel": "ticker",
            "symbol": "CAP64USDT",
        })
        .to_string()
        .into(),
    ))
    .await
    .expect("send 65th subscription");

    let cap_err = next_text_json(&mut ws_a, "65th subscription error").await;
    assert_eq!(cap_err["action"], "error");
    assert_eq!(cap_err["error"], "Subscription limit reached.");

    // Free one slot and verify the 65th symbol can now subscribe cleanly
    ws_a.send(Message::Text(
        json!({
            "action": "unsubscribe",
            "channel": "ticker",
            "symbol": "CAP00USDT",
        })
        .to_string()
        .into(),
    ))
    .await
    .expect("free one slot");
    ws_a.send(Message::Text(
        json!({
            "action": "subscribe",
            "channel": "ticker",
            "symbol": "CAP64USDT",
        })
        .to_string()
        .into(),
    ))
    .await
    .expect("subscribe freed slot");
    sync_barrier(&mut ws_a, b"cap-freed").await;

    let _: usize = conn
        .publish(
            &redis_ns::channel("ticker:CAP64USDT"),
            json!({ "symbol": "CAP64USDT", "mark_price": "1.234" }).to_string(),
        )
        .await?;
    let freed_frame = next_text_json(&mut ws_a, "freed slot frame").await;
    assert_eq!(freed_frame["symbol"], "CAP64USDT");

    // 4. Cross-user isolation: User A never receives User B's alert/trade/risk frames
    let user_b_alert = json!({
        "event_type": "alert",
        "user_id": user_b.id,
        "ticker": "SOLUSDT",
        "marker": "only-user-b-alert",
    });
    let user_b_trade = json!({
        "type": "trade_update",
        "user_id": user_b.id,
        "status": "OPEN",
        "marker": "only-user-b-trade",
    });
    let user_b_risk = json!({
        "type": "risk_update",
        "user_id": user_b.id,
        "circuit_breaker_status": "LOCKED",
        "marker": "only-user-b-risk",
    });

    let _: usize = conn
        .publish(
            &redis_ns::channel(&format!("alert:user:{}", user_b.id)),
            user_b_alert.to_string(),
        )
        .await?;
    let _: usize = conn
        .publish(
            &redis_ns::channel(&format!("trade:user:{}", user_b.id)),
            user_b_trade.to_string(),
        )
        .await?;
    let _: usize = conn
        .publish(
            &redis_ns::channel(&format!("risk:user:{}", user_b.id)),
            user_b_risk.to_string(),
        )
        .await?;

    let mut received_b = Vec::new();
    for idx in 0..3 {
        received_b.push(next_text_json(&mut ws_b, &format!("user_b private frame {idx}")).await);
    }
    assert!(received_b.iter().any(|v| v["marker"] == "only-user-b-alert"));
    assert!(received_b.iter().any(|v| v["marker"] == "only-user-b-trade"));
    assert!(received_b.iter().any(|v| v["marker"] == "only-user-b-risk"));

    // Publish User A's own alert sentinel after User B's events and confirm it is the very next frame on ws_a
    let user_a_alert = json!({
        "event_type": "alert",
        "user_id": user_a.id,
        "ticker": "BTCUSDT",
        "marker": "only-user-a-alert",
    });
    let _: usize = conn
        .publish(
            &redis_ns::channel(&format!("alert:user:{}", user_a.id)),
            user_a_alert.to_string(),
        )
        .await?;

    let first_a = next_text_json(&mut ws_a, "user_a own alert sentinel").await;
    assert_eq!(first_a["marker"], "only-user-a-alert");
    assert_no_text_frame(&mut ws_a, Duration::from_millis(180), "user_a cross-user isolation").await;

    let _ = ws_a.close(None).await;
    let _ = ws_b.close(None).await;
    server.abort();
    let _ = server.await;

    Ok(())
}

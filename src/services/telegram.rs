use std::sync::LazyLock;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use crate::config::services::Telegram as TelegramConfig;

const DEFAULT_TELEGRAM_API_BASE_URL: &str = "https://api.telegram.org";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const SEND_MESSAGE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_ERROR_BODY_CHARS: usize = 512;

static HTTP_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(SEND_MESSAGE_TIMEOUT)
        .build()
        .expect("valid Telegram HTTP client")
});

#[derive(Serialize)]
struct SendMessageRequest<'a> {
    chat_id: i64,
    text: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    parse_mode: Option<&'a str>,
}

#[must_use]
pub fn escape_html(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn bot_token() -> Option<String> {
    let config = laravel::config();
    config
        .section::<TelegramConfig>()
        .bot_token
        .as_deref()
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

#[must_use]
pub fn api_base_url() -> String {
    let config = laravel::config();
    let configured = config
        .section::<TelegramConfig>()
        .api_base_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_owned);

    configured
        .or_else(|| std::env::var("TELEGRAM_API_BASE_URL").ok())
        .unwrap_or_else(|| DEFAULT_TELEGRAM_API_BASE_URL.to_owned())
}

pub async fn send_message(chat_id: i64, text: &str) -> laravel::Result<()> {
    let Some(bot_token) = bot_token() else {
        return Ok(());
    };

    if let Err(reason) = post_send_message(&api_base_url(), &bot_token, chat_id, text, None).await {
        tracing::warn!(chat_id, reason = %reason, "Failed to send Telegram message");
    }

    Ok(())
}

pub async fn send_html_message(chat_id: i64, text: &str) -> laravel::Result<()> {
    let Some(bot_token) = bot_token() else {
        return Ok(());
    };

    if let Err(reason) = post_send_message(&api_base_url(), &bot_token, chat_id, text, Some("HTML")).await {
        tracing::warn!(chat_id, reason = %reason, "Failed to send Telegram HTML message");
    }

    Ok(())
}

/// Sends a message with a reply/inline keyboard and returns its message id.
pub async fn send_message_with_markup(
    chat_id: i64,
    text: impl AsRef<str>,
    reply_markup: Value,
) -> laravel::Result<Option<i64>> {
    let Some(bot_token) = bot_token() else {
        return Ok(None);
    };

    let payload = json!({
        "chat_id": chat_id,
        "text": text.as_ref(),
        "reply_markup": reply_markup,
        "parse_mode": "HTML",
    });

    match call_method(&api_base_url(), &bot_token, "sendMessage", payload).await {
        Ok(result) => Ok(result
            .as_ref()
            .and_then(|value| value.get("message_id"))
            .and_then(Value::as_i64)),
        Err(reason) => {
            tracing::warn!(chat_id, reason = %reason, "Failed to send Telegram message with markup");
            Ok(None)
        }
    }
}

pub async fn edit_message_text(
    chat_id: i64,
    message_id: i64,
    text: &str,
    reply_markup: Option<Value>,
) -> laravel::Result<()> {
    let Some(bot_token) = bot_token() else {
        return Ok(());
    };

    let mut payload = json!({
        "chat_id": chat_id,
        "message_id": message_id,
        "text": text,
        "parse_mode": "HTML",
    });
    if let Some(markup) = reply_markup {
        payload["reply_markup"] = markup;
    }

    if let Err(reason) = call_method(&api_base_url(), &bot_token, "editMessageText", payload).await {
        tracing::warn!(chat_id, message_id, reason = %reason, "Failed to edit Telegram message");
    }
    Ok(())
}

pub async fn answer_callback_query(callback_query_id: &str, text: Option<&str>) -> laravel::Result<()> {
    let Some(bot_token) = bot_token() else {
        return Ok(());
    };

    let mut payload = json!({ "callback_query_id": callback_query_id });
    if let Some(text) = text {
        payload["text"] = Value::String(text.to_owned());
    }

    if let Err(reason) = call_method(&api_base_url(), &bot_token, "answerCallbackQuery", payload).await {
        tracing::warn!(reason = %reason, "Failed to answer Telegram callback query");
    }
    Ok(())
}

/// Deletes a message as fast as possible. Returns elapsed milliseconds on
/// confirmed deletion so callers can log the secret-purge latency and abort
/// secret onboarding if Telegram could not delete the message.
pub async fn delete_message(chat_id: i64, message_id: i64) -> Result<u128, String> {
    let Some(bot_token) = bot_token() else {
        return Ok(0);
    };

    post_delete_message(&api_base_url(), &bot_token, chat_id, message_id).await
}

async fn post_delete_message(base_url: &str, bot_token: &str, chat_id: i64, message_id: i64) -> Result<u128, String> {
    let started = std::time::Instant::now();
    let payload = json!({ "chat_id": chat_id, "message_id": message_id });
    match call_method(base_url, bot_token, "deleteMessage", payload).await {
        Ok(Some(Value::Bool(true))) => Ok(started.elapsed().as_millis()),
        Ok(other) => {
            let reason = format!("Telegram deleteMessage did not confirm deletion (result: {other:?})");
            tracing::warn!(chat_id, message_id, reason = %reason, "Failed to delete Telegram message");
            Err(reason)
        }
        Err(reason) => {
            tracing::warn!(chat_id, message_id, reason = %reason, "Failed to delete Telegram message");
            Err(reason)
        }
    }
}

#[must_use]
pub fn inline_keyboard(rows: Vec<Vec<(String, String)>>) -> Value {
    let keyboard: Vec<Vec<Value>> = rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|(text, callback_data)| json!({ "text": text, "callback_data": callback_data }))
                .collect()
        })
        .collect();

    json!({ "inline_keyboard": keyboard })
}

#[must_use]
pub fn reply_keyboard(rows: Vec<Vec<&str>>) -> Value {
    let keyboard: Vec<Vec<Value>> = rows
        .into_iter()
        .map(|row| row.into_iter().map(|text| json!({ "text": text })).collect())
        .collect();

    json!({
        "keyboard": keyboard,
        "resize_keyboard": true,
        "is_persistent": true,
    })
}

async fn post_send_message(
    base_url: &str,
    bot_token: &str,
    chat_id: i64,
    text: &str,
    parse_mode: Option<&str>,
) -> Result<(), String> {
    let url = format!("{}/bot{bot_token}/sendMessage", base_url.trim_end_matches('/'));
    let response = HTTP_CLIENT
        .post(&url)
        .json(&SendMessageRequest {
            chat_id,
            text,
            parse_mode,
        })
        .send()
        .await
        .map_err(|err| sanitize_reqwest_error(err, bot_token))?;

    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let snippet: String = redact_token(&body, bot_token)
            .chars()
            .take(MAX_ERROR_BODY_CHARS)
            .collect();
        return Err(format!("Telegram API returned HTTP {status}: {snippet}"));
    }

    Ok(())
}

async fn call_method(base_url: &str, bot_token: &str, method: &str, payload: Value) -> Result<Option<Value>, String> {
    let url = format!("{}/bot{bot_token}/{method}", base_url.trim_end_matches('/'));
    let response = HTTP_CLIENT
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|err| sanitize_reqwest_error(err, bot_token))?;

    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let snippet: String = redact_token(&body, bot_token)
            .chars()
            .take(MAX_ERROR_BODY_CHARS)
            .collect();
        return Err(format!("Telegram API {method} returned HTTP {status}: {snippet}"));
    }

    let body: Value = response.json().await.unwrap_or(Value::Null);
    if body.get("ok").and_then(Value::as_bool) == Some(false) {
        let desc = body
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        let snippet: String = redact_token(desc, bot_token)
            .chars()
            .take(MAX_ERROR_BODY_CHARS)
            .collect();
        return Err(format!("Telegram API {method} returned ok=false: {snippet}"));
    }

    Ok(body.get("result").cloned())
}

fn sanitize_reqwest_error(err: reqwest::Error, bot_token: &str) -> String {
    let without_url = err.without_url();
    redact_token(&without_url.to_string(), bot_token)
}

fn redact_token(input: &str, bot_token: &str) -> String {
    if bot_token.is_empty() {
        input.to_owned()
    } else {
        input.replace(bot_token, "[REDACTED]")
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::{escape_html, post_delete_message, post_send_message, redact_token};

    #[test]
    fn escape_html_escapes_special_characters() {
        assert_eq!(escape_html("Alice & <Bob>"), "Alice &amp; &lt;Bob&gt;");
        assert_eq!(escape_html("<b>alert</b>"), "&lt;b&gt;alert&lt;/b&gt;");
        assert_eq!(escape_html("plain text 123"), "plain text 123");
    }

    #[test]
    fn redact_token_masks_bot_token() {
        let secret = "123456:ABC-secret-token";
        let raw = format!("POST https://api.telegram.org/bot{secret}/sendMessage failed");
        let sanitized = redact_token(&raw, secret);
        assert!(!sanitized.contains(secret));
        assert!(sanitized.contains("[REDACTED]"));
    }

    #[tokio::test]
    async fn post_send_message_posts_expected_json_and_handles_http_errors_without_leaking_token() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let secret = "99999:SUPER_SECRET_BOT_TOKEN";

        let server = tokio::spawn(async move {
            for idx in 0..3 {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut raw = Vec::new();
                let mut chunk = [0u8; 1024];
                let header_end;
                loop {
                    let n = socket.read(&mut chunk).await.expect("read");
                    assert!(n > 0, "unexpected EOF reading request");
                    raw.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = pos + 4;
                        break;
                    }
                }

                let headers = String::from_utf8_lossy(&raw[..header_end]).to_string();
                let content_len = headers
                    .lines()
                    .find_map(|line| {
                        let (name, val) = line.split_once(':')?;
                        if name.eq_ignore_ascii_case("content-length") {
                            val.trim().parse::<usize>().ok()
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);

                while raw.len() < header_end + content_len {
                    let n = socket.read(&mut chunk).await.expect("read body");
                    assert!(n > 0, "unexpected EOF reading body");
                    raw.extend_from_slice(&chunk[..n]);
                }

                if idx == 0 {
                    assert!(headers.starts_with(&format!("POST /bot{secret}/sendMessage HTTP/1.1")));
                    let body = &raw[header_end..header_end + content_len];
                    let json: serde_json::Value = serde_json::from_slice(body).expect("json body");
                    assert_eq!(json["chat_id"], 424242);
                    assert_eq!(json["text"], "Halo CryptoRust!");
                    assert!(json.get("parse_mode").is_none());

                    let resp = "HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
                    socket.write_all(resp.as_bytes()).await.expect("write");
                } else if idx == 1 {
                    let body = &raw[header_end..header_end + content_len];
                    let json: serde_json::Value = serde_json::from_slice(body).expect("json body");
                    assert_eq!(json["parse_mode"], "HTML");

                    let resp = "HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
                    socket.write_all(resp.as_bytes()).await.expect("write");
                } else {
                    let body = "{\"ok\":false,\"description\":\"Bad Request: chat not found\"}";
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    socket.write_all(resp.as_bytes()).await.expect("write");
                }
            }
        });

        let base_url = format!("http://{addr}");
        post_send_message(&base_url, secret, 424242, "Halo CryptoRust!", None)
            .await
            .expect("200 OK plain should succeed");

        post_send_message(&base_url, secret, 424242, "<b>Halo</b>", Some("HTML"))
            .await
            .expect("200 OK HTML should succeed");

        let err = post_send_message(&base_url, secret, 424242, "fail", None)
            .await
            .expect_err("400 should return Err");
        assert!(err.contains("HTTP 400"));
        assert!(!err.contains(secret), "error message must never contain bot token");

        server.await.expect("server task");
    }

    #[tokio::test]
    async fn post_delete_message_distinguishes_confirmed_deletion_from_failure() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let secret = "88888:DELETE_TEST_TOKEN";

        let server = tokio::spawn(async move {
            let responses = [
                ("200 OK", r#"{"ok":true,"result":true}"#),
                ("200 OK", r#"{"ok":true,"result":false}"#),
                (
                    "400 Bad Request",
                    r#"{"ok":false,"description":"Bad Request: message can't be deleted"}"#,
                ),
            ];
            for (status, body) in responses {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut buf = [0u8; 2048];
                let _ = socket.read(&mut buf).await.expect("read");
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(resp.as_bytes()).await.expect("write");
            }
        });

        let base_url = format!("http://{addr}");
        post_delete_message(&base_url, secret, 424242, 10)
            .await
            .expect("result=true should succeed");

        let false_err = post_delete_message(&base_url, secret, 424242, 11)
            .await
            .expect_err("result=false must fail");
        assert!(false_err.contains("did not confirm deletion"));

        let http_err = post_delete_message(&base_url, secret, 424242, 12)
            .await
            .expect_err("HTTP 400 must fail");
        assert!(http_err.contains("HTTP 400"));
        assert!(!http_err.contains(secret));

        server.await.expect("server task");
    }
}

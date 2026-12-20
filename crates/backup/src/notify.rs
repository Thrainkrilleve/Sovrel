// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The operations notice in Discord (`OPS_DISCORD_WEBHOOK`). Only a Discord webhook address is
//! called, and the address never reaches the log.

use std::time::Duration;

const HOSTS: [&str; 4] = [
    "https://discord.com/api/webhooks/",
    "https://discordapp.com/api/webhooks/",
    "https://canary.discord.com/api/webhooks/",
    "https://ptb.discord.com/api/webhooks/",
];

/// Whether `hook` may be called, or why not (for the log).
pub fn check(hook: &str) -> Result<(), &'static str> {
    if !HOSTS.iter().any(|h| hook.starts_with(h)) {
        return Err("OPS_DISCORD_WEBHOOK is not a Discord webhook URL; not sending");
    }
    let after = hook.split_once("://").map_or("", |(_, r)| r);
    if after.contains('@') || hook.contains(' ') || hook.contains('"') || hook.contains('\\') {
        return Err(
            "OPS_DISCORD_WEBHOOK must not contain a username, space, or quote; not sending",
        );
    }
    Ok(())
}

/// The message as Discord gets it: no carriage returns, at most 1800 characters, and no
/// mentions.
pub fn body(text: &str) -> serde_json::Value {
    let content: String = text.replace('\r', " ").chars().take(1800).collect();
    serde_json::json!({ "content": content, "allowed_mentions": { "parse": [] } })
}

/// Posts one notice. Nothing happens without a webhook; a failure is logged and otherwise
/// ignored.
pub async fn send(hook: Option<&str>, text: &str, log: &dyn Fn(&str)) {
    let Some(hook) = hook else { return };
    if let Err(why) = check(hook) {
        log(why);
        return;
    }
    let sent = post(hook, text).await;
    if sent.is_err() {
        log("could not post the Discord notice");
    }
}

/// Sends the notice to `url`, already checked.
async fn post(url: &str, text: &str) -> Result<(), reqwest::Error> {
    let r = reqwest::Client::new()
        .post(url)
        .timeout(Duration::from_secs(15))
        .json(&body(text))
        .send()
        .await?;
    r.error_for_status().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_discord() {
        assert!(check("https://discord.com/api/webhooks/1/abc").is_ok());
        assert!(check("https://ptb.discord.com/api/webhooks/1/abc").is_ok());
        assert!(
            check("http://s3:9000/not-a-webhook")
                .unwrap_err()
                .contains("not a Discord")
        );
        assert!(check("https://discord.com.evil.example/api/webhooks/1").is_err());
        assert!(
            check("https://discord.com/api/webhooks/1@evil")
                .unwrap_err()
                .contains("username")
        );
        assert!(check("https://discord.com/api/webhooks/1 x").is_err());
    }

    #[test]
    fn message() {
        let b = body(&format!("a\r\nb{}", "x".repeat(2000)));
        let c = b["content"].as_str().unwrap();
        assert!(c.starts_with("a \nb"));
        assert_eq!(c.chars().count(), 1800);
        assert_eq!(b["allowed_mentions"]["parse"], serde_json::json!([]));
    }

    /// The notice against a stub webhook: one JSON POST, the text in `content`, no mentions.
    #[tokio::test]
    async fn posts_to_a_stub() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                req.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&req);
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let len = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .map(str::to_string)
                        })
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if body.len() >= len {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            sock.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
            String::from_utf8(req).unwrap()
        });
        post(
            &format!("http://{addr}/api/webhooks/1/x"),
            "Sovrel backup: wrote <@123>",
        )
        .await
        .unwrap();
        let req = server.await.unwrap();
        assert!(req.starts_with("POST /api/webhooks/1/x "));
        assert!(
            req.to_ascii_lowercase()
                .contains("content-type: application/json")
        );
        let body: serde_json::Value =
            serde_json::from_str(req.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["content"], "Sovrel backup: wrote <@123>");
        assert_eq!(body["allowed_mentions"]["parse"], serde_json::json!([]));
    }
}

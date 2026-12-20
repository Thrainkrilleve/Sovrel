// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The S3-compatible copy: upload, download, list and delete, with presigned requests
//! (rusty-s3) sent by reqwest. Path-style addressing, as the AWS CLI was set up before, so any
//! endpoint works (Cloudflare R2, MinIO, Backblaze, AWS).
//!
//! Error text never holds a request URL (a presigned URL carries the signature) or the secret.

use std::path::Path;
use std::time::Duration;

use rusty_s3::actions::ListObjectsV2;
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};

use crate::plan::one_line;
use crate::settings::S3;

/// A single PUT's limit on S3 and R2. Larger files would need a multipart upload.
pub const MAX_PUT: u64 = 5 * 1024 * 1024 * 1024;

const SIGNED_FOR: Duration = Duration::from_secs(3600);

pub struct Store {
    bucket: Bucket,
    creds: Credentials,
    prefix: String,
    secret: String,
    http: reqwest::Client,
}

impl Store {
    pub fn new(s: &S3) -> Result<Self, String> {
        let bucket = Bucket::new(
            s.endpoint.clone(),
            UrlStyle::Path,
            s.bucket.clone(),
            s.region.clone(),
        )
        .map_err(|e| format!("the object store's address can't be used: {e}"))?;
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| e.without_url().to_string())?;
        Ok(Self {
            bucket,
            creds: Credentials::new(s.access_key.clone(), s.secret.clone()),
            prefix: s.prefix.clone(),
            secret: s.secret.clone(),
            http,
        })
    }

    fn key(&self, name: &str) -> String {
        format!("{}{name}", self.prefix)
    }

    /// A reason for the log and the status row, with any secret withheld.
    fn clean(&self, text: &str) -> String {
        if text.contains("AGE-SECRET-KEY-")
            || (!self.secret.is_empty() && text.contains(&self.secret))
        {
            return "the object store rejected the request (details withheld)".into();
        }
        let t = one_line(text);
        t.chars().take(200).collect()
    }

    fn net(&self, e: reqwest::Error) -> String {
        self.clean(&e.without_url().to_string())
    }

    async fn check(&self, r: reqwest::Response) -> Result<reqwest::Response, String> {
        if r.status().is_success() {
            return Ok(r);
        }
        let status = r.status();
        let body = r.text().await.unwrap_or_default();
        let code = body
            .split_once("<Code>")
            .and_then(|(_, rest)| rest.split_once("</Code>"))
            .map(|(c, _)| c.to_string());
        Err(self.clean(&match code {
            Some(c) => format!("HTTP {}: {c}", status.as_u16()),
            None if body.trim().is_empty() => format!("HTTP {}", status.as_u16()),
            None => format!("HTTP {}: {}", status.as_u16(), body.trim()),
        }))
    }

    /// Uploads `file` as `name`.
    pub async fn put(&self, file: &Path, name: &str) -> Result<(), String> {
        let len = std::fs::metadata(file)
            .map_err(|e| format!("can't read {name}: {e}"))?
            .len();
        if len > MAX_PUT {
            return Err(format!(
                "{name} is larger than 5 GiB, the most one upload can hold; the local backup was kept"
            ));
        }
        let key = self.key(name);
        let url = self
            .bucket
            .put_object(Some(&self.creds), &key)
            .sign(SIGNED_FOR);
        let f = tokio::fs::File::open(file)
            .await
            .map_err(|e| format!("can't read {name}: {e}"))?;
        let r = self
            .http
            .put(url)
            .header(reqwest::header::CONTENT_LENGTH, len)
            .body(reqwest::Body::from(f))
            .send()
            .await
            .map_err(|e| self.net(e))?;
        self.check(r).await.map(|_| ())
    }

    /// Downloads `name` into `to`.
    pub async fn get(&self, name: &str, to: &Path) -> Result<(), String> {
        use tokio::io::AsyncWriteExt;
        let key = self.key(name);
        let url = self
            .bucket
            .get_object(Some(&self.creds), &key)
            .sign(SIGNED_FOR);
        let r = self.http.get(url).send().await.map_err(|e| self.net(e))?;
        let mut r = self.check(r).await?;
        let mut f = tokio::fs::File::create(to)
            .await
            .map_err(|e| format!("can't write {}: {e}", to.display()))?;
        while let Some(chunk) = r.chunk().await.map_err(|e| self.net(e))? {
            f.write_all(&chunk)
                .await
                .map_err(|e| format!("can't write {}: {e}", to.display()))?;
        }
        f.flush().await.map_err(|e| e.to_string())?;
        f.sync_all().await.map_err(|e| e.to_string())?;
        Ok(())
    }

    /// The names under the prefix (one level: nothing with a further `/`).
    pub async fn list(&self) -> Result<Vec<String>, String> {
        let mut names = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut action = self.bucket.list_objects_v2(Some(&self.creds));
            if !self.prefix.is_empty() {
                action.with_prefix(self.prefix.as_str());
            }
            if let Some(t) = &token {
                action.with_continuation_token(t.as_str());
            }
            let url = action.sign(SIGNED_FOR);
            let r = self
                .http
                .get(url)
                .timeout(Duration::from_secs(120))
                .send()
                .await
                .map_err(|e| self.net(e))?;
            let text = self.check(r).await?.text().await.map_err(|e| self.net(e))?;
            let page = ListObjectsV2::parse_response(&text)
                .map_err(|_| "the object store's list could not be read".to_string())?;
            for c in page.contents {
                if let Some(n) = c.key.strip_prefix(self.prefix.as_str())
                    && !n.is_empty()
                    && !n.contains('/')
                {
                    names.push(n.to_string());
                }
            }
            match page.next_continuation_token {
                Some(t) if !t.is_empty() => token = Some(t),
                _ => break,
            }
        }
        Ok(names)
    }

    pub async fn delete(&self, name: &str) -> Result<(), String> {
        let key = self.key(name);
        let url = self
            .bucket
            .delete_object(Some(&self.creds), &key)
            .sign(SIGNED_FOR);
        let r = self
            .http
            .delete(url)
            .timeout(Duration::from_secs(120))
            .send()
            .await
            .map_err(|e| self.net(e))?;
        self.check(r).await.map(|_| ())
    }
}

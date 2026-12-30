//! Anthropic Claude on AWS Bedrock: transcript cleanup and voice editing.
//! Speech-to-text is in `transcribe.rs`; both use the AWS keys stored here.
use anyhow::{anyhow, Result};
use aws_credential_types::Credentials;
use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
use aws_sigv4::sign::v4;
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime};

pub const DEFAULT_MODEL: &str = "us.anthropic.claude-sonnet-4-5-20250929-v1:0";
pub const DEFAULT_REGION: &str = "us-east-1";
const KEY_SERVICE: &str = "voxflow";
const KEY_USER: &str = "bedrock_credentials";

#[derive(Clone, Serialize, Deserialize)]
pub struct Creds {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub region: String,
}

fn entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new(KEY_SERVICE, KEY_USER)?)
}
pub fn get_creds() -> Result<Creds> {
    entry()?
        .get_password()
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .ok_or_else(|| anyhow!("No AWS Bedrock keys set. Open Settings and add them."))
}
/// Saves the key pair; an empty access key and secret removes it.
pub fn set_creds(access_key_id: &str, secret_access_key: &str, region: &str) -> Result<()> {
    let (id, secret, region) = (access_key_id.trim(), secret_access_key.trim(), region.trim());
    if id.is_empty() && secret.is_empty() {
        return match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        };
    }
    if id.is_empty() || secret.is_empty() {
        return Err(anyhow!("Enter both the access key ID and the secret access key."));
    }
    let region = if region.is_empty() { DEFAULT_REGION } else { region };
    if !region.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err(anyhow!("'{region}' is not a valid AWS region (example: us-west-2)."));
    }
    let c = Creds { access_key_id: id.into(), secret_access_key: secret.into(), region: region.into() };
    Ok(entry()?.set_password(&serde_json::to_string(&c)?)?)
}
pub fn has_creds() -> bool {
    get_creds().is_ok()
}

pub struct Cleanup {
    pub text: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    /// The model hit the token limit, so `text` is cut off. Never use truncated output to replace
    /// the user's own text.
    pub truncated: bool,
}

#[derive(Deserialize)]
struct Resp {
    content: Vec<Block>,
    stop_reason: Option<String>,
    usage: Option<Usage>,
}
#[derive(Deserialize)]
struct Block {
    text: Option<String>,
}
#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
}

#[derive(Clone)]
pub struct Bedrock {
    http: reqwest::Client,
    /// Overrides the regional endpoint (tests).
    base: Option<String>,
}

impl Bedrock {
    pub fn new() -> Self {
        Self { http: reqwest::Client::builder().connect_timeout(Duration::from_secs(8)).build().expect("http client"), base: None }
    }
    #[cfg(test)]
    fn with_base(base: &str) -> Self {
        Self { base: Some(base.into()), ..Self::new() }
    }

    fn status_error(status: u16, body: &str) -> anyhow::Error {
        let detail: String = body.chars().take(200).collect();
        match status {
            401 | 403 => anyhow!("AWS Bedrock rejected the keys or model access (HTTP {status}): {detail}"),
            429 => anyhow!("AWS Bedrock rate limit or quota reached (HTTP 429). Try again shortly."),
            500 | 502 | 503 | 504 => anyhow!("AWS Bedrock is temporarily unavailable (HTTP {status})."),
            _ => anyhow!("AWS Bedrock error HTTP {status}: {detail}"),
        }
    }

    /// SigV4 headers for one request. Signed per attempt because the signature carries the time.
    fn signed_headers(creds: &Creds, url: &str, body: &[u8]) -> Result<Vec<(String, String)>> {
        let identity = Credentials::new(&creds.access_key_id, &creds.secret_access_key, None, None, "voxflow").into();
        let params = v4::SigningParams::builder()
            .identity(&identity)
            .region(&creds.region)
            .name("bedrock")
            .time(SystemTime::now())
            .settings(SigningSettings::default())
            .build()?
            .into();
        let request = SignableRequest::new("POST", url, std::iter::once(("content-type", "application/json")), SignableBody::Bytes(body))?;
        let (instructions, _) = sign(request, &params)?.into_parts();
        Ok(instructions.headers().map(|(n, v)| (n.to_string(), v.to_string())).collect())
    }

    pub async fn chat(&self, creds: &Creds, model: &str, system: &str, user: &str) -> Result<Cleanup> {
        self.chat_with(creds, model, system, user, 2048).await
    }

    /// Same as `chat` with an explicit completion budget (voice edits can rewrite long selections).
    pub async fn chat_with(&self, creds: &Creds, model: &str, system: &str, user: &str, max_tokens: u32) -> Result<Cleanup> {
        self.invoke(creds, model, system, user, max_tokens, Duration::from_secs(25)).await
    }

    /// For long jobs such as meeting reports, which take far longer than a dictation cleanup.
    pub async fn chat_long(&self, creds: &Creds, model: &str, system: &str, user: &str, max_tokens: u32) -> Result<Cleanup> {
        self.invoke(creds, model, system, user, max_tokens, Duration::from_secs(240)).await
    }

    async fn invoke(&self, creds: &Creds, model: &str, system: &str, user: &str, max_tokens: u32, timeout: Duration) -> Result<Cleanup> {
        let body = serde_json::to_vec(&serde_json::json!({
            "anthropic_version": "bedrock-2023-05-31",
            "max_tokens": max_tokens,
            "temperature": 0.2,
            "system": system,
            "messages": [{"role": "user", "content": user}],
        }))?;
        let base = self.base.clone().unwrap_or_else(|| format!("https://bedrock-runtime.{}.amazonaws.com", creds.region));
        // Model IDs contain ':', which must be percent-encoded in the path for the signature to match.
        let url = format!("{base}/model/{}/invoke", model.replace(':', "%3A"));
        let mut last: Option<anyhow::Error> = None;
        for attempt in 0..3u32 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(400 * 2u64.pow(attempt))).await;
            }
            let mut req = self.http.post(&url).header("content-type", "application/json").timeout(timeout);
            for (name, value) in Self::signed_headers(creds, &url, &body)? {
                req = req.header(name, value);
            }
            match req.body(body.clone()).send().await {
                Ok(r) if r.status().is_success() => {
                    let v: Resp = r.json().await.map_err(|e| anyhow!("Unexpected AWS Bedrock response: {e}"))?;
                    let text: String = v.content.into_iter().filter_map(|b| b.text).collect();
                    let u = v.usage;
                    return Ok(Cleanup {
                        truncated: v.stop_reason.as_deref() == Some("max_tokens"),
                        text: crate::text::strip_think(&text),
                        prompt_tokens: u.as_ref().and_then(|u| u.input_tokens).unwrap_or(0),
                        completion_tokens: u.as_ref().and_then(|u| u.output_tokens).unwrap_or(0),
                    });
                }
                Ok(r) => {
                    let s = r.status().as_u16();
                    let e = Self::status_error(s, &r.text().await.unwrap_or_default());
                    if !matches!(s, 429 | 500 | 502 | 503 | 504) {
                        return Err(e);
                    }
                    last = Some(e);
                }
                // `is_request` covers a connection dropped mid-send; asking the model again is harmless.
                Err(e) if e.is_timeout() || e.is_connect() || e.is_request() => last = Some(anyhow!("Network problem reaching AWS Bedrock: {e}")),
                Err(e) => return Err(anyhow!("Request to AWS Bedrock failed: {e}")),
            }
        }
        Err(last.unwrap_or_else(|| anyhow!("AWS Bedrock request failed")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn creds() -> Creds {
        Creds { access_key_id: "AKIDEXAMPLE".into(), secret_access_key: "secret".into(), region: "us-west-2".into() }
    }

    /// One-shot HTTP stubs; returns the base URL and the requests received.
    fn stub(replies: Vec<(u16, &'static str)>) -> (String, std::sync::mpsc::Receiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for (status, body) in replies {
                let (mut s, _) = l.accept().unwrap();
                let mut buf = vec![0u8; 65536];
                let n = s.read(&mut buf).unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                let resp = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = s.write_all(resp.as_bytes());
            }
        });
        (format!("http://{addr}"), rx)
    }

    #[tokio::test]
    async fn parses_content_and_usage_and_signs_the_request() {
        let (b, rx) = stub(vec![(200, r#"{"content":[{"type":"text","text":"Hello."}],"stop_reason":"end_turn","usage":{"input_tokens":10,"output_tokens":2}}"#)]);
        let c = Bedrock::with_base(&b).chat(&creds(), DEFAULT_MODEL, "s", "u").await.unwrap();
        assert_eq!((c.text.as_str(), c.prompt_tokens, c.completion_tokens), ("Hello.", 10, 2));
        assert!(!c.truncated);
        let req = rx.recv().unwrap();
        assert!(req.starts_with("POST /model/us.anthropic.claude-sonnet-4-5-20250929-v1%3A0/invoke "), "{req}");
        assert!(req.contains("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/") && req.contains("/us-west-2/bedrock/aws4_request"));
        assert!(!req.contains("secret"), "the secret key must never be sent");
    }

    #[tokio::test]
    async fn flags_truncated_output_after_retrying() {
        let (b, _rx) = stub(vec![(503, "{}"), (200, r#"{"content":[{"type":"text","text":"Half a sent"}],"stop_reason":"max_tokens"}"#)]);
        let c = Bedrock::with_base(&b).chat_with(&creds(), DEFAULT_MODEL, "s", "u", 16).await.unwrap();
        assert!(c.truncated);
    }

    #[tokio::test]
    async fn auth_error_is_not_retried_and_is_clear() {
        let (b, _rx) = stub(vec![(403, r#"{"message":"bad key"}"#)]);
        let e = Bedrock::with_base(&b).chat(&creds(), DEFAULT_MODEL, "s", "u").await.err().unwrap();
        assert!(e.to_string().contains("rejected the keys"), "{e}");
    }

    /// One-time import from a `.env` file into Windows Credential Manager. Prints no secrets.
    /// `BEDROCK_ENV_FILE=path cargo test import_aws_env -- --ignored`
    #[test]
    #[ignore]
    fn import_aws_env() {
        let file = std::fs::read_to_string(std::env::var("BEDROCK_ENV_FILE").expect("set BEDROCK_ENV_FILE")).unwrap();
        let get = |name: &str| {
            file.lines()
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| k.trim() == name)
                .map(|(_, v)| v.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
                .unwrap_or_default()
        };
        let (id, secret) = (get("AWS_ACCESS_KEY_ID"), get("AWS_SECRET_ACCESS_KEY"));
        assert!(!id.is_empty() && !secret.is_empty(), "AWS keys not found in the file");
        set_creds(&id, &secret, &Some(get("BEDROCK_REGION")).filter(|r| !r.is_empty()).unwrap_or_else(|| get("AWS_REGION"))).unwrap();
        println!("saved; region={}", get_creds().unwrap().region);
    }
}

//! HTTP duy nhất của PSH ra ngoài cổng Worker (ADR-0010): đăng nhập/làm mới tới URL cố định
//! và tải tài liệu từ URL `https://` có trong danh mục/manifest đã ký.
use crate::error::PortalError;
use serde_json::Value;
use std::{future::Future, time::Duration};

/// URL Worker cố định; không đọc từ cấu hình để cấu hình không đổi được nơi nhận mật khẩu.
pub const WORKER_URL: &str = "https://portal-worker.tongnguyenthanhdo.workers.dev";
const DOC_TIMEOUT: Duration = Duration::from_secs(10);
const POST_MAX_BYTES: usize = 128 * 1024;

/// Cổng mạng của module portal; test thay bằng bản giả.
pub trait PortalHttp: Send + Sync {
    /// `POST <WORKER_URL><path>` với JSON; trả `(status, body)`. Body không phải JSON → `Null`.
    fn post_json(
        &self,
        path: &str,
        body: Value,
    ) -> impl Future<Output = Result<(u16, Value), PortalError>> + Send;

    /// `GET url`, tối đa `max` byte; vượt giới hạn → `DocumentInvalid`.
    fn get_bytes(
        &self,
        url: &str,
        max: usize,
    ) -> impl Future<Output = Result<Vec<u8>, PortalError>> + Send;
}

pub struct ReqwestPortalHttp {
    /// Không theo redirect: Worker không được chuyển hướng nơi nhận mật khẩu/vé.
    worker: reqwest::Client,
    /// Chỉ theo redirect sang `https://` (GitHub release → objects.githubusercontent.com).
    docs: reqwest::Client,
}

impl ReqwestPortalHttp {
    pub fn new() -> Result<Self, PortalError> {
        let build = |policy| {
            reqwest::Client::builder()
                .https_only(true)
                .timeout(DOC_TIMEOUT)
                .redirect(policy)
                .user_agent("PortableSoftwareHub/0.1")
                .build()
                .map_err(|_| PortalError::NetworkUnavailable)
        };
        let https_only = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.url().scheme() == "https" && attempt.previous().len() < 5 {
                attempt.follow()
            } else {
                attempt.stop()
            }
        });
        Ok(Self {
            worker: build(reqwest::redirect::Policy::none())?,
            docs: build(https_only)?,
        })
    }
}

async fn read_capped(mut response: reqwest::Response, max: usize) -> Result<Vec<u8>, PortalError> {
    let mut out = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| PortalError::NetworkUnavailable)?
    {
        if out.len() + chunk.len() > max {
            return Err(PortalError::DocumentInvalid("tài liệu quá lớn".into()));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

impl PortalHttp for ReqwestPortalHttp {
    async fn post_json(&self, path: &str, body: Value) -> Result<(u16, Value), PortalError> {
        let response = self
            .worker
            .post(format!("{WORKER_URL}{path}"))
            .json(&body)
            .send()
            .await
            .map_err(|_| PortalError::NetworkUnavailable)?;
        let status = response.status().as_u16();
        let bytes = read_capped(response, POST_MAX_BYTES).await?;
        Ok((
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        ))
    }

    async fn get_bytes(&self, url: &str, max: usize) -> Result<Vec<u8>, PortalError> {
        let response = self
            .docs
            .get(url)
            .send()
            .await
            .map_err(|_| PortalError::NetworkUnavailable)?;
        if !response.status().is_success() {
            return Err(PortalError::NetworkUnavailable);
        }
        read_capped(response, max).await
    }
}

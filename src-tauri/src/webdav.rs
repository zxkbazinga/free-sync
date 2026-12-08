use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use chrono::{NaiveDateTime, Utc};
use percent_encoding::percent_decode_str;
use quick_xml::events::Event;
use quick_xml::Reader;
use reqwest::{header, Client, Method, StatusCode};
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DavEntry {
    /// 相对 WebDAV 根目录（即任务的 remote_path）的路径
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    /// Unix 毫秒
    pub modified: Option<i64>,
}

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop>
  <d:resourcetype/><d:getcontentlength/><d:getlastmodified/><d:displayname/>
</d:prop></d:propfind>"#;

/// 把错误连同底层原因拼成一行，避免界面只看到最外层提示。
fn error_chain(err: &dyn std::error::Error) -> String {
    let mut parts = vec![err.to_string()];
    let mut current = err.source();
    while let Some(source) = current {
        let text = source.to_string();
        if !parts.contains(&text) {
            parts.push(text);
        }
        current = source.source();
    }
    parts.join("：")
}

/// 目录在错误信息里的可读名称，空字符串表示任务根目录。
fn describe_dir(relative: &str) -> String {
    if relative.is_empty() {
        "任务根目录".to_string()
    } else {
        relative.to_string()
    }
}

/// 区分「证书校验失败」与其它网络错误，前者给出可直接操作的提示。
fn transport_error(err: reqwest::Error, relative: &str) -> anyhow::Error {
    let detail = error_chain(&err);
    let lower = detail.to_lowercase();
    let cert_related = lower.contains("certificate")
        || lower.contains("unknownissuer")
        || lower.contains("certnotvalidforname")
        || lower.contains("invalid peer")
        || lower.contains("handshake");
    if cert_related {
        anyhow!(
            "证书校验失败，NAS 使用的是自签名或不匹配的 HTTPS 证书。请打开「允许自签名证书」后重试（详情：{detail}）"
        )
    } else {
        anyhow!(
            "连接 WebDAV 目录 {} 失败：{detail}",
            describe_dir(relative)
        )
    }
}

fn action_error(action: &str, target: &str, err: reqwest::Error) -> anyhow::Error {
    anyhow!("{action} {target:?} 失败：{}", error_chain(&err))
}

#[derive(Clone)]
pub struct WebDavClient {
    client: Client,
    /// 任务的 WebDAV 根 URL，已包含 remote_path
    base: Url,
    username: String,
    password: String,
}

impl WebDavClient {
    pub fn new(
        base_url: &str,
        remote_path: &str,
        username: &str,
        password: &str,
        accept_invalid_certs: bool,
    ) -> Result<Self> {
        let mut base = Url::parse(base_url).context("WebDAV 地址不是合法 URL")?;
        {
            let mut segments = base
                .path_segments_mut()
                .map_err(|_| anyhow!("WebDAV 地址不能作为目录使用"))?;
            segments.pop_if_empty();
            for part in remote_path.split('/') {
                let part = part.trim();
                if !part.is_empty() {
                    segments.push(part);
                }
            }
            segments.push("");
        }

        let client = Client::builder()
            .danger_accept_invalid_certs(accept_invalid_certs)
            .timeout(Duration::from_secs(180))
            .build()
            .context("创建 HTTP 客户端失败")?;

        Ok(Self {
            client,
            base,
            username: username.to_string(),
            password: password.to_string(),
        })
    }

    fn url_for(&self, relative: &str) -> Result<Url> {
        let mut url = self.base.clone();
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| anyhow!("WebDAV 地址不能作为目录使用"))?;
            segments.pop_if_empty();
            for part in relative.split('/') {
                if part.is_empty() || part == "." {
                    continue;
                }
                segments.push(part);
            }
        }
        Ok(url)
    }

    fn request(&self, method: Method, relative: &str) -> Result<reqwest::RequestBuilder> {
        Ok(self
            .client
            .request(method, self.url_for(relative)?)
            .basic_auth(self.username.clone(), Some(self.password.clone())))
    }

    /// 验证连接并统计根目录条目数
    pub async fn check(&self) -> Result<usize> {
        let entries = self.list_dir("").await?;
        Ok(entries.len())
    }

    /// 列出目录的直接子项，返回相对任务根目录的路径
    pub async fn list_dir(&self, relative: &str) -> Result<Vec<DavEntry>> {
        let response = self
            .request(
                Method::from_bytes(b"PROPFIND").map_err(|e| anyhow!(e.to_string()))?,
                relative,
            )?
            .header("Depth", "1")
            .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
            .body(PROPFIND_BODY)
            .send()
            .await
            .map_err(|err| transport_error(err, relative))?;

        let status = response.status();
        if !status.is_success() {
            let hint = match status.as_u16() {
                401 => "用户名或密码不正确，也可能是该账号未开启 WebDAV 权限",
                403 => "该账号没有访问此目录的权限",
                404 => "远端目录不存在，请检查「远端目录」填写是否与 NAS 上的共享文件夹一致",
                405 | 409 => "远端目录不可访问，请检查「远端目录」是否正确",
                _ => "服务器返回了错误状态",
            };
            let body = response.text().await.unwrap_or_default();
            bail!(
                "WebDAV 目录 {} 返回 HTTP {}（{}）{}",
                describe_dir(relative),
                status.as_u16(),
                hint,
                body.chars().take(120).collect::<String>()
            );
        }

        let body = response.text().await?;
        parse_multistatus(&body, &self.base)
    }

    /// 读取单个文件/目录的服务器端修改时间（毫秒）
    pub async fn last_modified(&self, relative: &str) -> Result<Option<i64>> {
        let response = self
            .request(
                Method::from_bytes(b"PROPFIND").map_err(|e| anyhow!(e.to_string()))?,
                relative,
            )?
            .header("Depth", "0")
            .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
            .body(PROPFIND_BODY)
            .send()
            .await;
        let response = match response {
            Ok(response) => response,
            Err(_) => return Ok(None),
        };
        if !response.status().is_success() {
            return Ok(None);
        }
        let body = response.text().await?;
        let entries = parse_multistatus(&body, &self.base)?;
        Ok(entries
            .into_iter()
            .find(|entry| entry.path == relative)
            .and_then(|entry| entry.modified))
    }

    /// 递归列出全部文件与目录
    pub async fn list_recursive(&self, root: &str) -> Result<Vec<DavEntry>> {
        let mut all = Vec::new();
        let mut queue = vec![root.to_string()];
        while let Some(dir) = queue.pop() {
            let entries = self.list_dir(&dir).await?;
            for entry in entries {
                if entry.is_dir {
                    queue.push(entry.path.clone());
                }
                all.push(entry);
            }
        }
        Ok(all)
    }

    pub async fn download(&self, relative: &str) -> Result<Vec<u8>> {
        let response = self
            .request(Method::GET, relative)?
            .send()
            .await
            .map_err(|err| action_error("下载", relative, err))?;
        let status = response.status();
        if !status.is_success() {
            bail!("下载 {relative:?} 失败: HTTP {}", status.as_u16());
        }
        Ok(response.bytes().await?.to_vec())
    }

    pub async fn upload(&self, relative: &str, data: &[u8]) -> Result<()> {
        self.ensure_parent(relative).await?;
        let response = self
            .request(Method::PUT, relative)?
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(data.to_vec())
            .send()
            .await
            .map_err(|err| action_error("上传", relative, err))?;
        let status = response.status();
        if !status.is_success() {
            bail!("上传 {relative:?} 失败: HTTP {}", status.as_u16());
        }
        Ok(())
    }

    pub async fn create_dir(&self, relative: &str) -> Result<()> {
        let response = self
            .request(Method::from_bytes(b"MKCOL").map_err(|e| anyhow!(e.to_string()))?, relative)?
            .send()
            .await
            .map_err(|err| action_error("创建远端目录", relative, err))?;
        let status = response.status();
        // 405 Method Not Allowed 表示目录已存在，属于正常情况
        if !status.is_success() && status != StatusCode::METHOD_NOT_ALLOWED {
            bail!("创建远端目录 {relative:?} 失败: HTTP {}", status.as_u16());
        }
        Ok(())
    }

    pub async fn delete(&self, relative: &str, is_dir: bool) -> Result<()> {
        let method = if is_dir {
            Method::from_bytes(b"DELETE").map_err(|e| anyhow!(e.to_string()))?
        } else {
            Method::DELETE
        };
        let response = self
            .request(method, relative)?
            .send()
            .await
            .map_err(|err| action_error("删除远端", relative, err))?;
        let status = response.status();
        if !status.is_success() && status != StatusCode::NOT_FOUND {
            bail!("删除远端 {relative:?} 失败: HTTP {}", status.as_u16());
        }
        Ok(())
    }

    async fn ensure_parent(&self, relative: &str) -> Result<()> {
        let parts: Vec<&str> = relative.split('/').filter(|p| !p.is_empty()).collect();
        if parts.len() < 2 {
            return Ok(());
        }
        let mut current = String::new();
        for part in &parts[..parts.len() - 1] {
            if !current.is_empty() {
                current.push('/');
            }
            current.push_str(part);
            self.create_dir(&current).await?;
        }
        Ok(())
    }
}

/// 把 WebDAV PROPFIND 的 XML 响应解析为条目列表。
/// 使用事件流解析以兼容不同服务器（Synology 使用 d: 前缀）。
fn parse_multistatus(body: &str, base: &Url) -> Result<Vec<DavEntry>> {
    let base_path = decode_path(base.path());
    let base_trimmed = base_path.trim_end_matches('/').to_string();

    let mut reader = Reader::from_str(body);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut entries = Vec::new();

    let mut in_response = false;
    let mut capture: Option<&str> = None;
    let mut href = String::new();
    let mut size = 0u64;
    let mut modified = None;
    let mut is_dir = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => {
                let local = local_name(event.name().as_ref());
                match local.as_str() {
                    "response" => {
                        in_response = true;
                        href.clear();
                        size = 0;
                        modified = None;
                        is_dir = false;
                        capture = None;
                    }
                    "href" if in_response => capture = Some("href"),
                    "getcontentlength" if in_response => capture = Some("size"),
                    "getlastmodified" if in_response => capture = Some("modified"),
                    "collection" if in_response => is_dir = true,
                    _ => {}
                }
            }
            Ok(Event::Empty(event)) => {
                if local_name(event.name().as_ref()) == "collection" && in_response {
                    is_dir = true;
                }
            }
            Ok(Event::Text(event)) => {
                if let Some(field) = capture {
                    let text = event.unescape().unwrap_or_default().into_owned();
                    match field {
                        "href" => href = text.trim().to_string(),
                        "size" => size = text.trim().parse().unwrap_or(0),
                        "modified" => modified = parse_http_date(text.trim()),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(event)) => {
                let local = local_name(event.name().as_ref());
                if matches!(local.as_str(), "href" | "getcontentlength" | "getlastmodified") {
                    capture = None;
                }
                if local == "response" && in_response {
                    in_response = false;
                    if let Some(relative) = relative_from_href(&href, &base, &base_trimmed) {
                        entries.push(DavEntry {
                            path: relative,
                            is_dir,
                            size,
                            modified,
                        });
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(anyhow!("解析 WebDAV 响应失败: {err}")),
            _ => {}
        }
        buf.clear();
    }

    Ok(entries)
}

fn local_name(raw: &[u8]) -> String {
    let name = String::from_utf8_lossy(raw);
    name.rsplit(':').next().unwrap_or(&name).to_string()
}

fn decode_path(path: &str) -> String {
    percent_decode_str(path).decode_utf8_lossy().into_owned()
}

fn relative_from_href(href: &str, base: &Url, base_trimmed: &str) -> Option<String> {
    if href.is_empty() {
        return None;
    }
    let absolute = base.join(href).ok()?;
    let path = decode_path(absolute.path());
    if !base_trimmed.is_empty() && path == base_trimmed {
        return None; // 目录自身
    }
    let prefix = format!("{base_trimmed}/");
    let relative = path.strip_prefix(&prefix)?;
    if relative.is_empty() {
        None
    } else {
        Some(relative.trim_end_matches('/').to_string())
    }
}

fn parse_http_date(value: &str) -> Option<i64> {
    // 常见格式：Tue, 08 Dec 2026 06:08:04 GMT
    NaiveDateTime::parse_from_str(value, "%a, %d %b %Y %H:%M:%S GMT")
        .ok()
        .map(|dt| dt.and_utc().timestamp_millis())
        .or_else(|| chrono::DateTime::parse_from_rfc2822(value).ok().map(|dt| dt.timestamp_millis()))
        .or_else(|| {
            chrono::DateTime::parse_from_rfc3339(value)
                .ok()
                .map(|dt| dt.with_timezone(&Utc).timestamp_millis())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_relative_path_from_href() {
        let base = Url::parse("https://nas.example.com/webdav/Photos/").unwrap();
        let href = "/webdav/Photos/2026/My%20Trip.jpg";
        let rel = relative_from_href(href, &base, "/webdav/Photos").unwrap();
        assert_eq!(rel, "2026/My Trip.jpg");
        assert!(relative_from_href("/webdav/Photos/", &base, "/webdav/Photos").is_none());
    }

    #[test]
    fn parses_http_date() {
        assert!(parse_http_date("Tue, 08 Dec 2026 06:08:04 GMT").is_some());
    }
}

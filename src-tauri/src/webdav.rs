use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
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

/// 上传中间文件后缀：写入完成后再 MOVE 成正式文件名。
const PART_SUFFIX: &str = ".freesync-part";

/// 判断是否为上传中断留下的中间文件（只匹配文件名，目录名带同样后缀不算）。
fn is_part_file(path: &str) -> bool {
    path.rsplit('/').next().unwrap_or(path).ends_with(PART_SUFFIX)
}

/// PROPFIND Depth:1 会连「所请求目录自身」一起返回。子目录的自身 href
/// 解析后恰好等于该目录的相对路径，若不剔除，递归列举会把它当成新的
/// 子目录反复入队，形成死循环（界面就一直停在「比对文件清单」）。
fn is_self_entry(dir: &str, entry: &DavEntry) -> bool {
    let current = dir.trim_matches('/');
    entry.is_dir
        && !current.is_empty()
        && entry.path.trim_matches('/') == current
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
            // 连不上时 10 秒就失败，不要让用户对着「扫描中」等三分钟；
            // 单个请求整体上限 120 秒，兼顾大文件上传。
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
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
        let mut entries = parse_multistatus(&body, &self.base)?;
        // 上传中断留下的中间文件不参与同步，否则双向任务会把半截文件
        // 当成「远端更新」下载回来覆盖本地完整文件。
        // 同时剔除「当前目录自身」，避免递归列举无限入队。
        entries.retain(|entry| {
            !is_part_file(&entry.path) && !is_self_entry(relative, entry)
        });
        Ok(entries)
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

    /// 递归列出全部文件与目录。用 visited 去重兜底：服务端 href 写法差异、
    /// 大小写或符号链接都不应让同一个目录被反复列举。
    pub async fn list_recursive(&self, root: &str) -> Result<Vec<DavEntry>> {
        let mut all = Vec::new();
        let mut visited: HashSet<String> = HashSet::new();
        let mut queue = vec![root.to_string()];
        while let Some(dir) = queue.pop() {
            let key = dir.trim_matches('/').to_string();
            if !visited.insert(key) {
                continue;
            }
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

    /// 下载文件。`progress` 用于在传输过程中累计字节数（界面据此算实时速率）。
    pub async fn download(
        &self,
        relative: &str,
        progress: Option<Arc<AtomicU64>>,
    ) -> Result<Vec<u8>> {
        let mut response = self
            .request(Method::GET, relative)?
            .send()
            .await
            .map_err(|err| action_error("下载", relative, err))?;
        let status = response.status();
        if !status.is_success() {
            bail!("下载 {relative:?} 失败: HTTP {}", status.as_u16());
        }
        let capacity = response.content_length().unwrap_or(0) as usize;
        let mut data: Vec<u8> = Vec::with_capacity(capacity);
        // 分块读取，边传边累加，长文件也能看到速率变化。
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| action_error("下载", relative, err))?
        {
            if let Some(counter) = &progress {
                counter.fetch_add(chunk.len() as u64, Ordering::Relaxed);
            }
            data.extend_from_slice(&chunk);
        }
        Ok(data)
    }

    /// 上传文件。
    ///
    /// 先写到 `xxx.freesync-part` 再 MOVE 到目标：传输中断时只会留下临时文件，
    /// 不会让远端出现「时间戳更新、内容不完整」的半截文件被双向同步误判成远端更新。
    /// 请求体一次性发送并显式带 Content-Length，群晖等服务端不接受 chunked PUT。
    pub async fn upload(
        &self,
        relative: &str,
        data: &[u8],
        progress: Option<Arc<AtomicU64>>,
    ) -> Result<()> {
        self.ensure_parent(relative).await?;
        let temp = format!("{relative}{PART_SUFFIX}");
        if let Err(err) = self.put_bytes(&temp, data).await {
            let _ = self.delete(&temp, false).await;
            return Err(err);
        }
        if self.move_file(&temp, relative).await.is_err() {
            // 少数服务端不支持 MOVE：退化成直接覆盖目标文件，并清理临时文件。
            let result = self.put_bytes(relative, data).await;
            let _ = self.delete(&temp, false).await;
            result?;
        }
        if let Some(counter) = &progress {
            counter.fetch_add(data.len() as u64, Ordering::Relaxed);
        }
        Ok(())
    }

    async fn put_bytes(&self, relative: &str, data: &[u8]) -> Result<()> {
        let response = self
            .request(Method::PUT, relative)?
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header(header::CONTENT_LENGTH, data.len())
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

    /// 服务端重命名/移动（WebDAV MOVE），用于把临时文件转成正式文件。
    pub async fn move_file(&self, from: &str, to: &str) -> Result<()> {
        let destination = self.url_for(to)?;
        let response = self
            .request(
                Method::from_bytes(b"MOVE").map_err(|e| anyhow!(e.to_string()))?,
                from,
            )?
            .header("Destination", destination.as_str())
            .header("Overwrite", "T")
            .send()
            .await
            .map_err(|err| action_error("移动", from, err))?;
        let status = response.status();
        if !status.is_success() {
            bail!(
                "移动远端 {from:?} → {to:?} 失败: HTTP {}",
                status.as_u16()
            );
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

    /// 回归用：连续上传多个大文件（依赖本地 127.0.0.1:8099 的测试服务）。
    #[tokio::test]
    #[ignore]
    async fn manual_big_upload() {
        let client = WebDavClient::new(
            "http://127.0.0.1:8099/webdav",
            "",
            "u",
            "p",
            false,
        )
        .unwrap();
        let raw = vec![9u8; 12 * 1024 * 1024];
        for name in ["big-x.bin", "big-y.bin"] {
            let counter = Arc::new(AtomicU64::new(0));
            match client.upload(name, &raw, Some(counter.clone())).await {
                Ok(()) => println!("{name} ok {}", counter.load(Ordering::Relaxed)),
                Err(err) => println!("{name} err {err:?}"),
            }
            match client.last_modified(name).await {
                Ok(mtime) => println!("{name} mtime {mtime:?}"),
                Err(err) => println!("{name} mtime err {err:?}"),
            }
        }
    }

    /// 上传必须先写 `xxx.freesync-part` 再 MOVE 成正式文件名：
    /// 传输中断只会留下临时文件，不会留下带新时间戳的半截目标文件。
    /// 同时校验请求带准确 Content-Length、不用 chunked、请求体完整。
    #[tokio::test]
    async fn upload_writes_part_then_moves() {
        use std::io::{Read, Write};
        use std::net::{TcpListener, TcpStream};
        use std::time::{Duration, Instant};

        fn read_request(socket: &mut TcpStream) -> (String, usize, Vec<u8>) {
            let mut raw = Vec::new();
            let mut chunk = [0u8; 8192];
            let header_end = loop {
                let n = socket.read(&mut chunk).unwrap();
                assert!(n > 0, "连接被提前关闭");
                raw.extend_from_slice(&chunk[..n]);
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos;
                }
            };
            let head = String::from_utf8_lossy(&raw[..header_end]).to_ascii_lowercase();
            let declared: usize = head
                .lines()
                .find_map(|line| {
                    line.trim()
                        .strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse().ok())
                })
                .unwrap_or(0);
            assert!(
                !head.contains("transfer-encoding: chunked"),
                "不应使用 chunked"
            );
            let body_start = header_end + 4;
            while raw.len() - body_start < declared {
                let n = socket.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&chunk[..n]);
            }
            let end = (body_start + declared).min(raw.len());
            (head, declared, raw[body_start..end].to_vec())
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();

        // 正常路径是两个请求：PUT 临时文件 + MOVE 到目标。
        let server = std::thread::spawn(move || {
            let mut seen: Vec<(String, usize, Vec<u8>)> = Vec::new();
            let deadline = Instant::now() + Duration::from_secs(5);
            while seen.len() < 2 && Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        socket.set_nonblocking(false).ok();
                        socket.set_read_timeout(Some(Duration::from_secs(3))).ok();
                        let request = read_request(&mut socket);
                        socket
                            .write_all(
                                b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            )
                            .unwrap();
                        let _ = socket.flush();
                        seen.push(request);
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => break,
                }
            }
            seen
        });

        let client = WebDavClient::new(
            &format!("http://{addr}/webdav"),
            "",
            "user",
            "pass",
            false,
        )
        .unwrap();
        let raw = vec![7u8; 300 * 1024];
        let counter = Arc::new(AtomicU64::new(0));
        client
            .upload("big.bin", &raw, Some(counter.clone()))
            .await
            .unwrap();
        let seen = server.join().unwrap();

        assert_eq!(seen.len(), 2, "应为 PUT + MOVE 两个请求");
        let first = seen[0].0.lines().next().unwrap();
        assert!(first.starts_with("put "), "首个请求应为 PUT：{first}");
        assert!(
            first.contains("big.bin.freesync-part"),
            "应先写临时文件：{first}"
        );
        assert_eq!(seen[0].1, raw.len(), "Content-Length 必须准确");
        assert_eq!(seen[0].2, raw, "请求体必须完整");

        let second = seen[1].0.lines().next().unwrap();
        assert!(second.starts_with("move "), "第二个请求应为 MOVE：{second}");
        assert!(seen[1].0.contains("destination:"), "MOVE 必须带 Destination");
        assert_eq!(counter.load(Ordering::Relaxed), raw.len() as u64);
    }

    #[test]
    fn filters_upload_temp_files() {
        assert!(is_part_file("a.jpg.freesync-part"));
        assert!(is_part_file("Photos/a.jpg.freesync-part"));
        assert!(!is_part_file("Photos/a.jpg"));
        assert!(!is_part_file("Photos/cache.freesync-part/a.jpg"));
    }

    /// 群晖对子目录的 PROPFIND Depth:1 会连该目录自身一起返回；
    /// 递归列举必须剔除它，否则同一个目录会被反复入队形成死循环。
    #[test]
    fn filters_self_entry_of_subdirectory() {
        let base = Url::parse("https://nas.example.com/home/Backup/work/").unwrap();
        let base_trimmed = decode_path(base.path()).trim_end_matches('/').to_string();
        let rel = relative_from_href(
            "/home/Backup/work/%e7%99%bb%e8%ae%b0/",
            &base,
            &base_trimmed,
        );
        assert_eq!(rel.as_deref(), Some("登记"));

        let entry = DavEntry {
            path: rel.unwrap(),
            is_dir: true,
            size: 0,
            modified: None,
        };
        assert!(is_self_entry("登记", &entry));
        assert!(is_self_entry("/登记/", &entry));
        assert!(!is_self_entry("", &entry), "根请求的自身条目已由 href 解析排除");
        assert!(!is_self_entry("其它目录", &entry));

        let file = DavEntry {
            path: "登记".to_string(),
            is_dir: false,
            size: 1,
            modified: None,
        };
        assert!(!is_self_entry("登记", &file), "同名普通文件不能被误删");
    }

    /// 端到端回归：模拟群晖「根目录含子目录，子目录 PROPFIND 只返回自身」，
    /// 递归列举必须正常结束而不是无限打请求。
    #[tokio::test]
    async fn list_recursive_terminates_on_self_href() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::time::{Duration, Instant};

        fn collection(href: &str) -> String {
            format!(
                "<D:response><D:href>{href}</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
            )
        }

        fn xml_for(path: &str) -> String {
            let body = if path.starts_with("/webdav/sub") {
                // 空子目录：服务端只返回它自己，正是导致死循环的响应。
                collection("/webdav/sub/")
            } else {
                format!(
                    "{}{}{}",
                    collection("/webdav/"),
                    collection("/webdav/sub/"),
                    "<D:response><D:href>/webdav/a.txt</D:href><D:propstat><D:prop><D:resourcetype/><D:getcontentlength>5</D:getcontentlength></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
                )
            };
            format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><D:multistatus xmlns:D=\"DAV:\">{body}</D:multistatus>"
            )
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();

        let server = std::thread::spawn(move || {
            let mut count = 0usize;
            let mut last = Instant::now();
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        socket.set_nonblocking(false).ok();
                        socket.set_read_timeout(Some(Duration::from_secs(2))).ok();
                        let mut raw = Vec::new();
                        let mut chunk = [0u8; 4096];
                        let header_end = loop {
                            let n = match socket.read(&mut chunk) {
                                Ok(0) | Err(_) => break raw.len(),
                                Ok(n) => n,
                            };
                            raw.extend_from_slice(&chunk[..n]);
                            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                                break pos;
                            }
                        };
                        let head = String::from_utf8_lossy(&raw[..header_end]).to_string();
                        let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                        let declared: usize = head
                            .lines()
                            .find_map(|line| {
                                let lower = line.trim().to_ascii_lowercase();
                                let value = lower.strip_prefix("content-length:")?;
                                value.trim().parse().ok()
                            })
                            .unwrap_or(0);
                        let body_start = header_end + 4;
                        while raw.len().saturating_sub(body_start) < declared {
                            let n = socket.read(&mut chunk).unwrap();
                            if n == 0 {
                                break;
                            }
                            raw.extend_from_slice(&chunk[..n]);
                        }
                        count += 1;
                        last = Instant::now();
                        let data = xml_for(&path);
                        let reply = format!(
                            "HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            data.len(),
                            data
                        );
                        let _ = socket.write_all(reply.as_bytes());
                        let _ = socket.flush();
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        if count >= 2 && last.elapsed() > Duration::from_millis(300) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => break,
                }
            }
            count
        });

        let client =
            WebDavClient::new(&format!("http://{addr}/webdav"), "", "u", "p", false).unwrap();
        let entries = tokio::time::timeout(Duration::from_secs(3), client.list_recursive(""))
            .await
            .expect("递归列举不应卡住（疑似死循环）")
            .expect("列举应成功");
        let count = server.join().unwrap();

        assert!(count <= 3, "递归列举请求数异常: {count}");
        assert!(entries.iter().any(|e| e.path == "sub" && e.is_dir));
        assert!(entries.iter().any(|e| e.path == "a.txt" && !e.is_dir));
        assert_eq!(
            entries.iter().filter(|e| e.path == "sub").count(),
            1,
            "子目录自身不应被重复计入"
        );
    }
}

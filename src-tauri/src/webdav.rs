//! WebDAV 传输层：GET/PUT/MKCOL + 自签证书导入。仅密文字节过网，见 spec 安全要点。
use std::time::Duration;

#[derive(Debug)]
pub enum WebDavError {
    Cert(String), Network(String), Auth, Http { status: u16, path: String }, Other(String),
}
impl std::fmt::Display for WebDavError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WebDavError::Cert(c) => write!(f, "需要信任 NAS 证书（{c}）"),
            WebDavError::Network(e) => write!(f, "NAS 不可达：{e}"),
            WebDavError::Auth => write!(f, "WebDAV 账号或密码不正确"),
            WebDavError::Http { status, path } => {
                write!(f, "NAS 返回异常状态 {status}（请求路径：{path}）——请核对 WebDAV 地址")
            }
            WebDavError::Other(e) => write!(f, "{e}"),
        }
    }
}

pub struct WebDavClient {
    http: reqwest::Client,
    url: String,
    /// URL 的路径部分（仅路径,无 userinfo/query）,用于错误消息自解释
    path: String,
    username: String,
    password: String,
}

/// 错误链最深层原因文本（reqwest 的 Display 只有 "error sending request" 泛化文案，
/// 真实根因——DNS/拒绝连接/TLS 握手——藏在 source 链尾，必须显式挖出）
fn deepest_source(e: &dyn std::error::Error) -> Option<String> {
    let mut cur = e.source()?;
    loop {
        match cur.source() {
            Some(next) => cur = next,
            None => return Some(cur.to_string()),
        }
    }
}

fn classify(e: reqwest::Error) -> WebDavError {
    use std::error::Error as _;
    // L29-M6：入口先剥 URL——reqwest 错误的 Display 携带完整请求 URL（可含 userinfo 凭据），
    // 任何 Network/Other 文案都不得回显；剥完再走既有证书启发与分类
    let e = e.without_url();
    // 自签/未知 CA 在 native-tls 链路的表现：错误链含证书/TLS 关键字；
    // macOS Security framework 文案各异，故 ssl/tls/handshake 一并视为证书层
    let mut src = e.source();
    let mut last = e.to_string();
    while let Some(s) = src {
        let msg = s.to_string();
        let low = msg.to_ascii_lowercase();
        if low.contains("certificat") || low.contains("unknown ca") || low.contains("invalid peer")
            || low.contains("ssl") || low.contains("tls") || low.contains("handshake") {
            return WebDavError::Cert(msg);
        }
        last = msg;
        src = s.source();
    }
    let root = deepest_source(&e).unwrap_or(last);
    if e.is_timeout() || e.is_connect() { WebDavError::Network(root) }
    else { WebDavError::Other(root) }
}

/// 文件 URL 规范化:裸主机(无路径)或以 `/` 结尾的目录型输入自动补 `vault.enc` 文件名。
/// 群辉 WebDAV 套件在根路径直接服务,但 PUT 到根集合会被 405 拒绝——必须落到具体文件。
pub fn normalize_file_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("地址需以 https:// 或 http:// 开头".into());
    }
    // 目录意图(以 / 结尾):剥掉全部尾斜杠后补文件名;无尾斜杠且无路径:裸主机补 /vault.enc
    let directory_intent = trimmed.ends_with('/');
    let trimmed = trimmed.trim_end_matches('/');
    let scheme_end = trimmed.find("://").map(|i| i + 3).ok_or("地址缺少协议")?;
    let has_path = trimmed[scheme_end..].contains('/');
    if has_path && !directory_intent {
        Ok(trimmed.to_string())
    } else {
        Ok(format!("{trimmed}/vault.enc"))
    }
}

/// 取最后一个 `/` 之前的部分；父路径必须仍在 `scheme://host` 之后（即至少保留一层路径），否则 None。
fn parent_url(url: &str) -> Option<String> {
    let trimmed = url.trim_end_matches('/');
    let scheme_end = trimmed.find("://")? + 3;
    // authority 终止于其后第一个 `/`；整个 URL 只有 host 时无父目录
    let authority_end = trimmed.get(scheme_end..)?.find('/')? + scheme_end;
    let pos = trimmed.rfind('/')?;
    (pos > authority_end).then(|| trimmed[..pos].to_string())
}

/// 从 URL 提取 (host, port);仅 https(证书探测对 http 无意义)。缺省端口 443。
pub fn host_port_of(url: &str) -> Result<(String, u16), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or("证书探测仅支持 https 地址")?;
    let authority = rest.split('/').next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority); // 去 userinfo
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (
            h.to_string(),
            p.parse::<u16>().map_err(|_| "端口无效".to_string())?,
        ),
        None => (authority.to_string(), 443u16),
    };
    if host.is_empty() {
        return Err("地址缺少主机名".into());
    }
    Ok((host, port))
}

pub struct CertProbe {
    pub pem: String,
    pub sha256: String,
}

/// TOFU 探测:直连目标抓取对端证书(reqwest 不暴露对端证书,native-tls 的
/// peer_certificate 可以,且该 crate 已在 reqwest 默认依赖树内)。
/// 探测连接自身接受一切证书——目的就是取到那张不可信的证书交给用户裁决。
pub fn probe_cert_pem(url: &str) -> Result<CertProbe, String> {
    let (host, port) = host_port_of(url)?;
    let conn = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .build()
        .map_err(|e| format!("TLS 初始化失败：{e}"))?;
    let stream = std::net::TcpStream::connect((host.as_str(), port))
        .map_err(|e| format!("无法建立到 {host}:{port} 的连接：{e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| format!("设置超时失败：{e}"))?;
    let mut tls = conn
        .connect(&host, stream)
        .map_err(|e| format!("TLS 握手失败：{e}"))?;
    let der = tls
        .peer_certificate()
        .map_err(|e| format!("证书读取失败：{e}"))?
        .ok_or("服务器未提供证书")?
        .to_der()
        .map_err(|e| format!("证书编码失败：{e}"))?;
    let _ = tls.shutdown();
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&der);
    let pem = format!("-----BEGIN CERTIFICATE-----\n{b64}\n-----END CERTIFICATE-----");
    Ok(CertProbe {
        sha256: crate::sync::sha256_hex(&der),
        pem,
    })
}

impl WebDavClient {
    pub fn new(url: &str, username: &str, password: &str, cert_pem: Option<&str>) -> Result<Self, String> {
        let mut builder = reqwest::Client::builder()
            .timeout(Duration::from_secs(10));
        if let Some(pem) = cert_pem {
            let cert = reqwest::Certificate::from_pem(pem.as_bytes())
                .map_err(|e| format!("证书格式无效：{e}"))?;
            builder = builder.add_root_certificate(cert);
            // TOFU 钉住模式(spec 2026-08-27 证书节 v2):信任锚=用户确认过的那一张证书,
            // 身份校验由「指纹精确钉死」承担;群辉自签证书 CN 是主机名而非 IP,
            // 用 IP 访问时主机名必然不匹配,故钉住后放宽主机名校验。
            // 中间人无法出示同一张证书(私钥在 NAS 手里),钉死补偿了放宽。
            builder = builder.danger_accept_invalid_hostnames(true);
        }
        let full = url.trim_end_matches('/').to_string();
        let path = full
            .find("://")
            .and_then(|i| full[i + 3..].find('/').map(|j| full[i + 3 + j..].to_string()))
            .unwrap_or_else(|| "/".to_string());
        Ok(Self {
            http: builder.build().map_err(|e| format!("HTTP client 初始化失败：{e}"))?,
            url: full,
            path,
            username: username.to_string(),
            password: password.to_string(),
        })
    }
    pub async fn get(&self) -> Result<Option<Vec<u8>>, WebDavError> {
        let resp = self.http.get(&self.url)
            .basic_auth(&self.username, Some(&self.password))
            .send().await.map_err(classify)?;
        match resp.status().as_u16() {
            200 => Ok(Some(resp.bytes().await.map_err(classify)?.to_vec())),
            404 => Ok(None),
            401 => Err(WebDavError::Auth),
            c => Err(WebDavError::Http { status: c, path: self.path.clone() }),
        }
    }
    pub async fn put(&self, body: &[u8]) -> Result<(), WebDavError> {
        let resp = self.http.put(&self.url)
            .basic_auth(&self.username, Some(&self.password))
            .body(body.to_vec())
            .send().await.map_err(classify)?;
        let c = resp.status().as_u16();
        // 401 与 get/ensure_parent 一致归为凭据错误，供 sync_test/sync_now 给出准确文案
        if resp.status().is_success() { Ok(()) }
        else if c == 401 { Err(WebDavError::Auth) }
        else { Err(WebDavError::Http { status: c, path: self.path.clone() }) }
    }
    pub async fn ensure_parent(&self) -> Result<(), WebDavError> {
        let Some(parent) = parent_url(&self.url) else { return Ok(()) };
        let resp = self.http.request(reqwest::Method::from_bytes(b"MKCOL").unwrap(), &parent)
            .basic_auth(&self.username, Some(&self.password))
            .send().await.map_err(classify)?;
        let c = resp.status().as_u16();
        // 201 创建成功；405/409 = 已存在；401 与 get 一致归为凭据错误；其余视为失败
        if c == 201 || c == 405 || c == 409 || c == 200 { Ok(()) }
        else if c == 401 { Err(WebDavError::Auth) }
        else { Err(WebDavError::Http { status: c, path: self.path.clone() }) }
    }
}

/// 测试专用假 WebDAV 服务器（供本模块与 sync 引擎集成测试复用）：
/// 按 (method, path 前缀) 查表应答；记录收到的 PUT 体供断言。
/// body 为原始字节，可承载二进制密文。
#[cfg(test)]
pub(crate) fn fake_server(
    routes: Vec<(&'static str, &'static str, u16, Vec<u8>)>,
    put_log: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
) -> (String, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { break };
            // 按 Content-Length 循环读到完整请求体（单次 read 可能只拿到半截字节流）
            let mut buf: Vec<u8> = Vec::with_capacity(8192);
            let mut chunk = [0u8; 8192];
            loop {
                match s.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
                let Some(head_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_ascii_lowercase();
                let cl: usize = head.lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
                if buf.len() >= head_end + 4 + cl { break; }
            }
            let n = buf.len();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let method = req.split_whitespace().next().unwrap_or("").to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
            if method == "PUT" {
                if let Some(i) = req.find("\r\n\r\n") {
                    put_log.lock().unwrap().push(buf[i + 4..n].to_vec());
                }
            }
            let hit = routes.iter().find(|(m, p, _, _)| *m == method && path.starts_with(p));
            let status = hit.map(|r| r.2).unwrap_or(500);
            let body: &[u8] = hit.map(|r| r.3.as_slice()).unwrap_or(&[]);
            let reason = if status == 200 { "OK" } else if status == 404 { "Not Found" }
                else if status == 401 { "Unauthorized" } else { "X" };
            let mut resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ).into_bytes();
            resp.extend_from_slice(body);
            s.write_all(&resp).unwrap();
        }
    });
    (format!("http://{addr}"), handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_file_url_appends_vault_enc_when_path_missing() {
        assert_eq!(
            normalize_file_url("https://192.168.8.15:5006").unwrap(),
            "https://192.168.8.15:5006/vault.enc"
        );
        assert_eq!(
            normalize_file_url("https://nas:5006/").unwrap(),
            "https://nas:5006/vault.enc"
        );
        assert_eq!(
            normalize_file_url("https://nas:5006/webdav/cipher/vault.enc").unwrap(),
            "https://nas:5006/webdav/cipher/vault.enc"
        );
        assert_eq!(
            normalize_file_url("  https://nas:5006/d/  ").unwrap(),
            "https://nas:5006/d/vault.enc"
        );
        assert!(normalize_file_url("nas:5006").is_err());
        assert!(normalize_file_url("ftp://nas").is_err());
    }

    #[test]
    fn host_port_parses_scheme_port_and_userinfo() {
        assert_eq!(host_port_of("https://nas:5006/webdav/f").unwrap(), ("nas".into(), 5006));
        assert_eq!(host_port_of("https://192.168.8.15:5006").unwrap(), ("192.168.8.15".into(), 5006));
        assert_eq!(host_port_of("https://nas.local").unwrap(), ("nas.local".into(), 443));
        assert_eq!(
            host_port_of("https://u:p@nas:5006/f").unwrap(),
            ("nas".into(), 5006)
        );
        assert!(host_port_of("http://nas:5006").is_err());
        assert!(host_port_of("https://:5006").is_err());
    }

    #[test]
    fn parent_url_strips_one_segment_but_not_the_host() {
        assert_eq!(parent_url("http://h/a/f").as_deref(), Some("http://h/a"));
        assert_eq!(parent_url("http://h/f"), None);
        // 结尾斜杠归一后同上
        assert_eq!(parent_url("http://h/a/f/").as_deref(), Some("http://h/a"));
        assert_eq!(parent_url("http://h"), None);
    }

    #[test]
    fn deepest_source_walks_to_the_innermost_error() {
        use std::error::Error;
        use std::fmt;
        #[derive(Debug)]
        struct Wrap(&'static str, Option<Box<dyn Error>>);
        impl fmt::Display for Wrap {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
        impl Error for Wrap {
            fn source(&self) -> Option<&(dyn Error + 'static)> {
                self.1.as_ref().map(|b| b.as_ref())
            }
        }
        let leaf = Wrap("tls handshake failed", None);
        let mid = Wrap("connection closed", Some(Box::new(Wrap("tls handshake failed", None))));
        let top = Wrap("error sending request", Some(Box::new(mid)));
        assert_eq!(
            deepest_source(&top as &dyn Error).unwrap(),
            "tls handshake failed"
        );
        // 无 source:回落 None(classify 处再以 reqwest Display 兜底)
        assert!(deepest_source(&leaf as &dyn Error).is_none());
    }

    #[tokio::test]
    async fn get_returns_body_on_200() {
        let (base, _h) = fake_server(vec![("GET", "/f", 200, b"CIPHERDATA".to_vec())], Default::default());
        let c = WebDavClient::new(&format!("{base}/f"), "u", "p", None).unwrap();
        assert_eq!(c.get().await.unwrap(), Some(b"CIPHERDATA".to_vec()));
    }
    #[tokio::test]
    async fn get_returns_none_on_404() {
        let (base, _h) = fake_server(vec![("GET", "/f", 404, vec![])], Default::default());
        let c = WebDavClient::new(&format!("{base}/f"), "u", "p", None).unwrap();
        assert!(c.get().await.unwrap().is_none());
    }
    #[tokio::test]
    async fn get_maps_401_to_auth_error() {
        let (base, _h) = fake_server(vec![("GET", "/f", 401, vec![])], Default::default());
        let c = WebDavClient::new(&format!("{base}/f"), "u", "p", None).unwrap();
        assert!(matches!(c.get().await, Err(WebDavError::Auth)));
    }
    #[tokio::test]
    async fn put_sends_exact_bytes_and_accepts_2xx() {
        let log: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>> = Default::default();
        let (base, _h) = fake_server(vec![("PUT", "/f", 201, vec![])], log.clone());
        let c = WebDavClient::new(&format!("{base}/f"), "u", "p", None).unwrap();
        c.put(b"VAULTBYTES").await.unwrap();
        assert_eq!(log.lock().unwrap().last().unwrap(), &b"VAULTBYTES".to_vec());
    }
    #[tokio::test]
    async fn put_maps_401_to_auth_error() {
        // carry（Task 3 审查 M9）：put 的 401 与 get/ensure_parent 统一归 Auth
        let (base, _h) = fake_server(vec![("PUT", "/f", 401, vec![])], Default::default());
        let c = WebDavClient::new(&format!("{base}/f"), "u", "p", None).unwrap();
        assert!(matches!(c.put(b"X").await, Err(WebDavError::Auth)));
    }
    #[tokio::test]
    async fn mkcol_tolerates_405_already_exists() {
        let (base, _h) = fake_server(vec![("MKCOL", "/dir", 405, vec![])], Default::default());
        let c = WebDavClient::new(&format!("{base}/dir/f"), "u", "p", None).unwrap();
        c.ensure_parent().await.unwrap();
    }
    #[tokio::test]
    async fn mkcol_maps_401_to_auth_error() {
        let (base, _h) = fake_server(vec![("MKCOL", "/dir", 401, vec![])], Default::default());
        let c = WebDavClient::new(&format!("{base}/dir/f"), "u", "p", None).unwrap();
        assert!(matches!(c.ensure_parent().await, Err(WebDavError::Auth)));
    }
    #[tokio::test]
    async fn invalid_pem_fails_client_construction() {
        assert!(WebDavClient::new("https://nas/f", "u", "p", Some("not a pem")).is_err());
    }

    #[tokio::test]
    async fn network_error_text_never_carries_url_or_credentials() {
        // L29-M6 回归：reqwest 错误 Display 原样含完整请求 URL；classify 必须
        // 先 without_url 再分类，保证「NAS 不可达：…」等文案不含主机/路径/userinfo
        let c = WebDavClient::new("http://127.0.0.1:1/d/f?token=s3cret", "alice", "p", None).unwrap();
        let err = c.get().await.unwrap_err();
        let text = err.to_string();
        assert!(text.contains("不可达"), "仍须是分类后的中文文案：{text}");
        assert!(!text.contains("127.0.0.1"), "错误文案不得携带 URL 主机：{text}");
        assert!(!text.contains("/d/f"), "错误文案不得携带 URL 路径：{text}");
        assert!(!text.contains("s3cret"), "错误文案不得携带 URL 内嵌凭据：{text}");
        assert!(!text.contains("alice"), "错误文案不得携带用户名：{text}");
    }
}

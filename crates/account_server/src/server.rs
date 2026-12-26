//! 起停：监听、TLS、连接的数量和时间限制。

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use axum::Router;
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use hyper::body::Incoming;
use hyper::service::{Service, service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::sync::Semaphore;
use tokio::time::{Sleep, sleep, timeout};
use tokio_rustls::TlsAcceptor;

use crate::control::{self, Control};
use crate::{Config, Site, StartError, TlsFiles, http};

/// 同时最多多少个连接，多的等着。
const CONNECTIONS: usize = 1024;
/// TLS 握手、一个请求的头，最多等多久。
const HANDSHAKE: Duration = Duration::from_secs(10);
/// 一个请求从头读完到回完，最多多久。
const REQUEST: Duration = Duration::from_secs(120);
/// 停发以后，最多再等对方多久。
const LINGER: Duration = Duration::from_secs(10);

/// 对方的地址，每个请求都带着。
#[derive(Clone, Copy)]
pub struct Peer(pub IpAddr);

/// 正在跑的账号服务器，丢掉就关。它自己带着 tokio 运行时，不能在异步代码里丢。
pub struct AccountServer {
    site: Arc<Site>,
    addr: SocketAddr,
    https: bool,
    control: Option<Control>,
    runtime: Option<Runtime>,
}

/// 打开数据目录，开始监听。返回时已经能连了。
pub fn start(config: Config) -> Result<AccountServer, StartError> {
    let tls = config.tls.as_ref().map(acceptor).transpose()?;
    let site = Arc::new(Site::open(&config)?);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("account server")
        .enable_all()
        .build()
        .map_err(|e| StartError::new(format!("起不了线程：{e}")))?;
    let listener = runtime
        .block_on(TcpListener::bind(config.bind))
        .map_err(|e| StartError::new(format!("监听不了 {}：{e}", config.bind)))?;
    let addr = listener.local_addr().map_err(|e| StartError::new(e.to_string()))?;
    let https = tls.is_some();
    let router = http::router(http::App { site: site.clone(), trust_proxy: config.trust_proxy, https, addr });
    runtime.spawn(accept(listener, tls, router));
    let control = runtime.block_on(control::listen(&config.data_dir, site.clone()));
    Ok(AccountServer { site, addr, https, control, runtime: Some(runtime) })
}

impl AccountServer {
    /// 接口根地址，以 `/api/yggdrasil/` 结尾。监听所有网卡时给的是本机回环的地址。
    pub fn api_root(&self) -> String {
        self.site_root() + http::API_ROOT.trim_start_matches('/')
    }

    pub fn site_root(&self) -> String {
        let mut addr = self.addr;
        if addr.ip().is_unspecified() {
            addr.set_ip(if addr.is_ipv4() { IpAddr::from([127, 0, 0, 1]) } else { "::1".parse().unwrap() });
        }
        format!("{}://{addr}/", if self.https { "https" } else { "http" })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn site(&self) -> &Arc<Site> {
        &self.site
    }

    /// 还没装过时，安装向导要填的安装码。
    pub fn setup_code(&self) -> Option<String> {
        self.site.setup_code()
    }
}

impl Drop for AccountServer {
    fn drop(&mut self) {
        // 先删文件，别的程序不会再来连；数据文件还占着，不会删掉下一个服务器的
        self.control = None;
        // 等正在写库的做完，再放开端口和数据文件
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_secs(5));
        }
    }
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn acceptor(files: &TlsFiles) -> Result<TlsAcceptor, StartError> {
    let bad = |path: &std::path::Path, e: String| StartError::new(format!("{}：{e}", path.display()));
    let certs = CertificateDer::pem_file_iter(&files.cert)
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(|e| bad(&files.cert, e.to_string()))?;
    let key = PrivateKeyDer::from_pem_file(&files.key).map_err(|e| bad(&files.key, e.to_string()))?;
    let config = rustls::ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| bad(&files.cert, e.to_string()))?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| bad(&files.cert, e.to_string()))?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

async fn accept(listener: TcpListener, tls: Option<TlsAcceptor>, router: Router) {
    let free = Arc::new(Semaphore::new(CONNECTIONS));
    loop {
        let slot = free.clone().acquire_owned().await.expect("信号量不会关");
        let (stream, peer) = match listener.accept().await {
            Ok(got) => got,
            Err(e) => {
                // 句柄用完之类的，歇一下再接
                eprintln!("账号服务器接不了连接：{e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let (tls, router) = (tls.clone(), router.clone());
        tokio::spawn(async move {
            let _slot = slot;
            let _ = stream.set_nodelay(true);
            connection(stream, tls, router, Peer(peer.ip())).await;
        });
    }
}

async fn connection(stream: TcpStream, tls: Option<TlsAcceptor>, router: Router, peer: Peer) {
    match tls {
        None => serve(stream, router, peer).await,
        Some(tls) => {
            if let Ok(Ok(stream)) = timeout(HANDSHAKE, tls.accept(stream)).await {
                serve(stream, router, peer).await;
            }
        }
    }
}

async fn serve(stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static, router: Router, peer: Peer) {
    let answer = TowerToHyperService::new(router);
    let service = service_fn(move |mut request: Request<Incoming>| {
        request.extensions_mut().insert(peer);
        let answer = answer.call(request);
        async move {
            match timeout(REQUEST, answer).await {
                Ok(done) => done,
                Err(_) => Ok(StatusCode::REQUEST_TIMEOUT.into_response()),
            }
        }
    });
    // 对方断开、发来的不是 HTTP 都会走到错误，不用管
    let _ = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(HANDSHAKE)
        .serve_connection(TokioIo::new(Lingering { stream, until: None }), service)
        .await;
}

/// 关之前先停发，再把对方还在发的读掉。请求体没读就回了（不收的类型、太大）时，
/// 直接关会让系统发 RST，对方连已经发过去的响应也收不到。
struct Lingering<S> {
    stream: S,
    /// 停发以后最多等到什么时候。
    until: Option<Pin<Box<Sleep>>>,
}

impl<S: AsyncRead + Unpin> AsyncRead for Lingering<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncWrite for Lingering<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.until.is_none() {
            ready!(Pin::new(&mut self.stream).poll_shutdown(cx))?;
            self.until = Some(Box::pin(sleep(LINGER)));
        }
        let mut junk = [0; 8192];
        // 一次最多读这么多就让一让，别的连接也要跑
        for _ in 0..32 {
            if self.until.as_mut().is_some_and(|until| until.as_mut().poll(cx).is_ready()) {
                return Poll::Ready(Ok(()));
            }
            let mut buf = ReadBuf::new(&mut junk);
            match ready!(Pin::new(&mut self.stream).poll_read(cx, &mut buf)) {
                Ok(()) if !buf.filled().is_empty() => {}
                // 对方也关了，或者断了
                _ => return Poll::Ready(Ok(())),
            }
        }
        cx.waker().wake_by_ref();
        Poll::Pending
    }

    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[io::IoSlice<'_>]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use rustls::pki_types::ServerName;

    use super::*;
    use crate::site::testing;

    /// 发一段原样的请求，读到对方关连接为止。
    fn talk(mut stream: impl Read + Write, request: &str) -> String {
        stream.write_all(request.as_bytes()).unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    fn config(dir: &testing::TempDir) -> Config {
        testing::put_key(dir.path());
        Config { bind: SocketAddr::from(([127, 0, 0, 1], 0)), ..Config::new(dir.path()) }
    }

    const META: &str = "GET /api/yggdrasil/ HTTP/1.1\r\nHost: localhost:1234\r\nConnection: close\r\n";

    #[test]
    fn proxy_headers_count_only_when_trusted() {
        for trust_proxy in [false, true] {
            let dir = testing::TempDir::new();
            let server = start(Config { trust_proxy, ..config(&dir) }).unwrap();
            let request = format!("{META}X-Forwarded-Proto: https\r\nX-Forwarded-Host: skin.example.com\r\n\r\n");
            let out = talk(std::net::TcpStream::connect(server.local_addr()).unwrap(), &request);
            assert!(out.starts_with("HTTP/1.1 200"), "{out}");
            assert_eq!(out.contains("\"https://skin.example.com/\""), trust_proxy, "{out}");
            assert_eq!(out.contains("\"http://localhost:1234/\""), !trust_proxy, "{out}");
        }
    }

    /// 请求体没读就拒绝时，对方接着发完，照样收得到响应。
    #[test]
    fn early_answer_is_not_lost() {
        let dir = testing::TempDir::new();
        let server = start(config(&dir)).unwrap();
        for _ in 0..20 {
            let mut stream = std::net::TcpStream::connect(server.local_addr()).unwrap();
            let head = "POST /api/yggdrasil/authserver/authenticate HTTP/1.1\r\nHost: a\r\nContent-Type: text/plain\r\nContent-Length: 200000\r\n\r\n";
            stream.write_all(head.as_bytes()).unwrap();
            // 等响应到了再发请求体，这时服务器已经不打算读了
            stream.peek(&mut [0]).unwrap();
            for _ in 0..20 {
                stream.write_all(&[b'a'; 10_000]).unwrap();
            }
            let mut out = String::new();
            stream.read_to_string(&mut out).unwrap();
            assert!(out.starts_with("HTTP/1.1 415"), "{out}");
        }
    }

    #[test]
    fn https() {
        let dir = testing::TempDir::new();
        let made = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
        let tls = TlsFiles { cert: dir.path().join("cert.pem"), key: dir.path().join("key.pem") };
        std::fs::write(&tls.cert, made.cert.pem()).unwrap();
        std::fs::write(&tls.key, made.signing_key.serialize_pem()).unwrap();
        let server = start(Config { tls: Some(tls), ..config(&dir) }).unwrap();
        assert!(server.api_root().starts_with("https://127.0.0.1:"));

        let mut roots = rustls::RootCertStore::empty();
        roots.add(made.cert.der().clone()).unwrap();
        let client = rustls::ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let session = rustls::ClientConnection::new(Arc::new(client), ServerName::try_from("localhost").unwrap()).unwrap();
        let tcp = std::net::TcpStream::connect(server.local_addr()).unwrap();
        let mut tls = rustls::StreamOwned::new(session, tcp);
        tls.write_all(format!("{META}\r\n").as_bytes()).unwrap();
        let mut out = Vec::new();
        // 服务器不发 close_notify 也算读完
        let _ = tls.read_to_end(&mut out);
        let out = String::from_utf8(out).unwrap();
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        assert!(out.contains("\"https://localhost:1234/\""), "{out}");
    }
}

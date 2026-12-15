//! HTTPS for Sapaku Web, so a phone's browser may use the microphone and camera.
//!
//! Browsers only allow the microphone and camera on secure pages. Sapaku Web normally runs
//! over plain HTTP on the LAN (no warning, works everywhere), and offers this HTTPS twin on
//! the next port for calls. There is no certificate authority on a LAN, so the computer
//! makes its own self-signed certificate for its LAN addresses; the phone shows a one-time
//! "not private" warning that the person accepts.

use anyhow::{Context, Result};
use axum::Router;
use axum::extract::ConnectInfo;
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tower::ServiceExt;

/// Marker put on requests that arrived over HTTPS.
#[derive(Clone, Copy)]
pub(crate) struct Secure;

/// Apple refuses TLS certificates valid for more than 825 days.
const VALID_DAYS: i64 = 800;
/// Make a new certificate this long before the old one runs out.
const RENEW_BEFORE_DAYS: i64 = 30;

#[derive(serde::Serialize, serde::Deserialize)]
struct Meta {
    /// Addresses the certificate covers.
    ips: Vec<String>,
    /// Unix seconds when it stops being valid.
    expires: i64,
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Loads the saved certificate, or makes a new one when this computer's LAN addresses are
/// not all covered or it is about to expire (a new one means a new warning on phones).
pub(crate) fn load_or_create(dir: &Path, ips: &[IpAddr], host_name: &str) -> Result<(CertificateDer<'static>, PrivateKeyDer<'static>)> {
    std::fs::create_dir_all(dir)?;
    let (cp, kp, mp) = (dir.join("cert.der"), dir.join("key.der"), dir.join("cert.json"));
    let want: Vec<String> = ips.iter().map(|i| i.to_string()).collect();
    if let (Ok(c), Ok(k), Ok(m)) = (std::fs::read(&cp), std::fs::read(&kp), std::fs::read(&mp))
        && let Ok(meta) = serde_json::from_slice::<Meta>(&m)
        && want.iter().all(|ip| meta.ips.contains(ip))
        && meta.expires - now_secs() > RENEW_BEFORE_DAYS * 86400
    {
        return Ok((CertificateDer::from(c), PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(k))));
    }
    // Keep addresses from before too, so a laptop moving between networks doesn't make
    // phones see the warning again when it comes back.
    let mut all = want;
    if let Ok(m) = std::fs::read(&mp)
        && let Ok(meta) = serde_json::from_slice::<Meta>(&m)
    {
        for ip in meta.ips {
            if !all.contains(&ip) && all.len() < 24 {
                all.push(ip);
            }
        }
    }
    let mut names = all.clone();
    names.push("localhost".into());
    let mut params = rcgen::CertificateParams::new(names).context("sertifikat")?;
    let mut dn = rcgen::DistinguishedName::new();
    let cn: String = format!("Sapaku di komputer {host_name}").chars().take(60).collect();
    dn.push(rcgen::DnType::CommonName, cn);
    dn.push(rcgen::DnType::OrganizationName, "Sapaku");
    params.distinguished_name = dn;
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    let now = time::OffsetDateTime::now_utc();
    params.not_before = now - time::Duration::days(1);
    params.not_after = now + time::Duration::days(VALID_DAYS);
    let key = rcgen::KeyPair::generate().context("kunci sertifikat")?;
    let cert = params.self_signed(&key).context("sertifikat")?;
    let der = cert.der().to_vec();
    let key_der = key.serialize_der();
    std::fs::write(&cp, &der)?;
    std::fs::write(&kp, &key_der)?;
    std::fs::write(&mp, serde_json::to_vec(&Meta { ips: all, expires: now_secs() + VALID_DAYS * 86400 })?)?;
    Ok((CertificateDer::from(der), PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der))))
}

#[allow(deprecated)] // ring provider: no post-quantum key exchange, fine for a LAN page
pub(crate) fn acceptor(cert: CertificateDer<'static>, key: PrivateKeyDer<'static>) -> Result<TlsAcceptor> {
    let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
    let mut cfg = ServerConfig::builder_with_provider(provider).with_safe_default_protocol_versions()?.with_no_client_auth().with_single_cert(vec![cert], key)?;
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(cfg)))
}

/// Serves `app` over TLS until the task is aborted.
pub(crate) async fn serve(listener: tokio::net::TcpListener, acceptor: TlsAcceptor, app: Router) {
    loop {
        let (tcp, addr) = match listener.accept().await {
            Ok(x) => x,
            Err(e) => {
                tracing::debug!("https accept: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let acceptor = acceptor.clone();
        let app = app.clone();
        tokio::spawn(async move {
            // A phone that hasn't accepted the certificate yet just drops the connection.
            let Ok(Ok(tls)) = tokio::time::timeout(Duration::from_secs(10), acceptor.accept(tcp)).await else { return };
            let svc = tower::service_fn(move |mut req: axum::http::Request<hyper::body::Incoming>| {
                req.extensions_mut().insert(ConnectInfo(addr));
                req.extensions_mut().insert(Secure);
                app.clone().oneshot(req)
            });
            let svc = hyper_util::service::TowerToHyperService::new(svc);
            let _ = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new()).serve_connection_with_upgrades(TokioIo::new(tls), svc).await;
        });
    }
}

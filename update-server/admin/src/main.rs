//! Layanan admin untuk daftar "Aplikasi lain" Sapaku.
//! Env: ADMIN_PASSWORD (wajib, min 10 karakter), DATA_DIR (default ./data), PORT (default 8080),
//! COOKIE_SECURE (default 1; isi 0 hanya untuk uji lokal tanpa HTTPS).
use sapaku_discover_admin::{Config, router};
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    let password = std::env::var("ADMIN_PASSWORD").unwrap_or_default();
    if password.chars().count() < 10 {
        eprintln!("ADMIN_PASSWORD wajib diisi (minimal 10 karakter).");
        std::process::exit(2);
    }
    let cfg = Config {
        data_dir: PathBuf::from(std::env::var("DATA_DIR").unwrap_or_else(|_| "./data".into())),
        admin_password: password,
        cookie_secure: std::env::var("COOKIE_SECURE")
            .map(|v| v != "0")
            .unwrap_or(true),
    };
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let app = match router(cfg) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Gagal memulai: {e}");
            std::process::exit(1);
        }
    };
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .expect("bind");
    eprintln!("Sapaku discover admin berjalan di :{port}");
    axum::serve(listener, app).await.expect("serve");
}

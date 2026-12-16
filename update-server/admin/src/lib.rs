//! Admin untuk menu "Aplikasi lain": SQLite + halaman admin (HTML biasa, tanpa JavaScript) +
//! `GET /discover.json` dan `GET /discover/logo/<file>` yang dibaca aplikasi Sapaku.
//!
//! Kontrak discover.json sama dengan versi file statis, jadi aplikasi yang sudah terpasang
//! tetap jalan tanpa rilis baru.

use axum::{
    Router,
    extract::{DefaultBodyLimit, Multipart, Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SESSION_TTL: Duration = Duration::from_secs(12 * 3600);
const MAX_LOGO: usize = 400 * 1024;
const MAX_APPS: i64 = 100;
const FAIL_LIMIT: usize = 8;
const FAIL_WINDOW: Duration = Duration::from_secs(600);

pub struct Config {
    pub data_dir: PathBuf,
    pub admin_password: String,
    pub cookie_secure: bool,
}

struct Inner {
    cfg: Config,
    db: Mutex<Connection>,
    sessions: Mutex<HashMap<String, Instant>>,
    fails: Mutex<Vec<Instant>>,
}

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

pub fn router(cfg: Config) -> Result<Router, String> {
    std::fs::create_dir_all(cfg.data_dir.join("logos")).map_err(|e| format!("DATA_DIR: {e}"))?;
    let db = Connection::open(cfg.data_dir.join("discover.db")).map_err(|e| e.to_string())?;
    db.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE IF NOT EXISTS apps(
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', url TEXT NOT NULL,
           logo TEXT, position INTEGER NOT NULL DEFAULT 0, active INTEGER NOT NULL DEFAULT 1);
         CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )
    .map_err(|e| e.to_string())?;
    let st = AppState(Arc::new(Inner {
        cfg,
        db: Mutex::new(db),
        sessions: Mutex::new(HashMap::new()),
        fails: Mutex::new(Vec::new()),
    }));
    let admin = Router::new()
        .route("/admin", get(admin_home))
        .route("/admin/login", post(login))
        .route("/admin/logout", post(logout))
        .route("/admin/title", post(set_title))
        .route("/admin/apps", post(create_app))
        .route("/admin/apps/{id}", post(update_app))
        .route("/admin/apps/{id}/delete", post(delete_app))
        .route("/admin/apps/{id}/move", post(move_app))
        .layer(DefaultBodyLimit::max(MAX_LOGO + 64 * 1024));
    Ok(Router::new()
        .route("/healthz", get(|| async { "ok\n" }))
        .route("/discover.json", get(discover_json))
        .route("/discover/logo/{file}", get(logo_file))
        .merge(admin)
        .with_state(st))
}

// ---------- util ----------

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn sha(s: &str) -> [u8; 32] {
    Sha256::digest(s.as_bytes()).into()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn csrf_of(token: &str) -> String {
    sha(&format!("csrf:{token}"))
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn new_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn cookie_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';')
        .filter_map(|c| c.trim().strip_prefix("sapaku_admin="))
        .next()
        .map(str::to_string)
}

impl AppState {
    fn session(&self, headers: &HeaderMap) -> Option<String> {
        let t = cookie_token(headers)?;
        let mut s = self.0.sessions.lock().unwrap();
        s.retain(|_, at| at.elapsed() < SESSION_TTL);
        s.contains_key(&t).then_some(t)
    }

    fn title(&self) -> String {
        let db = self.0.db.lock().unwrap();
        db.query_row("SELECT value FROM settings WHERE key='title'", [], |r| {
            r.get(0)
        })
        .unwrap_or_else(|_| "Aplikasi lain dari kami".to_string())
    }

    fn locked(&self) -> bool {
        let mut f = self.0.fails.lock().unwrap();
        f.retain(|t| t.elapsed() < FAIL_WINDOW);
        f.len() >= FAIL_LIMIT
    }
}

fn secure_headers(mut r: Response) -> Response {
    let h = r.headers_mut();
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"),
    );
    r
}

fn redirect(to: &str) -> Response {
    let mut r = StatusCode::SEE_OTHER.into_response();
    r.headers_mut()
        .insert(header::LOCATION, HeaderValue::from_str(to).unwrap());
    secure_headers(r)
}

fn html(status: StatusCode, body: String) -> Response {
    secure_headers((status, Html(body)).into_response())
}

const STYLE: &str = "body{font:15px/1.5 system-ui,sans-serif;background:#f4f5f7;color:#0f172a;margin:0}main{max-width:860px;margin:0 auto;padding:24px 16px 60px}h1{font-size:24px;margin:0 0 4px}h2{font-size:17px;margin:28px 0 10px}p.s{color:#475569;margin:0 0 18px}.card{background:#fff;border-radius:14px;padding:16px;margin:0 0 12px;box-shadow:0 1px 3px rgba(15,23,42,.08)}.card.off{opacity:.65}label{display:block;font-size:12.5px;font-weight:700;color:#475569;margin:10px 0 4px}input[type=text],input[type=url],input[type=password],textarea{width:100%;box-sizing:border-box;padding:9px 11px;border:1px solid #cbd5e1;border-radius:9px;font:inherit}textarea{min-height:60px}button{font:inherit;font-weight:700;border:0;border-radius:9px;padding:9px 16px;background:#0f766e;color:#fff;cursor:pointer}button.g{background:#e2e8f0;color:#0f172a}button.d{background:#fee2e2;color:#b91c1c}.row{display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-top:12px}.row form{display:flex;gap:8px;align-items:center;margin:0}.logo{width:56px;height:56px;border-radius:14px;object-fit:cover;background:#ccfbf1}.top{display:flex;justify-content:space-between;align-items:center;gap:12px}.err{background:#fee2e2;color:#b91c1c;padding:10px 14px;border-radius:10px;margin:0 0 14px}.hd{display:flex;gap:14px;align-items:center}.chk{display:flex;gap:8px;align-items:center;margin:12px 0 0;font-weight:600}.chk input{width:auto}small{color:#64748b}";

fn page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"id\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"robots\" content=\"noindex\"><title>{}</title><style>{STYLE}</style></head><body><main>{body}</main></body></html>",
        esc(title)
    )
}

fn login_page(err: Option<&str>) -> String {
    let e = err
        .map(|m| format!("<p class=\"err\" role=\"alert\">{}</p>", esc(m)))
        .unwrap_or_default();
    page(
        "Masuk admin",
        &format!(
            "<h1>Admin Aplikasi lain</h1><p class=\"s\">Sapaku</p>{e}<form class=\"card\" method=\"post\" action=\"/admin/login\"><label for=\"p\">Sandi admin</label><input id=\"p\" type=\"password\" name=\"password\" autocomplete=\"current-password\" required autofocus><div class=\"row\"><button type=\"submit\">Masuk</button></div></form>"
        ),
    )
}

// ---------- publik ----------

async fn discover_json(State(st): State<AppState>) -> Response {
    let title = st.title();
    let apps: Vec<serde_json::Value> = {
        let db = st.0.db.lock().unwrap();
        let mut q = db
            .prepare(
                "SELECT id,name,description,url,logo FROM apps WHERE active=1 ORDER BY position,id",
            )
            .unwrap();
        q.query_map([], |r| {
            let logo: Option<String> = r.get(4)?;
            let mut o = serde_json::json!({
                "id": r.get::<_, i64>(0)?.to_string(),
                "name": r.get::<_, String>(1)?,
                "description": r.get::<_, String>(2)?,
                "url": r.get::<_, String>(3)?,
            });
            if let Some(l) = logo {
                o["logo"] = format!("discover/logo/{l}").into();
            }
            Ok(o)
        })
        .unwrap()
        .filter_map(Result::ok)
        .collect()
    };
    let body = serde_json::json!({ "version": 1, "title": title, "apps": apps }).to_string();
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-cache"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        ],
        body,
    )
        .into_response()
}

fn logo_ct(file: &str) -> Option<&'static str> {
    let (stem, ext) = file.rsplit_once('.')?;
    if stem.is_empty() || !stem.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    match ext {
        "png" => Some("image/png"),
        "jpg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

async fn logo_file(State(st): State<AppState>, Path(file): Path<String>) -> Response {
    let Some(ct) = logo_ct(&file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(st.0.cfg.data_dir.join("logos").join(&file)).await {
        Ok(b) => (
            [
                (header::CONTENT_TYPE, ct),
                (header::CACHE_CONTROL, "public, max-age=86400"),
                (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            b,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---------- login ----------

async fn login(State(st): State<AppState>, body: String) -> Response {
    if st.locked() {
        return html(
            StatusCode::TOO_MANY_REQUESTS,
            login_page(Some(
                "Terlalu banyak percobaan. Coba lagi beberapa menit lagi.",
            )),
        );
    }
    let given = form_value(&body, "password").unwrap_or_default();
    if !ct_eq(&sha(&given), &sha(&st.0.cfg.admin_password)) {
        st.0.fails.lock().unwrap().push(Instant::now());
        tokio::time::sleep(Duration::from_millis(800)).await;
        return html(StatusCode::UNAUTHORIZED, login_page(Some("Sandi salah.")));
    }
    let token = new_token();
    st.0.sessions
        .lock()
        .unwrap()
        .insert(token.clone(), Instant::now());
    let secure = if st.0.cfg.cookie_secure {
        "; Secure"
    } else {
        ""
    };
    let mut r = redirect("/admin");
    r.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&format!(
            "sapaku_admin={token}; HttpOnly; SameSite=Strict; Path=/admin; Max-Age=43200{secure}"
        ))
        .unwrap(),
    );
    r
}

/// Ambil satu nilai dari body application/x-www-form-urlencoded.
fn form_value(body: &str, key: &str) -> Option<String> {
    body.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| url_decode(v))
    })
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match std::str::from_utf8(&b[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn logout(State(st): State<AppState>, headers: HeaderMap, body: String) -> Response {
    if let Some(t) = st.session(&headers) {
        if form_value(&body, "csrf")
            .as_deref()
            .is_some_and(|c| ct_eq(c.as_bytes(), csrf_of(&t).as_bytes()))
        {
            st.0.sessions.lock().unwrap().remove(&t);
        }
    }
    let mut r = redirect("/admin");
    r.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_static(
            "sapaku_admin=; HttpOnly; SameSite=Strict; Path=/admin; Max-Age=0",
        ),
    );
    r
}

// ---------- halaman admin ----------

struct Row {
    id: i64,
    name: String,
    description: String,
    url: String,
    logo: Option<String>,
    active: bool,
}

fn rows(st: &AppState) -> Vec<Row> {
    let db = st.0.db.lock().unwrap();
    let mut q = db
        .prepare("SELECT id,name,description,url,logo,active FROM apps ORDER BY position,id")
        .unwrap();
    q.query_map([], |r| {
        Ok(Row {
            id: r.get(0)?,
            name: r.get(1)?,
            description: r.get(2)?,
            url: r.get(3)?,
            logo: r.get(4)?,
            active: r.get::<_, i64>(5)? != 0,
        })
    })
    .unwrap()
    .filter_map(Result::ok)
    .collect()
}

fn dashboard(st: &AppState, token: &str, err: Option<&str>) -> String {
    let csrf = csrf_of(token);
    let hidden = format!("<input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">");
    let e = err
        .map(|m| format!("<p class=\"err\" role=\"alert\">{}</p>", esc(m)))
        .unwrap_or_default();
    let list = rows(st);
    let mut cards = String::new();
    for (i, a) in list.iter().enumerate() {
        let logo = match &a.logo {
            Some(l) => format!(
                "<img class=\"logo\" src=\"/discover/logo/{}\" alt=\"\">",
                esc(l)
            ),
            None => format!(
                "<span class=\"logo hd\" style=\"justify-content:center;font-weight:800;color:#0f766e;font-size:22px\">{}</span>",
                esc(&a
                    .name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_default())
            ),
        };
        let mv = |dir: &str, label: &str, disabled: bool| {
            format!(
                "<form method=\"post\" action=\"/admin/apps/{}/move\">{hidden}<input type=\"hidden\" name=\"dir\" value=\"{dir}\"><button class=\"g\" type=\"submit\"{}>{label}</button></form>",
                a.id,
                if disabled { " disabled" } else { "" }
            )
        };
        cards.push_str(&format!(
            "<div class=\"card{off}\"><div class=\"hd\">{logo}<div><b>{name}</b><br><small>{status} · {url}</small></div></div>\
<form method=\"post\" action=\"/admin/apps/{id}\" enctype=\"multipart/form-data\">{hidden}\
<label>Nama</label><input type=\"text\" name=\"name\" maxlength=\"80\" required value=\"{name}\">\
<label>Deskripsi singkat</label><textarea name=\"description\" maxlength=\"200\">{desc}</textarea>\
<label>Tautan (harus https://)</label><input type=\"url\" name=\"url\" maxlength=\"500\" required value=\"{url}\">\
<label>Logo baru (PNG, JPG, atau WebP, maks 400 KB, sebaiknya persegi)</label><input type=\"file\" name=\"logo\" accept=\"image/png,image/jpeg,image/webp\">\
{rm}<label class=\"chk\"><input type=\"checkbox\" name=\"active\" value=\"1\"{chk}> Tampilkan di aplikasi</label>\
<div class=\"row\"><button type=\"submit\">Simpan</button></div></form>\
<div class=\"row\">{up}{down}<form method=\"post\" action=\"/admin/apps/{id}/delete\">{hidden}<label class=\"chk\" style=\"margin:0 8px 0 0\"><input type=\"checkbox\" required> Ya, hapus</label><button class=\"d\" type=\"submit\">Hapus</button></form></div></div>",
            off = if a.active { "" } else { " off" },
            id = a.id,
            name = esc(&a.name),
            desc = esc(&a.description),
            url = esc(&a.url),
            status = if a.active { "tampil" } else { "disembunyikan" },
            chk = if a.active { " checked" } else { "" },
            rm = if a.logo.is_some() { "<label class=\"chk\"><input type=\"checkbox\" name=\"remove_logo\" value=\"1\"> Hapus logo (tampil huruf pertama)</label>" } else { "" },
            up = mv("up", "↑ Naik", i == 0),
            down = mv("down", "↓ Turun", i + 1 == list.len()),
        ));
    }
    if cards.is_empty() {
        cards.push_str("<p class=\"s\">Belum ada aplikasi. Tambahkan di bawah.</p>");
    }
    let body = format!(
        "<div class=\"top\"><div><h1>Admin Aplikasi lain</h1><p class=\"s\">Perubahan langsung tampil di aplikasi Sapaku saat menu dibuka.</p></div><form method=\"post\" action=\"/admin/logout\">{hidden}<button class=\"g\" type=\"submit\">Keluar</button></form></div>{e}\
<h2>Judul menu</h2><form class=\"card\" method=\"post\" action=\"/admin/title\">{hidden}<label>Judul</label><input type=\"text\" name=\"title\" maxlength=\"80\" required value=\"{title}\"><div class=\"row\"><button type=\"submit\">Simpan judul</button></div></form>\
<h2>Daftar aplikasi ({n})</h2>{cards}\
<h2>Tambah aplikasi</h2><form class=\"card\" method=\"post\" action=\"/admin/apps\" enctype=\"multipart/form-data\">{hidden}\
<label>Nama</label><input type=\"text\" name=\"name\" maxlength=\"80\" required>\
<label>Deskripsi singkat</label><textarea name=\"description\" maxlength=\"200\"></textarea>\
<label>Tautan (harus https://)</label><input type=\"url\" name=\"url\" maxlength=\"500\" required placeholder=\"https://\">\
<label>Logo (PNG, JPG, atau WebP, maks 400 KB, sebaiknya persegi)</label><input type=\"file\" name=\"logo\" accept=\"image/png,image/jpeg,image/webp\">\
<label class=\"chk\"><input type=\"checkbox\" name=\"active\" value=\"1\" checked> Tampilkan di aplikasi</label>\
<div class=\"row\"><button type=\"submit\">Tambah</button></div></form>",
        title = esc(&st.title()),
        n = list.len(),
    );
    page("Admin Aplikasi lain", &body)
}

async fn admin_home(State(st): State<AppState>, headers: HeaderMap) -> Response {
    match st.session(&headers) {
        Some(t) => html(StatusCode::OK, dashboard(&st, &t, None)),
        None => html(StatusCode::OK, login_page(None)),
    }
}

// ---------- ubah data ----------

#[derive(Default)]
struct Form {
    csrf: String,
    name: String,
    description: String,
    url: String,
    active: bool,
    remove_logo: bool,
    logo: Option<Vec<u8>>,
}

async fn read_form(mut mp: Multipart) -> Result<Form, String> {
    let mut f = Form::default();
    while let Some(field) = mp
        .next_field()
        .await
        .map_err(|_| "Formulir tidak valid atau terlalu besar.".to_string())?
    {
        let name = field.name().unwrap_or("").to_string();
        if name == "logo" {
            let b = field
                .bytes()
                .await
                .map_err(|_| "Logo terlalu besar (maks 400 KB).".to_string())?;
            if !b.is_empty() {
                f.logo = Some(b.to_vec());
            }
            continue;
        }
        let v = field
            .text()
            .await
            .map_err(|_| "Formulir tidak valid.".to_string())?;
        match name.as_str() {
            "csrf" => f.csrf = v,
            "name" => f.name = v.trim().to_string(),
            "description" => f.description = v.trim().to_string(),
            "url" => f.url = v.trim().to_string(),
            "active" => f.active = v == "1",
            "remove_logo" => f.remove_logo = v == "1",
            _ => {}
        }
    }
    Ok(f)
}

fn validate(f: &Form) -> Result<(), String> {
    let n = f.name.chars().count();
    if n == 0 || n > 80 {
        return Err("Nama wajib diisi (maks 80 karakter).".into());
    }
    if f.description.chars().count() > 200 {
        return Err("Deskripsi maksimal 200 karakter.".into());
    }
    let ok_url = f.url.len() <= 500
        && f.url.starts_with("https://")
        && f.url.len() > "https://".len()
        && !f
            .url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '<' || c == '>');
    if !ok_url {
        return Err("Tautan harus diawali https:// dan tidak boleh berisi spasi.".into());
    }
    Ok(())
}

fn logo_ext(b: &[u8]) -> Option<&'static str> {
    if b.len() > MAX_LOGO {
        return None;
    }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Simpan logo baru, kembalikan nama file.
async fn save_logo(st: &AppState, b: &[u8]) -> Result<String, String> {
    let ext = logo_ext(b).ok_or("Logo harus PNG, JPG, atau WebP dan maksimal 400 KB.")?;
    let name = format!("{}.{ext}", uuid::Uuid::new_v4());
    tokio::fs::write(st.0.cfg.data_dir.join("logos").join(&name), b)
        .await
        .map_err(|e| format!("Gagal menyimpan logo: {e}"))?;
    Ok(name)
}

async fn drop_logo(st: &AppState, name: &str) {
    if logo_ct(name).is_some() {
        let _ = tokio::fs::remove_file(st.0.cfg.data_dir.join("logos").join(name)).await;
    }
}

/// Pastikan sesi sah dan token CSRF cocok.
fn authed(st: &AppState, headers: &HeaderMap, csrf: &str) -> Result<String, Response> {
    let Some(t) = st.session(headers) else {
        return Err(redirect("/admin"));
    };
    if !ct_eq(csrf.as_bytes(), csrf_of(&t).as_bytes()) {
        return Err(html(
            StatusCode::FORBIDDEN,
            page(
                "Ditolak",
                "<p class=\"err\">Token tidak cocok. Muat ulang halaman admin lalu coba lagi.</p><p><a href=\"/admin\">Kembali</a></p>",
            ),
        ));
    }
    Ok(t)
}

fn fail(st: &AppState, token: &str, msg: &str) -> Response {
    html(StatusCode::BAD_REQUEST, dashboard(st, token, Some(msg)))
}

async fn create_app(State(st): State<AppState>, headers: HeaderMap, mp: Multipart) -> Response {
    let f = match read_form(mp).await {
        Ok(f) => f,
        Err(e) => {
            return match st.session(&headers) {
                Some(t) => fail(&st, &t, &e),
                None => redirect("/admin"),
            };
        }
    };
    let t = match authed(&st, &headers, &f.csrf) {
        Ok(t) => t,
        Err(r) => return r,
    };
    if let Err(e) = validate(&f) {
        return fail(&st, &t, &e);
    }
    let count: i64 =
        st.0.db
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM apps", [], |r| r.get(0))
            .unwrap_or(0);
    if count >= MAX_APPS {
        return fail(&st, &t, "Sudah mencapai batas 100 aplikasi.");
    }
    let logo = match &f.logo {
        Some(b) => match save_logo(&st, b).await {
            Ok(n) => Some(n),
            Err(e) => return fail(&st, &t, &e),
        },
        None => None,
    };
    st.0.db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO apps(name,description,url,logo,position,active) VALUES(?1,?2,?3,?4,(SELECT COALESCE(MAX(position),0)+1 FROM apps),?5)",
            params![f.name, f.description, f.url, logo, f.active as i64],
        )
        .ok();
    redirect("/admin")
}

async fn update_app(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    mp: Multipart,
) -> Response {
    let f = match read_form(mp).await {
        Ok(f) => f,
        Err(e) => {
            return match st.session(&headers) {
                Some(t) => fail(&st, &t, &e),
                None => redirect("/admin"),
            };
        }
    };
    let t = match authed(&st, &headers, &f.csrf) {
        Ok(t) => t,
        Err(r) => return r,
    };
    if let Err(e) = validate(&f) {
        return fail(&st, &t, &e);
    }
    let old: Option<Option<String>> =
        st.0.db
            .lock()
            .unwrap()
            .query_row("SELECT logo FROM apps WHERE id=?1", [id], |r| r.get(0))
            .ok();
    let Some(old_logo) = old else {
        return fail(&st, &t, "Aplikasi tidak ditemukan.");
    };
    let mut new_logo = old_logo.clone();
    if let Some(b) = &f.logo {
        match save_logo(&st, b).await {
            Ok(n) => new_logo = Some(n),
            Err(e) => return fail(&st, &t, &e),
        }
    } else if f.remove_logo {
        new_logo = None;
    }
    st.0.db
        .lock()
        .unwrap()
        .execute(
            "UPDATE apps SET name=?1,description=?2,url=?3,logo=?4,active=?5 WHERE id=?6",
            params![f.name, f.description, f.url, new_logo, f.active as i64, id],
        )
        .ok();
    if let Some(o) = old_logo {
        if new_logo.as_deref() != Some(o.as_str()) {
            drop_logo(&st, &o).await;
        }
    }
    redirect("/admin")
}

async fn simple_form(body: &str) -> (String, Option<String>) {
    (
        form_value(body, "csrf").unwrap_or_default(),
        form_value(body, "dir").or_else(|| form_value(body, "title")),
    )
}

async fn delete_app(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: String,
) -> Response {
    let (csrf, _) = simple_form(&body).await;
    if let Err(r) = authed(&st, &headers, &csrf) {
        return r;
    }
    let logo: Option<Option<String>> =
        st.0.db
            .lock()
            .unwrap()
            .query_row("SELECT logo FROM apps WHERE id=?1", [id], |r| r.get(0))
            .ok();
    st.0.db
        .lock()
        .unwrap()
        .execute("DELETE FROM apps WHERE id=?1", [id])
        .ok();
    if let Some(Some(l)) = logo {
        drop_logo(&st, &l).await;
    }
    redirect("/admin")
}

async fn move_app(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: String,
) -> Response {
    let (csrf, dir) = simple_form(&body).await;
    if let Err(r) = authed(&st, &headers, &csrf) {
        return r;
    }
    let db = st.0.db.lock().unwrap();
    let mut ids: Vec<i64> = db
        .prepare("SELECT id FROM apps ORDER BY position,id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    if let Some(i) = ids.iter().position(|x| *x == id) {
        match dir.as_deref() {
            Some("up") if i > 0 => ids.swap(i, i - 1),
            Some("down") if i + 1 < ids.len() => ids.swap(i, i + 1),
            _ => {}
        }
        for (pos, aid) in ids.iter().enumerate() {
            db.execute(
                "UPDATE apps SET position=?1 WHERE id=?2",
                params![pos as i64, aid],
            )
            .ok();
        }
    }
    redirect("/admin")
}

async fn set_title(State(st): State<AppState>, headers: HeaderMap, body: String) -> Response {
    let (csrf, title) = simple_form(&body).await;
    let t = match authed(&st, &headers, &csrf) {
        Ok(t) => t,
        Err(r) => return r,
    };
    let title = title.unwrap_or_default().trim().to_string();
    if title.is_empty() || title.chars().count() > 80 {
        return fail(&st, &t, "Judul wajib diisi (maks 80 karakter).");
    }
    st.0.db.lock().unwrap().execute("INSERT INTO settings(key,value) VALUES('title',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [title]).ok();
    redirect("/admin")
}

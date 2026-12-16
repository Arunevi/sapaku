use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use sapaku_discover_admin::{Config, router};
use tower::ServiceExt;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\x9cc\xf8\xff\xff?\0\x05\xfe\x02\xfe\xa7\x9a\xa0\xa0\0\0\0\0IEND\xaeB`\x82";
const PW: &str = "sandi-rahasia-123";

struct T {
    app: Router,
    dir: tempfile::TempDir,
}

fn setup() -> T {
    let dir = tempfile::tempdir().unwrap();
    let app = router(Config {
        data_dir: dir.path().to_path_buf(),
        admin_password: PW.into(),
        cookie_secure: false,
    })
    .unwrap();
    T { app, dir }
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let r = app.clone().oneshot(req).await.unwrap();
    let (p, b) = r.into_parts();
    (
        p.status,
        p.headers,
        b.collect().await.unwrap().to_bytes().to_vec(),
    )
}

async fn get(
    app: &Router,
    uri: &str,
    cookie: Option<&str>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut r = Request::get(uri);
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    send(app, r.body(Body::empty()).unwrap()).await
}

async fn login(app: &Router, pw: &str) -> (StatusCode, Option<String>) {
    let (s, h, _) = send(
        app,
        Request::post("/admin/login")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(format!("password={pw}")))
            .unwrap(),
    )
    .await;
    let c = h
        .get(header::SET_COOKIE)
        .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_string());
    (s, c)
}

async fn csrf(app: &Router, cookie: &str) -> String {
    let (_, _, b) = get(app, "/admin", Some(cookie)).await;
    let t = String::from_utf8(b).unwrap();
    let i = t.find("name=\"csrf\" value=\"").expect("csrf") + 19;
    t[i..i + 64].to_string()
}

fn multipart(fields: &[(&str, &str)], logo: Option<&[u8]>) -> (String, Vec<u8>) {
    let b = "XBOUNDARYX";
    let mut out = Vec::new();
    for (k, v) in fields {
        out.extend(
            format!("--{b}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n")
                .as_bytes(),
        );
    }
    if let Some(l) = logo {
        out.extend(format!("--{b}\r\nContent-Disposition: form-data; name=\"logo\"; filename=\"l.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
        out.extend(l);
        out.extend(b"\r\n");
    }
    out.extend(format!("--{b}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={b}"), out)
}

async fn post_mp(
    app: &Router,
    uri: &str,
    cookie: &str,
    fields: &[(&str, &str)],
    logo: Option<&[u8]>,
) -> (StatusCode, Vec<u8>) {
    let (ct, body) = multipart(fields, logo);
    let (s, _, b) = send(
        app,
        Request::post(uri)
            .header(header::CONTENT_TYPE, ct)
            .header(header::COOKIE, cookie)
            .body(Body::from(body))
            .unwrap(),
    )
    .await;
    (s, b)
}

async fn post_form(app: &Router, uri: &str, cookie: &str, body: String) -> StatusCode {
    send(
        app,
        Request::post(uri)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::COOKIE, cookie)
            .body(Body::from(body))
            .unwrap(),
    )
    .await
    .0
}

async fn feed(app: &Router) -> serde_json::Value {
    let (s, h, b) = get(app, "/discover.json", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get("access-control-allow-origin").unwrap(), "*");
    assert_eq!(h.get("cache-control").unwrap(), "no-cache");
    serde_json::from_slice(&b).unwrap()
}

#[tokio::test]
async fn kosong_secara_default() {
    let t = setup();
    let j = feed(&t.app).await;
    assert_eq!(j["version"], 1);
    assert_eq!(j["apps"].as_array().unwrap().len(), 0);
    assert_eq!(get(&t.app, "/healthz", None).await.0, StatusCode::OK);
}

#[tokio::test]
async fn login_dan_akses() {
    let t = setup();
    // tanpa login: hanya form masuk, dan aksi ubah ditolak
    let (_, _, b) = get(&t.app, "/admin", None).await;
    assert!(String::from_utf8(b).unwrap().contains("Sandi admin"));
    let (ct, body) = multipart(
        &[("csrf", "x"), ("name", "A"), ("url", "https://a.id")],
        None,
    );
    let (s, ..) = send(
        &t.app,
        Request::post("/admin/apps")
            .header(header::CONTENT_TYPE, ct)
            .body(Body::from(body))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(feed(&t.app).await["apps"].as_array().unwrap().len(), 0);
    // sandi salah
    assert_eq!(login(&t.app, "salah").await.0, StatusCode::UNAUTHORIZED);
    // sandi benar
    let (s, c) = login(&t.app, PW).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let c = c.unwrap();
    let (_, h, b) = get(&t.app, "/admin", Some(&c)).await;
    assert!(String::from_utf8(b).unwrap().contains("Tambah aplikasi"));
    assert!(h.get("content-security-policy").is_some());
}

#[tokio::test]
async fn tambah_ubah_urut_hapus() {
    let t = setup();
    let c = login(&t.app, PW).await.1.unwrap();
    let tok = csrf(&t.app, &c).await;
    // csrf salah ditolak
    let (s, _) = post_mp(
        &t.app,
        "/admin/apps",
        &c,
        &[("csrf", "salah"), ("name", "A"), ("url", "https://a.id")],
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // tambah dengan logo
    let (s, _) = post_mp(
        &t.app,
        "/admin/apps",
        &c,
        &[
            ("csrf", &tok),
            ("name", "Sekolahku"),
            ("description", "Absensi sekolah"),
            ("url", "https://contoh.site/sekolah"),
            ("active", "1"),
        ],
        Some(PNG),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, _) = post_mp(
        &t.app,
        "/admin/apps",
        &c,
        &[
            ("csrf", &tok),
            ("name", "Warga RT/RW"),
            ("url", "https://contoh.site/rtrw"),
            ("active", "1"),
        ],
        None,
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, _) = post_mp(
        &t.app,
        "/admin/apps",
        &c,
        &[
            ("csrf", &tok),
            ("name", "Tersembunyi"),
            ("url", "https://contoh.site/x"),
        ],
        None,
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);

    let j = feed(&t.app).await;
    let apps = j["apps"].as_array().unwrap();
    assert_eq!(apps.len(), 2, "yang tidak aktif tidak tampil");
    assert_eq!(apps[0]["name"], "Sekolahku");
    assert_eq!(apps[1]["name"], "Warga RT/RW");
    assert!(apps[1].get("logo").is_none());
    let logo = apps[0]["logo"].as_str().unwrap().to_string();
    assert!(logo.starts_with("discover/logo/") && logo.ends_with(".png"));
    let (s, h, b) = get(&t.app, &format!("/{logo}"), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get("content-type").unwrap(), "image/png");
    assert_eq!(b, PNG);

    // urutan: turunkan Sekolahku
    let id0 = apps[0]["id"].as_str().unwrap().to_string();
    assert_eq!(
        post_form(
            &t.app,
            &format!("/admin/apps/{id0}/move"),
            &c,
            format!("csrf={tok}&dir=down")
        )
        .await,
        StatusCode::SEE_OTHER
    );
    let j = feed(&t.app).await;
    assert_eq!(j["apps"][0]["name"], "Warga RT/RW");
    assert_eq!(j["apps"][1]["name"], "Sekolahku");

    // ubah: ganti nama, hapus logo
    let (s, _) = post_mp(
        &t.app,
        &format!("/admin/apps/{id0}"),
        &c,
        &[
            ("csrf", &tok),
            ("name", "Sekolahku 2"),
            ("description", ""),
            ("url", "https://contoh.site/s2"),
            ("active", "1"),
            ("remove_logo", "1"),
        ],
        None,
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let j = feed(&t.app).await;
    assert_eq!(j["apps"][1]["name"], "Sekolahku 2");
    assert!(j["apps"][1].get("logo").is_none());
    assert_eq!(
        get(&t.app, &format!("/{logo}"), None).await.0,
        StatusCode::NOT_FOUND,
        "file logo lama ikut terhapus"
    );
    assert_eq!(
        std::fs::read_dir(t.dir.path().join("logos"))
            .unwrap()
            .count(),
        0
    );

    // sembunyikan lewat ubah (tanpa active), lalu hapus
    let (s, _) = post_mp(
        &t.app,
        &format!("/admin/apps/{id0}"),
        &c,
        &[
            ("csrf", &tok),
            ("name", "Sekolahku 2"),
            ("url", "https://contoh.site/s2"),
        ],
        None,
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(feed(&t.app).await["apps"].as_array().unwrap().len(), 1);
    assert_eq!(
        post_form(
            &t.app,
            &format!("/admin/apps/{id0}/delete"),
            &c,
            format!("csrf={tok}")
        )
        .await,
        StatusCode::SEE_OTHER
    );
    let (_, _, b) = get(&t.app, "/admin", Some(&c)).await;
    assert!(!String::from_utf8(b).unwrap().contains("Sekolahku 2"));
}

#[tokio::test]
async fn validasi_dan_keamanan() {
    let t = setup();
    let c = login(&t.app, PW).await.1.unwrap();
    let tok = csrf(&t.app, &c).await;
    for bad in [
        "http://a.id",
        "javascript:alert(1)",
        "https://",
        "https://a b.id",
        "ftp://a.id",
    ] {
        let (s, b) = post_mp(
            &t.app,
            "/admin/apps",
            &c,
            &[("csrf", &tok), ("name", "X"), ("url", bad), ("active", "1")],
            None,
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}");
        assert!(String::from_utf8(b).unwrap().contains("https://"));
    }
    let (s, _) = post_mp(
        &t.app,
        "/admin/apps",
        &c,
        &[("csrf", &tok), ("name", ""), ("url", "https://a.id")],
        None,
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // logo palsu (bukan gambar) dan terlalu besar
    let (s, _) = post_mp(
        &t.app,
        "/admin/apps",
        &c,
        &[("csrf", &tok), ("name", "X"), ("url", "https://a.id")],
        Some(b"<svg onload=alert(1)>"),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let mut big = PNG.to_vec();
    big.resize(500 * 1024, 0);
    let (s, _) = post_mp(
        &t.app,
        "/admin/apps",
        &c,
        &[("csrf", &tok), ("name", "X"), ("url", "https://a.id")],
        Some(&big),
    )
    .await;
    assert!(
        s == StatusCode::BAD_REQUEST || s == StatusCode::PAYLOAD_TOO_LARGE,
        "{s}"
    );
    assert_eq!(feed(&t.app).await["apps"].as_array().unwrap().len(), 0);
    // XSS: nama berisi HTML di-escape di halaman admin
    let (s, _) = post_mp(
        &t.app,
        "/admin/apps",
        &c,
        &[
            ("csrf", &tok),
            ("name", "<script>alert(1)</script>"),
            ("url", "https://a.id"),
            ("active", "1"),
        ],
        None,
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (_, _, b) = get(&t.app, "/admin", Some(&c)).await;
    let h = String::from_utf8(b).unwrap();
    assert!(!h.contains("<script>alert(1)</script>") && h.contains("&lt;script&gt;"));
    // path traversal / nama file aneh pada logo
    for p in [
        "/discover/logo/..%2F..%2Fdiscover.db",
        "/discover/logo/x.png",
        "/discover/logo/a.svg",
        "/discover/logo/.png",
    ] {
        assert_eq!(get(&t.app, p, None).await.0, StatusCode::NOT_FOUND, "{p}");
    }
}

#[tokio::test]
async fn sesi_dan_logout_dan_kunci() {
    let t = setup();
    let c = login(&t.app, PW).await.1.unwrap();
    let tok = csrf(&t.app, &c).await;
    assert_eq!(
        post_form(&t.app, "/admin/logout", &c, format!("csrf={tok}")).await,
        StatusCode::SEE_OTHER
    );
    let (_, _, b) = get(&t.app, "/admin", Some(&c)).await;
    assert!(
        String::from_utf8(b).unwrap().contains("Sandi admin"),
        "sesi lama tidak berlaku setelah keluar"
    );
    // kunci setelah terlalu banyak sandi salah (sandi benar pun ditolak sementara)
    for _ in 0..8 {
        assert_eq!(login(&t.app, "salah").await.0, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(login(&t.app, PW).await.0, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn judul_dan_data_bertahan() {
    let t = setup();
    let c = login(&t.app, PW).await.1.unwrap();
    let tok = csrf(&t.app, &c).await;
    assert_eq!(
        post_form(
            &t.app,
            "/admin/title",
            &c,
            format!("csrf={tok}&title=Aplikasi+RT%2FRW+%26+Sekolah")
        )
        .await,
        StatusCode::SEE_OTHER
    );
    assert_eq!(feed(&t.app).await["title"], "Aplikasi RT/RW & Sekolah");
    post_mp(
        &t.app,
        "/admin/apps",
        &c,
        &[
            ("csrf", &tok),
            ("name", "A"),
            ("url", "https://a.id"),
            ("active", "1"),
        ],
        None,
    )
    .await;
    // dibuka ulang dari berkas yang sama = data masih ada
    let again = router(Config {
        data_dir: t.dir.path().to_path_buf(),
        admin_password: PW.into(),
        cookie_secure: false,
    })
    .unwrap();
    let j = feed(&again).await;
    assert_eq!(j["title"], "Aplikasi RT/RW & Sekolah");
    assert_eq!(j["apps"][0]["name"], "A");
}

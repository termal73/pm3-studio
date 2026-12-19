use super::webdav::{self, WebDav, parse_propfind, parse_url};
use super::*;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pm3-sync-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn lf(hash: &str) -> LocalFile {
    LocalFile { size: hash.len() as u64, mtime: "1".into(), hash: hash.into() }
}
fn rf(rel: &str, stamp: &str, size: u64) -> RemoteFile {
    RemoteFile { rel: rel.into(), size, stamp: stamp.into() }
}
fn st(hash: &str, stamp: &str, size: u64) -> FileState {
    FileState { hash: hash.into(), size, mtime: "1".into(), stamp: stamp.into() }
}

#[test]
fn planner_scenarios() {
    let k = |s: &str| format!("dumps/{s}");
    let mut local = BTreeMap::new();
    let mut remote = BTreeMap::new();
    let mut state = State::default();
    // Sin cambios.
    local.insert(k("same.bin"), lf("aa"));
    remote.insert(k("same.bin"), rf(&k("same.bin"), "s1", 2));
    state.files.insert(k("same.bin"), st("aa", "s1", 2));
    // Nuevo aquí / allí.
    local.insert(k("new-local.bin"), lf("bb"));
    remote.insert(k("new-remote.bin"), rf(&k("new-remote.bin"), "s2", 2));
    // Cambiado aquí / allí.
    local.insert(k("chg-local.bin"), lf("c2"));
    remote.insert(k("chg-local.bin"), rf(&k("chg-local.bin"), "s3", 2));
    state.files.insert(k("chg-local.bin"), st("c1", "s3", 2));
    local.insert(k("chg-remote.bin"), lf("d1"));
    remote.insert(k("chg-remote.bin"), rf(&k("chg-remote.bin"), "s4b", 2));
    state.files.insert(k("chg-remote.bin"), st("d1", "s4", 2));
    // Cambiado en los dos.
    local.insert(k("both.bin"), lf("e2"));
    remote.insert(k("both.bin"), rf(&k("both.bin"), "s5b", 9));
    state.files.insert(k("both.bin"), st("e1", "s5", 2));
    // Borrado allí (sin cambios aquí) / borrado aquí.
    local.insert(k("del-remote.bin"), lf("f1"));
    state.files.insert(k("del-remote.bin"), st("f1", "s6", 2));
    remote.insert(k("del-local.bin"), rf(&k("del-local.bin"), "s7", 2));
    state.files.insert(k("del-local.bin"), st("g1", "s7", 2));
    // Borrado allí pero editado aquí: gana la edición.
    local.insert(k("edit-vs-del.bin"), lf("h2"));
    state.files.insert(k("edit-vs-del.bin"), st("h1", "s8", 2));
    // Ya no está en ningún lado.
    state.files.insert(k("gone.bin"), st("i1", "s9", 2));
    let acts = plan(&local, &remote, &state);
    let want = vec![
        Action::Verify(k("both.bin")),
        Action::Upload(k("chg-local.bin")),
        Action::Download(k("chg-remote.bin")),
        Action::TrashRemote(k("del-local.bin")),
        Action::TrashLocal(k("del-remote.bin")),
        Action::Upload(k("edit-vs-del.bin")),
        Action::Forget(k("gone.bin")),
        Action::Upload(k("new-local.bin")),
        Action::Download(k("new-remote.bin")),
    ];
    assert_eq!(acts, want);
    let s = summarize(&acts, &local, &remote);
    assert_eq!(s, Summary { up: 3, down: 2, conflicts: 1, verify: 0, deletes: 2 });
}

#[test]
fn conflict_names_keep_siblings_together() {
    crate::i18n::set_lang(crate::i18n::Lang::Es);
    assert_eq!(conflict_name("dumps/a/X-dump.bin", "2026-12-17", 1), "dumps/a/X (conflicto 2026-12-17)-dump.bin");
    assert_eq!(conflict_name("dumps/a/X-dump.eml", "2026-12-17", 1), "dumps/a/X (conflicto 2026-12-17)-dump.eml");
    assert_eq!(conflict_name("dumps/X-key.bin", "2026-12-17", 2), "dumps/X (conflicto 2026-12-17 2)-key.bin");
    assert_eq!(conflict_name("dumps/notes", "2026-12-17", 1), "dumps/notes (conflicto 2026-12-17)");
}

fn entry(path: &str, label: &str, fav: bool, tags: &[&str], edited: u64) -> Entry {
    let mut e = crate::library::Entry {
        path: path.into(),
        kind: crate::library::Kind::Other,
        uid: None,
        card: "x".into(),
        created: 1,
        label: label.into(),
        notes: String::new(),
        fav,
        tags: tags.iter().map(|t| t.to_string()).collect(),
        source: Default::default(),
        size: 1,
        hash: None,
        edited,
        status: Default::default(),
        location: None,
    };
    e.notes.clear();
    e
}

#[test]
fn index_merge_rules() {
    let ev = |ts, n: &str| crate::activity::Event { ts, kind: crate::activity::Kind::Added, name: n.into() };
    let mut snap = BTreeMap::new();
    snap.insert("dumps/a.bin".to_string(), Meta { label: "A".into(), notes: String::new(), fav: false, edited: 10, status: None });
    snap.insert("dumps/b.bin".to_string(), Meta { label: "B".into(), notes: String::new(), fav: false, edited: 10, status: None });
    snap.insert("dumps/c.bin".to_string(), Meta { label: "C".into(), notes: String::new(), fav: false, edited: 10, status: None });
    // a: cambiado solo allí. b: solo aquí. c: en los dos (el remoto más reciente).
    let local = Library {
        version: 1,
        entries: vec![entry("dumps/a.bin", "A", false, &["casa"], 10), entry("dumps/b.bin", "B2", true, &[], 10), entry("dumps/c.bin", "C-local", false, &[], 50), entry("dumps/l.bin", "L", false, &[], 0)],
        log: vec![ev(1, "x"), ev(3, "z")],
    };
    let remote = Library {
        version: 1,
        entries: vec![entry("dumps/a.bin", "A-remote", true, &["Casa", "trabajo"], 40), entry("dumps/b.bin", "B", false, &["t"], 10), entry("dumps/c.bin", "C-remote", true, &[], 60), entry("dumps/r.bin", "R", false, &[], 5)],
        log: vec![ev(2, "y"), ev(3, "z")],
    };
    let (m, meta) = merge_index(&local, &remote, &snap, 100);
    let get = |p: &str| m.entries.iter().find(|e| e.path == Path::new(p)).unwrap();
    assert_eq!((get("dumps/a.bin").label.as_str(), get("dumps/a.bin").fav), ("A-remote", true));
    assert_eq!(get("dumps/a.bin").tags, ["casa", "trabajo"]);
    assert_eq!((get("dumps/b.bin").label.as_str(), get("dumps/b.bin").fav, get("dumps/b.bin").edited), ("B2", true, 100));
    assert_eq!(get("dumps/b.bin").tags, ["t"]);
    assert_eq!(get("dumps/c.bin").label, "C-remote");
    assert_eq!(m.entries.len(), 5);
    assert_eq!(m.log.iter().map(|e| e.ts).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(meta["dumps/b.bin"].label, "B2");
    // Mismo cambio en los dos, el local más reciente: gana el local.
    let mut l2 = local.clone();
    l2.entries[2].edited = 70;
    let (m2, _) = merge_index(&l2, &remote, &snap, 100);
    assert_eq!(m2.entries.iter().find(|e| e.path == Path::new("dumps/c.bin")).unwrap().label, "C-local");
}

#[test]
fn index_merge_status_last_writer_wins() {
    use crate::library::Status;
    let with = |st, ed| {
        let mut e = entry("dumps/a.bin", "A", false, &[], ed);
        e.status = st;
        e
    };
    let lib = |e: Entry| Library { version: 2, entries: vec![e], log: vec![] };
    let mut snap = BTreeMap::new();
    snap.insert("dumps/a.bin".to_string(), Meta { label: "A".into(), notes: String::new(), fav: false, edited: 10, status: Some(Status::Analyze) });
    // Cambiado solo en el remoto: gana el remoto.
    let (m, meta) = merge_index(&lib(with(Status::Analyze, 10)), &lib(with(Status::Ready, 20)), &snap, 100);
    assert_eq!((m.entries[0].status, meta["dumps/a.bin"].status), (Status::Ready, Some(Status::Ready)));
    // Cambiado en los dos: el más reciente.
    let (m, _) = merge_index(&lib(with(Status::Cloned, 30)), &lib(with(Status::Ready, 20)), &snap, 100);
    assert_eq!(m.entries[0].status, Status::Cloned);
    let (m, _) = merge_index(&lib(with(Status::Cloned, 15)), &lib(with(Status::Ready, 20)), &snap, 100);
    assert_eq!(m.entries[0].status, Status::Ready);
    // Instantánea antigua sin estado: no cuenta como cambio local.
    snap.get_mut("dumps/a.bin").unwrap().status = None;
    let mut r = with(Status::Analyze, 20);
    r.label = "A2".into();
    let (m, _) = merge_index(&lib(with(Status::NeedKeys, 10)), &lib(r), &snap, 100);
    assert_eq!(m.entries[0].label, "A2");
}

/// Dos equipos sincronizando con la misma carpeta.
struct Machine {
    paths: Paths,
    state: PathBuf,
    trash: Trash,
}

fn machine(base: &Path, n: &str) -> Machine {
    let dumps = base.join(n).join("dumps");
    let data = base.join(n).join("data");
    std::fs::create_dir_all(&dumps).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    Machine { state: data.join("state.json"), trash: Trash::Dir(data.join("trash")), paths: Paths { dumps, data } }
}

fn sync(m: &Machine, remote: &mut dyn Remote, mode: Mode) -> Report {
    let mut lib = Library::default();
    lib.refresh(&m.paths.dumps);
    run(remote, &m.paths, &lib, &m.state, &m.trash, mode, 1_800_000_000).unwrap()
}

fn files(root: &Path) -> Vec<String> {
    let mut v: Vec<String> = bk::walk(root).0.iter().filter_map(|p| bk::rel_name(p, root)).collect();
    v.sort();
    v
}

fn two_way(remote_a: &mut dyn Remote, remote_b: &mut dyn Remote, base: &Path) {
    crate::i18n::set_lang(crate::i18n::Lang::Es);
    let a = machine(base, "a");
    let b = machine(base, "b");
    let dump = |n: u8| {
        let mut d = vec![0u8; 1024];
        d[0..4].copy_from_slice(&[n, 0xA1, 0xB2, 0xC3]);
        d
    };
    std::fs::create_dir_all(a.paths.dumps.join("sub")).unwrap();
    std::fs::write(a.paths.dumps.join("sub/X-dump.bin"), dump(1)).unwrap();
    std::fs::write(a.paths.dumps.join("sub/X-key.bin"), b"keys").unwrap();
    std::fs::write(a.paths.dumps.join("a b&c.bin"), dump(2)).unwrap();
    // Primera vez: la automática no toca nada, la vista previa cuenta.
    let r = sync(&a, remote_a, Mode::Auto);
    assert!(r.needs_confirm && !r.applied);
    let r = sync(&a, remote_a, Mode::Preview);
    assert_eq!(r.summary, Summary { up: 3, ..Default::default() });
    let r = sync(&a, remote_a, Mode::Confirmed(0));
    assert!(r.applied && r.failed.is_empty(), "{:?}", r.failed);
    // B baja todo, con el índice.
    let r = sync(&b, remote_b, Mode::Confirmed(0));
    assert_eq!(r.summary.down, 3);
    assert_eq!(files(&b.paths.dumps), ["a b&c.bin", "sub/X-dump.bin", "sub/X-key.bin"]);
    assert!(r.index.as_ref().unwrap().entries.iter().any(|e| e.path == b.paths.dumps.join("sub").join("X-dump.bin")));
    // Idempotente.
    let r = sync(&b, remote_b, Mode::Auto);
    assert_eq!(r.summary, Summary::default());
    // B borra el volcado con su hermano; A lo manda a su papelera.
    std::fs::remove_file(b.paths.dumps.join("sub/X-dump.bin")).unwrap();
    std::fs::remove_file(b.paths.dumps.join("sub/X-key.bin")).unwrap();
    assert_eq!(sync(&b, remote_b, Mode::Auto).summary.deletes, 2);
    assert_eq!(sync(&a, remote_a, Mode::Auto).summary.deletes, 2);
    assert_eq!(files(&a.paths.dumps), ["a b&c.bin"]);
    let Trash::Dir(t) = &a.trash else { unreachable!() };
    assert_eq!(files(t).len(), 2);
    // Los dos cambian el mismo fichero: conflicto, se guardan los dos en los dos lados.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(a.paths.dumps.join("a b&c.bin"), dump(3)).unwrap();
    std::fs::write(b.paths.dumps.join("a b&c.bin"), [dump(4), vec![0; 16]].concat()).unwrap();
    sync(&a, remote_a, Mode::Auto);
    let r = sync(&b, remote_b, Mode::Auto);
    // Con cifrado el tamaño remoto no dice nada: cuenta como «a comprobar».
    assert_eq!(r.summary.conflicts + r.summary.verify, 1);
    assert_eq!(r.conflicts, [("a b&c.bin".to_string(), "a b&c (conflicto 2027-01-15).bin".to_string())]);
    assert_eq!(std::fs::read(b.paths.dumps.join("a b&c (conflicto 2027-01-15).bin")).unwrap(), dump(3));
    assert_eq!(std::fs::read(b.paths.dumps.join("a b&c.bin")).unwrap().len(), 1040);
    sync(&a, remote_a, Mode::Auto);
    assert_eq!(files(&a.paths.dumps), files(&b.paths.dumps));
    assert_eq!(std::fs::read(a.paths.dumps.join("a b&c.bin")).unwrap().len(), 1040);
    // Muchos borrados: la automática pide confirmación.
    for i in 0..7 {
        std::fs::write(a.paths.dumps.join(format!("m{i}.bin")), dump(10 + i)).unwrap();
    }
    sync(&a, remote_a, Mode::Auto);
    sync(&b, remote_b, Mode::Auto);
    for i in 0..7 {
        std::fs::remove_file(b.paths.dumps.join(format!("m{i}.bin"))).unwrap();
    }
    let r = sync(&b, remote_b, Mode::Auto);
    assert!(r.needs_confirm && r.summary.deletes == 7);
    assert!(sync(&b, remote_b, Mode::Confirmed(7)).applied);
}

#[test]
fn folder_end_to_end() {
    let base = tmp("folder");
    let nas = base.join("nas");
    std::fs::create_dir_all(&nas).unwrap();
    let (mut ra, mut rb) = (Folder { root: nas.clone() }, Folder { root: nas.clone() });
    assert!(ra.test().is_ok());
    two_way(&mut ra, &mut rb, &base);
    // Los borrados del otro lado acaban en la papelera del destino, no se pierden.
    assert!(nas.join(REMOTE_TRASH).is_dir());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn path_confinement() {
    let base = tmp("confine");
    let mut f = Folder { root: base.clone() };
    for bad in ["../x.bin", "dumps/../../x", "/etc/passwd", "C:/x", "dumps\\x", "dumps/CON.bin", "dumps/a/./b"] {
        assert!(matches!(f.put(bad, b"x"), Err(Error::UnsafePath(_))), "{bad}");
        assert!(f.get(bad).is_err(), "{bad}");
    }
    assert!(local_path(&base, "ok/x.bin").is_ok());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn propfind_parsing_and_hostile_input() {
    let ok = r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:"><D:response><D:href>/dav/dumps/a%20b%26c.bin</D:href><D:propstat><D:prop><D:resourcetype/><D:getcontentlength>12</D:getcontentlength><D:getetag>"e&amp;1"</D:getetag></D:prop></D:propstat></D:response><d:response xmlns:d="DAV:"><d:href><![CDATA[/dav/sub/]]></d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response></D:multistatus>"#;
    let v = parse_propfind(ok).unwrap();
    assert_eq!(v.len(), 2);
    assert_eq!((v[0].href.as_str(), v[0].len, v[0].etag.as_str(), v[0].dir), ("/dav/dumps/a%20b%26c.bin", Some(12), "\"e&1\"", false));
    assert!(v[1].dir);
    let deep = "<a>".repeat(100) + &"</a>".repeat(100);
    for bad in [
        r#"<!DOCTYPE x [<!ENTITY a "aaaa">]><D:multistatus/>"#,
        "<D:multistatus><D:response>",
        "<a></b>",
        "<D:href>&bogus;</D:href>",
        "<D:href>&#0;</D:href>",
        "<>",
        deep.as_str(),
    ] {
        assert!(parse_propfind(bad).is_err(), "{bad}");
    }
    // Basura sin etiquetas no rompe nada.
    assert_eq!(parse_propfind("hola").unwrap(), vec![]);
    // URLs.
    assert!(parse_url("http://nas/dav", false).is_err());
    assert_eq!(parse_url("https://nas:5006/a%20b/", false).unwrap().base, "/a%20b/");
    for bad in ["https://u:p@nas/x", "https://nas/../x", "https://nas/x?y", "ftp://nas/x", "https://nas/%2e%2e/x", "nas/x"] {
        assert!(parse_url(bad, true).is_err(), "{bad}");
    }
}

/// Servidor WebDAV de juguete en memoria (una petición por conexión).
type Store = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

fn mock_dav(user: &str, pass: &str) -> (String, Store) {
    use base64::Engine;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let store: Store = Arc::default();
    let dirs: Arc<Mutex<BTreeSet<String>>> = Arc::new(Mutex::new(["/dav/".to_string()].into()));
    let want = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}")));
    let st = store.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut s) = conn else { continue };
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            if r.read_line(&mut line).is_err() {
                continue;
            }
            let mut parts = line.split_whitespace();
            let (method, path) = (parts.next().unwrap_or("").to_string(), webdav::pct_decode(parts.next().unwrap_or("")).unwrap_or_default());
            let mut h = BTreeMap::new();
            loop {
                let mut l = String::new();
                r.read_line(&mut l).unwrap();
                if l.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = l.split_once(':') {
                    h.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let mut body = vec![0u8; h.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0)];
            std::io::Read::read_exact(&mut r, &mut body).unwrap();
            let mut files = st.lock().unwrap();
            let mut ds = dirs.lock().unwrap();
            let parent = |p: &str| p.trim_end_matches('/').rsplit_once('/').map(|(d, _)| format!("{d}/")).unwrap_or_default();
            let enc = |p: &str| p.split('/').map(webdav::pct_encode).collect::<Vec<_>>().join("/");
            let dest = h.get("destination").and_then(|d| d.split_once(&addr.to_string()).map(|x| x.1.to_string())).and_then(|d| webdav::pct_decode(&d)).unwrap_or_default();
            let (code, out): (u16, String) = if h.get("authorization") != Some(&want) {
                (401, String::new())
            } else {
                match method.as_str() {
                    "PROPFIND" => {
                        let dir = if path.ends_with('/') { path.clone() } else { format!("{path}/") };
                        if !ds.contains(&dir) {
                            (404, String::new())
                        } else {
                            let mut x = String::from(r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:">"#);
                            x += &format!("<D:response><D:href>{}</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response>", enc(&dir));
                            if h.get("depth").map(String::as_str) == Some("1") {
                                for d in ds.iter().filter(|d| parent(d) == dir) {
                                    x += &format!("<D:response><D:href>{}</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response>", enc(d));
                                }
                                for (f, b) in files.iter().filter(|(f, _)| parent(f) == dir) {
                                    x += &format!("<D:response><D:href>{}</D:href><D:propstat><D:prop><D:resourcetype/><D:getcontentlength>{}</D:getcontentlength><D:getetag>\"{:x}\"</D:getetag></D:prop></D:propstat></D:response>", enc(f).replace('&', "&amp;"), b.len(), crate::library::fnv64(b));
                                }
                            }
                            (207, x + "</D:multistatus>")
                        }
                    }
                    "GET" => match files.get(&path) {
                        Some(b) => (200, String::from_utf8_lossy(&base64::engine::general_purpose::STANDARD.encode(b).into_bytes()).to_string()),
                        None => (404, String::new()),
                    },
                    "PUT" if ds.contains(&parent(&path)) => {
                        files.insert(path.clone(), body);
                        (201, String::new())
                    }
                    "MKCOL" if ds.contains(&format!("{path}/")) => (405, String::new()),
                    "MKCOL" if ds.contains(&parent(&path)) => {
                        ds.insert(format!("{path}/"));
                        (201, String::new())
                    }
                    "MOVE" if files.contains_key(&path) && ds.contains(&parent(&dest)) => {
                        if h.get("overwrite").map(String::as_str) == Some("F") && files.contains_key(&dest) {
                            (412, String::new())
                        } else {
                            let b = files.remove(&path).unwrap();
                            files.insert(dest, b);
                            (201, String::new())
                        }
                    }
                    "DELETE" => (if files.remove(&path).is_some() { 204 } else { 404 }, String::new()),
                    _ => (409, String::new()),
                }
            };
            // GET devuelve los bytes tal cual (el cuerpo de arriba va en base64 solo para llevarlo como texto).
            let raw = if method == "GET" && code == 200 { base64::engine::general_purpose::STANDARD.decode(&out).unwrap() } else { out.into_bytes() };
            let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", raw.len());
            let _ = s.write_all(&raw);
        }
    });
    (format!("http://{addr}/dav"), store)
}

#[test]
fn webdav_end_to_end_with_mock_server() {
    let (url, store) = mock_dav("ana", "s3cr3t");
    // http sin permiso explícito: rechazado.
    assert!(WebDav::new(&url, "ana", Some("s3cr3t".into()), false).is_err());
    let mut wrong = WebDav::new(&url, "ana", Some("mal".into()), true).unwrap();
    assert!(matches!(wrong.test(), Err(Error::Auth)));
    let mut ra = WebDav::new(&url, "ana", Some("s3cr3t".into()), true).unwrap();
    let mut rb = WebDav::new(&url, "ana", Some("s3cr3t".into()), true).unwrap();
    ra.test().unwrap();
    let base = tmp("webdav");
    two_way(&mut ra, &mut rb, &base);
    let s = store.lock().unwrap();
    assert!(s.contains_key("/dav/library.json"));
    assert!(s.keys().any(|k| k.starts_with("/dav/.pm3-trash/")));
    assert!(!s.keys().any(|k| k.contains(".pm3sync-")), "sin temporales");
    drop(s);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sec_sync_tmp_existing_not_truncated() {
    let base = tmp("sec-tmp");
    // Un temporal ya presente (de otro, o preparado) ni se pisa ni se borra.
    let planted = base.join(".x.bin.pm3sync-planted");
    std::fs::write(&planted, b"keep").unwrap();
    assert!(write_via(&planted, &base.join("x.bin"), b"new").is_err());
    assert_eq!(std::fs::read(&planted).unwrap(), b"keep");
    assert!(!base.join("x.bin").exists());
    // La escritura normal usa un nombre nuevo y no deja temporales.
    write_atomic(&base.join("x.bin"), b"new").unwrap();
    assert_eq!(std::fs::read(base.join("x.bin")).unwrap(), b"new");
    let names: Vec<String> = std::fs::read_dir(&base).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    // La prueba de la carpeta no usa un nombre fijo que pueda estar preparado.
    std::fs::write(base.join(".pm3-studio-test"), b"keep").unwrap();
    Folder { root: base.clone() }.test().unwrap();
    assert_eq!(std::fs::read(base.join(".pm3-studio-test")).unwrap(), b"keep");
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn sec_sync_tmp_symlink_not_followed() {
    let base = tmp("sec-symlink");
    let outside = base.join("outside.txt");
    std::fs::write(&outside, b"original").unwrap();
    let share = base.join("share");
    std::fs::create_dir_all(&share).unwrap();
    let link = share.join(".x.bin.pm3sync-planted");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    assert!(write_via(&link, &share.join("x.bin"), b"evil").is_err());
    assert_eq!(std::fs::read(&outside).unwrap(), b"original");
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sec_sync_conflict_name_non_ascii_suffix_no_panic() {
    crate::i18n::set_lang(crate::i18n::Lang::Es);
    // «\u{212A}» (signo Kelvin) se pasa a minúscula como «k»: no es el sufijo `-key`.
    assert_eq!(conflict_name("dumps/X-\u{212A}ey.bin", "2026-12-17", 1), "dumps/X-\u{212A}ey (conflicto 2026-12-17).bin");
    assert_eq!(conflict_name("dumps/\u{212A}", "2026-12-17", 1), "dumps/\u{212A} (conflicto 2026-12-17)");
    assert_eq!(conflict_name("dumps/X-DUMP.bin", "2026-12-17", 1), "dumps/X (conflicto 2026-12-17)-DUMP.bin");
}

/// Servidor que responde siempre con `code` (loopback).
fn fixed_status(code: u16) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut s) = conn else { continue };
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut len = 0usize;
            loop {
                let mut l = String::new();
                if r.read_line(&mut l).unwrap_or(0) == 0 || l.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = l.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; len];
            let _ = std::io::Read::read_exact(&mut r, &mut body);
            let _ = write!(s, "HTTP/1.1 {code} X\r\nLocation: http://127.0.0.1:1/elsewhere\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        }
    });
    format!("http://{addr}/dav")
}

#[test]
fn sec_webdav_requires_expected_status() {
    // Sin redirecciones, un 3xx no es un éxito.
    let mut d = WebDav::new(&fixed_status(302), "ana", Some("pw".into()), true).unwrap();
    assert!(matches!(d.get("x.bin"), Err(Error::Http(302))));
    assert!(matches!(d.put("x.bin", b"x"), Err(Error::Http(302))));
    assert!(matches!(d.put("dumps/x.bin", b"x"), Err(Error::Http(302))));
    assert!(matches!(d.rename("a.bin", "b.bin"), Err(Error::Http(302))));
    assert!(matches!(d.test(), Err(Error::Http(302))));
    // 200 vale para GET y PUT, pero no para MOVE (201/204) ni MKCOL (201).
    let mut d = WebDav::new(&fixed_status(200), "ana", Some("pw".into()), true).unwrap();
    assert_eq!(d.get("x.bin").unwrap(), b"ok");
    assert!(matches!(d.put("x.bin", b"x"), Err(Error::Http(200))));
    assert!(matches!(d.put("dumps/x.bin", b"x"), Err(Error::Http(200))));
}

#[test]
fn sec_sync_truncated_scan_keeps_unscanned() {
    let base = tmp("sec-trunc");
    std::fs::write(base.join("unscanned.bin"), b"local").unwrap();
    let mut local = BTreeMap::new();
    local.insert("dumps/scanned.bin".to_string(), lf("aa"));
    let all = vec![
        Action::Download("dumps/unscanned.bin".into()),
        Action::TrashRemote("dumps/unscanned.bin".into()),
        Action::Download("dumps/scanned.bin".into()),
        Action::Download("dumps/new.bin".into()),
        Action::TrashRemote("dumps/gone.bin".into()),
        Action::Upload("dumps/scanned.bin".into()),
    ];
    let mut acts = all.clone();
    drop_unscanned(&mut acts, &local, &base);
    assert_eq!(acts, all[2..]);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sec_sync_sanitize_remote_activity() {
    let now = 1_800_000_000;
    let mut l = Library::default();
    l.log.push(crate::activity::Event { ts: u64::MAX, kind: crate::activity::Kind::Added, name: format!("\u{1b}[31mrojo\r\n{}", "x".repeat(500)) });
    sanitize_index(&mut l, now);
    let ev = &l.log[0];
    assert!(!ev.name.chars().any(char::is_control), "{:?}", ev.name);
    assert_eq!(ev.name.chars().count(), 80);
    assert!(ev.name.starts_with("[31mrojo"));
    assert!(ev.ts <= now + 86400);
}

#[test]
fn sec_sync_url_userinfo_not_persisted() {
    assert_eq!(webdav::strip_userinfo("https://ana:s3cr3t@nas:5006/dav"), "https://nas:5006/dav");
    assert_eq!(webdav::strip_userinfo("https://a@b:c@nas/x@y"), "https://nas/x@y");
    assert_eq!(webdav::strip_userinfo("https://nas/x@y"), "https://nas/x@y");
    assert_eq!(webdav::strip_userinfo("nas"), "nas");
    let p = Prefs { kind: Kind::WebDav, url: "https://ana:s3cr3t@nas/dav".into(), ..Default::default() };
    let json = serde_json::to_string(&p).unwrap();
    assert!(!json.contains("s3cr3t") && json.contains("https://nas/dav"), "{json}");
}

/// La ubicación (modo mapa) no sube al NAS ni se acepta desde él.
#[test]
fn location_stays_local() {
    let base = tmp("loc");
    let nas = base.join("nas");
    std::fs::create_dir_all(&nas).unwrap();
    let a = machine(&base, "a");
    let mut d = vec![0u8; 1024];
    d[0..4].copy_from_slice(&[1, 0xA1, 0xB2, 0xC3]);
    std::fs::write(a.paths.dumps.join("x.bin"), d).unwrap();
    let mut lib = Library::default();
    lib.refresh(&a.paths.dumps);
    lib.entries[0].label = "Portal".into();
    lib.entries[0].location = crate::library::Location::new("Oficina", "Carrer Major 1", Some((41.56, 2.01)));
    let mut remote = Folder { root: nas.clone() };
    let r = run(&mut remote, &a.paths, &lib, &a.state, &a.trash, Mode::Confirmed(0), 1_800_000_000).unwrap();
    assert!(r.applied);
    let up = std::fs::read_to_string(nas.join(INDEX)).unwrap();
    assert!(up.contains("Portal") && !up.contains("location") && !up.contains("Oficina") && !up.contains("41.56"), "{up}");
    // Un índice remoto que sí la traiga se ignora.
    let mut hostile: Library = serde_json::from_str(&up).unwrap();
    hostile.entries[0].location = crate::library::Location::new("Fuera", "", Some((1.0, 1.0)));
    sanitize_index(&mut hostile, 0);
    assert!(hostile.entries[0].location.is_none());
    let _ = std::fs::remove_dir_all(&base);
}

fn crypt_folder(nas: &Path, pass: &str) -> crypt::Crypt {
    crypt::Crypt::new(Box::new(Folder { root: nas.to_path_buf() }), age::secrecy::SecretString::from(pass.to_string()))
}

/// Todos los ficheros del destino (sin la papelera), relativos.
fn remote_files(nas: &Path) -> Vec<String> {
    let mut v: Vec<String> = Folder { root: nas.to_path_buf() }.list().unwrap().into_iter().map(|f| f.rel).collect();
    v.sort();
    v
}

#[test]
fn crypt_end_to_end_two_machines() {
    let base = tmp("crypt-e2e");
    let nas = base.join("nas");
    std::fs::create_dir_all(&nas).unwrap();
    let (mut ra, mut rb) = (crypt_folder(&nas, "frase de paso larga"), crypt_folder(&nas, "frase de paso larga"));
    assert!(ra.test().is_ok());
    two_way(&mut ra, &mut rb, &base);
    // En el destino solo hay ficheros `.age` y la clave; nada en claro.
    let rem = remote_files(&nas);
    assert!(rem.contains(&crypt::KEY_FILE.to_string()) && rem.contains(&format!("{INDEX}.age")), "{rem:?}");
    assert!(rem.iter().all(|r| r.ends_with(".age")), "{rem:?}");
    for r in &rem {
        let raw = std::fs::read(nas.join(r)).unwrap();
        assert!(raw.starts_with(b"age-encryption.org/v1\n"), "{r}");
        assert!(!raw.windows(4).any(|w| w == [3, 0xA1, 0xB2, 0xC3]) && !raw.windows(4).any(|w| w == b"keys"), "{r} en claro");
    }
    // Lo que ven los dos equipos es el contenido en claro.
    let b = machine(&base, "b");
    assert_eq!(std::fs::read(b.paths.dumps.join("a b&c.bin")).unwrap().len(), 1040);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn crypt_wrong_passphrase_never_touches_local() {
    let base = tmp("crypt-wrong");
    let nas = base.join("nas");
    std::fs::create_dir_all(&nas).unwrap();
    let a = machine(&base, "a");
    std::fs::write(a.paths.dumps.join("x.bin"), b"de A").unwrap();
    assert!(sync(&a, &mut crypt_folder(&nas, "correcta"), Mode::Confirmed(0)).applied);
    // C tiene un fichero con el mismo nombre y otra frase: error claro, nada cambia.
    let c = machine(&base, "c");
    std::fs::write(c.paths.dumps.join("x.bin"), b"de C").unwrap();
    let before = remote_files(&nas);
    let mut lib = Library::default();
    lib.refresh(&c.paths.dumps);
    for mode in [Mode::Preview, Mode::Confirmed(0)] {
        let r = run(&mut crypt_folder(&nas, "incorrecta"), &c.paths, &lib, &c.state, &c.trash, mode, 1_800_000_000);
        assert!(matches!(r, Err(Error::BadPassphrase)), "{r:?}");
    }
    assert_eq!(std::fs::read(c.paths.dumps.join("x.bin")).unwrap(), b"de C");
    assert!(!c.state.exists(), "sin estado: la próxima vez empieza de cero");
    assert_eq!(remote_files(&nas), before);
    // La prueba de conexión también lo detecta.
    assert!(matches!(crypt_folder(&nas, "incorrecta").test(), Err(Error::BadPassphrase)));
    // Sin cifrado, un destino cifrado no se toca.
    let r = run(&mut Folder { root: nas.clone() }, &c.paths, &lib, &c.state, &c.trash, Mode::Confirmed(0), 1_800_000_000);
    assert!(matches!(r, Err(Error::RemoteEncrypted)), "{r:?}");
    assert_eq!(std::fs::read(c.paths.dumps.join("x.bin")).unwrap(), b"de C");
    // Ficheros cifrados sin su clave: tampoco.
    std::fs::rename(nas.join(crypt::KEY_FILE), base.join("key.bak")).unwrap();
    let r = run(&mut crypt_folder(&nas, "correcta"), &c.paths, &lib, &c.state, &c.trash, Mode::Confirmed(0), 1_800_000_000);
    assert!(matches!(r, Err(Error::CryptKeyMissing)), "{r:?}");
    assert_eq!(remote_files(&nas).len(), before.len() - 1);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn crypt_migrates_plain_remote_and_dedupes_on_plaintext() {
    let base = tmp("crypt-migrate");
    let nas = base.join("nas");
    std::fs::create_dir_all(&nas).unwrap();
    let a = machine(&base, "a");
    std::fs::create_dir_all(a.paths.dumps.join("sub")).unwrap();
    std::fs::write(a.paths.dumps.join("sub/X-dump.bin"), [7u8; 1024]).unwrap();
    std::fs::write(a.paths.dumps.join("y.bin"), b"y").unwrap();
    // Primero en claro.
    assert!(sync(&a, &mut Folder { root: nas.clone() }, Mode::Confirmed(0)).applied);
    assert_eq!(remote_files(&nas), ["dumps/sub/X-dump.bin", "dumps/y.bin", "library.json"]);
    // Se activa el cifrado: la vista previa no cambia nada en el destino.
    let pv = sync(&a, &mut crypt_folder(&nas, "frase"), Mode::Preview);
    assert_eq!(pv.summary, Summary::default());
    assert_eq!(remote_files(&nas).len(), 3);
    // La siguiente sincronización lo cifra todo y borra los originales en claro
    // (ni en la papelera del destino quedan).
    let r = sync(&a, &mut crypt_folder(&nas, "frase"), Mode::Auto);
    assert!(r.applied && r.failed.is_empty(), "{:?}", r.failed);
    assert_eq!(r.migrated, 3);
    assert_eq!(remote_files(&nas), ["dumps/sub/X-dump.bin.age", "dumps/y.bin.age", "library.json.age", crypt::KEY_FILE]);
    assert!(bk::walk(&nas).0.iter().all(|p| p.extension().is_some_and(|e| e == "age")), "nada en claro en el NAS");
    // Sin cambios locales: nada que subir ni conflictos (las huellas son del contenido en claro).
    let r = sync(&a, &mut crypt_folder(&nas, "frase"), Mode::Auto);
    assert_eq!((r.summary.up, r.summary.conflicts), (0, 0));
    assert_eq!(sync(&a, &mut crypt_folder(&nas, "frase"), Mode::Auto).summary, Summary::default());
    // B ya tenía el mismo volcado (sin estado): se compara en claro, sin conflicto.
    let b = machine(&base, "b");
    std::fs::create_dir_all(b.paths.dumps.join("sub")).unwrap();
    std::fs::write(b.paths.dumps.join("sub/X-dump.bin"), [7u8; 1024]).unwrap();
    let r = sync(&b, &mut crypt_folder(&nas, "frase"), Mode::Confirmed(0));
    assert!(r.applied && r.conflicts.is_empty() && r.summary.conflicts == 0, "{:?}", r.summary);
    assert_eq!(files(&b.paths.dumps), ["sub/X-dump.bin", "y.bin"]);
    assert_eq!(std::fs::read(b.paths.dumps.join("y.bin")).unwrap(), b"y");
    assert!(r.index.unwrap().entries.iter().any(|e| e.path == b.paths.dumps.join("sub").join("X-dump.bin")));
    // Un fichero cifrado dañado: falla ese fichero, el resto sigue y no se escribe nada local.
    std::fs::write(nas.join("dumps/y.bin.age"), b"age-encryption.org/v1\nbasura").unwrap();
    std::fs::write(b.paths.dumps.join("z.bin"), b"z").unwrap();
    let r = sync(&b, &mut crypt_folder(&nas, "frase"), Mode::Auto);
    assert!(r.failed.iter().any(|(f, _)| f == "dumps/y.bin"), "{:?}", r.failed);
    assert_eq!(std::fs::read(b.paths.dumps.join("y.bin")).unwrap(), b"y");
    assert!(nas.join("dumps/z.bin.age").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sec_crypt_rejects_plain_injected_after_key() {
    crate::i18n::set_lang(crate::i18n::Lang::Es);
    let base = tmp("crypt-inject");
    let nas = base.join("nas");
    std::fs::create_dir_all(&nas).unwrap();
    let a = machine(&base, "a");
    std::fs::write(a.paths.dumps.join("mio-dump.bin"), [5u8; 1024]).unwrap();
    assert!(sync(&a, &mut Folder { root: nas.clone() }, Mode::Confirmed(0)).applied);
    // Otro equipo activa el cifrado antes y deja la clave; luego alguien con
    // escritura en el NAS (sin la frase) mete un volcado en claro.
    crypt_folder(&nas, "frase").put("dumps/otro.bin", b"de B").unwrap();
    std::fs::write(nas.join("dumps/falso.bin"), b"forjado").unwrap();
    // A termina su migración (sus ficheros en claro los conoce) y rechaza el ajeno.
    let r = sync(&a, &mut crypt_folder(&nas, "frase"), Mode::Confirmed(0));
    assert!(r.applied, "{r:?}");
    assert!(r.failed.iter().any(|(f, e)| f == "dumps/falso.bin" && e.contains("claro")), "{:?}", r.failed);
    assert!(!a.paths.dumps.join("falso.bin").exists(), "lo forjado no baja");
    assert_eq!(std::fs::read(a.paths.dumps.join("mio-dump.bin")).unwrap(), [5u8; 1024], "lo propio no se aparta");
    assert_eq!(std::fs::read(a.paths.dumps.join("otro.bin")).unwrap(), b"de B");
    assert!(nas.join("dumps/mio-dump.bin.age").exists() && !nas.join("dumps/mio-dump.bin").exists());
    assert_eq!(std::fs::read(nas.join("dumps/falso.bin")).unwrap(), b"forjado", "no se toca");
    // Un índice en claro junto al cifrado no se lee nunca: se borra.
    std::fs::write(nas.join(INDEX), b"{\"entries\":[]}").unwrap();
    let r = sync(&a, &mut crypt_folder(&nas, "frase"), Mode::Confirmed(0));
    assert!(r.applied && !nas.join(INDEX).exists(), "{r:?}");
    assert!(r.index.unwrap().entries.iter().any(|e| e.path.ends_with("mio-dump.bin")));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sec_crypt_key_race_never_overwrites() {
    let base = tmp("crypt-race");
    let nas = base.join("nas");
    std::fs::create_dir_all(&nas).unwrap();
    // Los dos ven el destino sin clave; B la crea primero.
    let (mut ca, mut cb) = (crypt_folder(&nas, "frase"), crypt_folder(&nas, "frase"));
    ca.list().unwrap();
    cb.list().unwrap();
    cb.put("dumps/b.bin", b"B").unwrap();
    let key = std::fs::read(nas.join(crypt::KEY_FILE)).unwrap();
    ca.put("dumps/a.bin", b"A").unwrap();
    assert_eq!(std::fs::read(nas.join(crypt::KEY_FILE)).unwrap(), key, "la clave de B no se pisa");
    let mut c = crypt_folder(&nas, "frase");
    c.list().unwrap();
    assert_eq!((c.get("dumps/a.bin").unwrap(), c.get("dumps/b.bin").unwrap()), (b"A".to_vec(), b"B".to_vec()));
    assert!(!Folder { root: nas.clone() }.put_new(crypt::KEY_FILE, b"x").unwrap());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sec_crypt_upload_over_cap_rejected() {
    let base = tmp("crypt-cap");
    let mut c = crypt_folder(&base, "frase");
    c.list().unwrap();
    let r = c.put("dumps/big.bin", &vec![0u8; MAX_FILE_BYTES as usize]);
    assert!(matches!(r, Err(Error::TooBig(_))), "{r:?}");
    assert!(!base.join("dumps/big.bin.age").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sec_sync_unreadable_remote_index_not_overwritten() {
    let base = tmp("bad-index");
    let nas = base.join("nas");
    std::fs::create_dir_all(&nas).unwrap();
    let a = machine(&base, "a");
    std::fs::write(a.paths.dumps.join("x-dump.bin"), [7u8; 1024]).unwrap();
    assert!(sync(&a, &mut Folder { root: nas.clone() }, Mode::Confirmed(0)).applied);
    // Un estado de una versión más nueva se lee (como el de por defecto).
    let idx = std::fs::read_to_string(nas.join(INDEX)).unwrap();
    let newer = idx.replace("\"Analyze\"", "\"Archived\"");
    assert_ne!(idx, newer);
    std::fs::write(nas.join(INDEX), &newer).unwrap();
    std::fs::write(a.paths.dumps.join("y.bin"), b"y").unwrap();
    let r = sync(&a, &mut Folder { root: nas.clone() }, Mode::Confirmed(0));
    assert!(r.applied && r.index.unwrap().entries.len() == 1);
    // Ilegible: error, y el índice remoto se queda como estaba.
    std::fs::write(nas.join(INDEX), b"{ roto").unwrap();
    let mut lib = Library::default();
    lib.refresh(&a.paths.dumps);
    let r = run(&mut Folder { root: nas.clone() }, &a.paths, &lib, &a.state, &a.trash, Mode::Confirmed(0), 1_800_000_000);
    assert!(matches!(r, Err(Error::BadIndex)), "{r:?}");
    assert_eq!(std::fs::read(nas.join(INDEX)).unwrap(), b"{ roto");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sec_crypt_names() {
    for enc in ["pm3-studio-key.age", "library.json.age", "dumps/a.bin.age", "dumps/s/b.json.age"] {
        assert!(crypt::is_encrypted_name(enc), "{enc}");
    }
    for plain in ["library.json", "dumps/a.bin", "otra.age", "x/library.json.age"] {
        assert!(!crypt::is_encrypted_name(plain), "{plain}");
    }
}

#[test]
fn crypt_over_webdav_with_mock_server() {
    let (url, store) = mock_dav("ana", "s3cr3t");
    let dav = || Box::new(WebDav::new(&url, "ana", Some("s3cr3t".into()), true).unwrap()) as Box<dyn Remote + Send>;
    let pass = || age::secrecy::SecretString::from("frase de paso larga".to_string());
    let (mut ra, mut rb) = (crypt::Crypt::new(dav(), pass()), crypt::Crypt::new(dav(), pass()));
    ra.test().unwrap();
    let base = tmp("webdav-crypt");
    two_way(&mut ra, &mut rb, &base);
    let s = store.lock().unwrap();
    assert!(s.contains_key("/dav/pm3-studio-key.age") && s.contains_key("/dav/library.json.age"));
    assert!(!s.contains_key("/dav/library.json"));
    assert!(s.iter().filter(|(k, _)| !k.starts_with("/dav/.pm3-trash/")).all(|(k, v)| k.ends_with(".age") && v.starts_with(b"age-encryption.org/v1\n")));
    drop(s);
    let mut wrong = crypt::Crypt::new(dav(), age::secrecy::SecretString::from("otra".to_string()));
    assert!(matches!(wrong.test(), Err(Error::BadPassphrase)));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sec_dsm_upload_uses_plain_target() {
    // Con el cifrado activado, los enlaces de DSM suben en claro (el destinatario
    // no tiene la frase) y nunca a través del envoltorio cifrado.
    let base = tmp("dsm-plain");
    let p = Prefs { kind: Kind::Folder, folder: Some(base.clone()), encrypt: true, ..Default::default() };
    let r = p.open_plain(None).unwrap();
    assert!(!r.encrypted());
    drop(r);
    let _ = std::fs::remove_dir_all(&base);
}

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
    assert_eq!(r.summary.conflicts, 1);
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

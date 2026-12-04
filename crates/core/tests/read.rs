//! Tests del lector VPK con archivos construidos byte a byte según el formato.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use l4d2mm_core::vpk::{VpkArchive, VpkError, extract_all, safe_relative_path};

struct F {
    path: &'static str,
    data: Vec<u8>,
    preload: usize,
    /// `None` = embebido en el _dir.vpk
    chunk: Option<u16>,
}

fn f(path: &'static str, data: &[u8]) -> F {
    F { path, data: data.to_vec(), preload: 0, chunk: None }
}

/// Construye un VPK. Devuelve los bytes del archivo principal y los de cada chunk.
fn build(files: &[F], version: u32) -> (Vec<u8>, HashMap<u16, Vec<u8>>) {
    let mut groups: BTreeMap<String, BTreeMap<String, Vec<(String, &F)>>> = BTreeMap::new();
    for file in files {
        let (dir, file_name) = file.path.rsplit_once('/').unwrap_or((" ", file.path));
        let (name, ext) = file_name.rsplit_once('.').unwrap_or((file_name, " "));
        groups
            .entry(ext.to_string())
            .or_default()
            .entry(dir.to_string())
            .or_default()
            .push((name.to_string(), file));
    }

    let mut tree = Vec::new();
    let mut embedded = Vec::new();
    let mut chunks: HashMap<u16, Vec<u8>> = HashMap::new();
    let cstr = |t: &mut Vec<u8>, s: &str| {
        t.extend_from_slice(s.as_bytes());
        t.push(0);
    };
    for (ext, dirs) in &groups {
        cstr(&mut tree, ext);
        for (dir, names) in dirs {
            cstr(&mut tree, dir);
            for (name, file) in names {
                cstr(&mut tree, name);
                let (pre, rest) = file.data.split_at(file.preload);
                let (index, target) = match file.chunk {
                    None => (0x7FFFu16, &mut embedded),
                    Some(i) => (i, chunks.entry(i).or_default()),
                };
                let offset = target.len() as u32;
                target.extend_from_slice(rest);
                tree.extend_from_slice(&crc32fast::hash(&file.data).to_le_bytes());
                tree.extend_from_slice(&(pre.len() as u16).to_le_bytes());
                tree.extend_from_slice(&index.to_le_bytes());
                tree.extend_from_slice(&offset.to_le_bytes());
                tree.extend_from_slice(&(rest.len() as u32).to_le_bytes());
                tree.extend_from_slice(&0xFFFFu16.to_le_bytes());
                tree.extend_from_slice(pre);
            }
            tree.push(0);
        }
        tree.push(0);
    }
    tree.push(0);

    let mut out = Vec::new();
    out.extend_from_slice(&0x55AA1234u32.to_le_bytes());
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&(tree.len() as u32).to_le_bytes());
    if version == 2 {
        out.extend_from_slice(&(embedded.len() as u32).to_le_bytes());
        out.extend_from_slice(&[0u8; 12]);
    }
    out.extend_from_slice(&tree);
    out.extend_from_slice(&embedded);
    (out, chunks)
}

fn write_vpk(dir: &Path, name: &str, files: &[F], version: u32) -> std::path::PathBuf {
    let (main, chunks) = build(files, version);
    let path = dir.join(name);
    fs::write(&path, main).unwrap();
    let base = name.strip_suffix("_dir.vpk").unwrap_or("x");
    for (i, data) in chunks {
        fs::write(dir.join(format!("{base}_{i:03}.vpk")), data).unwrap();
    }
    path
}

fn sample() -> Vec<F> {
    vec![
        f("addoninfo.txt", b"\"AddonInfo\" { addontitle \"Test\" }"),
        f("materials/models/weapons/ak.vmt", b"VertexLitGeneric {}"),
        f("materials/models/weapons/ak.vtf", &[7u8; 5000]),
        f("sound/weapons/ak47/shoot.wav", b"RIFFxxxxWAVE"),
        f("models/v_models/v_rifle_ak47.mdl", b"IDST"),
        f("README", b"sin extension"),
    ]
}

#[test]
fn lee_v1_embebido_y_extrae_igual() {
    let tmp = tempfile::tempdir().unwrap();
    let files = sample();
    let path = write_vpk(tmp.path(), "addon.vpk", &files, 1);

    let a = VpkArchive::open(&path).unwrap();
    assert_eq!(a.version(), 1);
    assert_eq!(a.entries().len(), files.len());
    assert!(a.chunk_indices().is_empty());

    let out = tmp.path().join("out");
    let report = extract_all(&a, &out, |_, _, _| {}).unwrap();
    assert_eq!(report.files, files.len());
    assert!(report.crc_mismatches.is_empty());
    for file in &files {
        assert_eq!(fs::read(out.join(file.path)).unwrap(), file.data, "{}", file.path);
    }
}

#[test]
fn lee_v2() {
    let tmp = tempfile::tempdir().unwrap();
    let path = write_vpk(tmp.path(), "addon.vpk", &sample(), 2);
    let a = VpkArchive::open(&path).unwrap();
    assert_eq!(a.version(), 2);
    let e = a.find("sound/weapons/ak47/shoot.wav").unwrap();
    assert_eq!(a.reader().read(e).unwrap(), b"RIFFxxxxWAVE");
}

#[test]
fn lee_multichunk_y_preload() {
    let tmp = tempfile::tempdir().unwrap();
    let mut files = sample();
    files[2].chunk = Some(0);
    files[3].chunk = Some(1);
    files[4].preload = 2; // "ID" en el árbol, "ST" en el chunk
    files[4].chunk = Some(1);
    let path = write_vpk(tmp.path(), "pak01_dir.vpk", &files, 1);

    let a = VpkArchive::open(&path).unwrap();
    assert_eq!(a.chunk_indices(), vec![0, 1]);
    let mut r = a.reader();
    for file in &files {
        let e = a.find(file.path).unwrap();
        assert_eq!(r.read(e).unwrap(), file.data, "{}", file.path);
    }
}

#[test]
fn chunk_faltante_da_error_claro() {
    let tmp = tempfile::tempdir().unwrap();
    let mut files = sample();
    files[2].chunk = Some(0);
    let path = write_vpk(tmp.path(), "pak01_dir.vpk", &files, 1);
    fs::remove_file(tmp.path().join("pak01_000.vpk")).unwrap();

    let a = VpkArchive::open(&path).unwrap();
    let err = extract_all(&a, &tmp.path().join("out"), |_, _, _| {}).unwrap_err();
    assert!(matches!(err, VpkError::MissingChunk(_)), "{err}");
}

#[test]
fn rechaza_firma_mala() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("no.vpk");
    fs::write(&p, b"PK\x03\x04 esto es un zip, no un vpk").unwrap();
    assert!(matches!(VpkArchive::open(&p), Err(VpkError::BadSignature(..))));
}

#[test]
fn rechaza_version_desconocida() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut bytes, _) = build(&sample(), 1);
    bytes[4] = 9;
    let p = tmp.path().join("v9.vpk");
    fs::write(&p, bytes).unwrap();
    assert!(matches!(VpkArchive::open(&p), Err(VpkError::UnsupportedVersion(_, 9))));
}

#[test]
fn rechaza_archivo_truncado() {
    let tmp = tempfile::tempdir().unwrap();
    let (bytes, _) = build(&sample(), 1);
    let p = tmp.path().join("cortado.vpk");
    fs::write(&p, &bytes[..bytes.len() - 100]).unwrap();
    assert!(matches!(VpkArchive::open(&p), Err(VpkError::Truncated(..))));
    fs::write(&p, &bytes[..8]).unwrap();
    assert!(matches!(VpkArchive::open(&p), Err(VpkError::Truncated(..))));
}

#[test]
fn rechaza_rutas_peligrosas() {
    assert!(safe_relative_path("../../windows/system32/x.dll").is_err());
    assert!(safe_relative_path("C:/x.txt").is_err());
    assert!(safe_relative_path("/").is_err());
    assert_eq!(
        safe_relative_path("materials\\a/b.vmt").unwrap(),
        Path::new("materials").join("a").join("b.vmt")
    );

    let tmp = tempfile::tempdir().unwrap();
    let path = write_vpk(tmp.path(), "malo.vpk", &[f("../escape.txt", b"x")], 1);
    let a = VpkArchive::open(&path).unwrap();
    let err = extract_all(&a, &tmp.path().join("out"), |_, _, _| {}).unwrap_err();
    assert!(matches!(err, VpkError::UnsafePath(_)));
    assert!(!tmp.path().join("escape.txt").exists());
}

#[test]
fn avisa_crc_incorrecto() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut bytes, _) = build(&[f("a.txt", b"hola mundo")], 1);
    let n = bytes.len();
    bytes[n - 1] ^= 0xFF; // corromper el último byte de datos
    let p = tmp.path().join("crc.vpk");
    fs::write(&p, bytes).unwrap();
    let a = VpkArchive::open(&p).unwrap();
    let report = extract_all(&a, &tmp.path().join("out"), |_, _, _| {}).unwrap();
    assert_eq!(report.crc_mismatches, vec!["a.txt".to_string()]);
}

//! Tests del escritor VPK: lo que se escribe se vuelve a leer igual.

use std::fs;
use std::path::Path;

use l4d2mm_core::addon::is_addon_metadata;
use l4d2mm_core::vpk::{VpkArchive, VpkBuilder, VpkError};

fn put(root: &Path, rel: &str, data: &[u8]) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn sample_dir(root: &Path) -> Vec<(&'static str, Vec<u8>)> {
    let files: Vec<(&'static str, Vec<u8>)> = vec![
        ("materials/models/weapons/ak.vmt", b"VertexLitGeneric {}".to_vec()),
        ("materials/models/weapons/ak.vtf", vec![7u8; 5000]),
        ("sound/weapons/ak47/shoot.wav", b"RIFFxxxxWAVE".to_vec()),
        ("models/v_models/v_rifle_ak47.mdl", b"IDST".to_vec()),
        ("README", b"sin extension".to_vec()),
        ("scripts/.hidden", b"punto al inicio".to_vec()),
        ("scripts/empty.txt", Vec::new()),
    ];
    for (p, d) in &files {
        put(root, p, d);
    }
    files
}

fn read_all(dir_vpk: &Path) -> Vec<(String, Vec<u8>)> {
    let a = VpkArchive::open(dir_vpk).unwrap();
    let mut r = a.reader();
    let mut v: Vec<_> = a.entries().iter().map(|e| (e.path.clone(), r.read(e).unwrap())).collect();
    v.sort();
    v
}

#[test]
fn carpeta_ida_y_vuelta() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    let files = sample_dir(&src);
    let out = tmp.path().join("out");

    let mut b = VpkBuilder::new();
    assert_eq!(b.add_dir(&src, |_| true).unwrap(), files.len());
    let report = b.write(&out, "pak01", |_, _, _| {}).unwrap();
    assert_eq!(report.files, files.len());
    assert_eq!(report.outputs.len(), 2); // _dir + _000
    assert!(out.join("pak01_dir.vpk").exists());
    assert!(out.join("pak01_000.vpk").exists());

    // El escritor guarda las rutas en minúsculas.
    let mut expected: Vec<_> = files.iter().map(|(p, d)| (p.to_ascii_lowercase(), d.clone())).collect();
    expected.sort();
    let got = read_all(&out.join("pak01_dir.vpk"));
    let paths = |v: &[(String, Vec<u8>)]| v.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
    assert_eq!(paths(&got), paths(&expected));
    assert!(got == expected, "el contenido no coincide");

    let a = VpkArchive::open(out.join("pak01_dir.vpk")).unwrap();
    assert_eq!(a.version(), 1);
    for e in a.entries() {
        assert!(!e.is_embedded());
        assert_eq!(e.crc32, crc32fast::hash(&expected.iter().find(|x| x.0 == e.path).unwrap().1));
    }
}

#[test]
fn parte_en_chunks_sin_cortar_archivos() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    for i in 0..10 {
        put(&src, &format!("sound/a{i}.wav"), &vec![i as u8; 400]);
    }
    let out = tmp.path().join("out");
    let mut b = VpkBuilder::new().chunk_size(1000);
    b.add_dir(&src, |_| true).unwrap();
    let report = b.write(&out, "pak01", |_, _, _| {}).unwrap();
    // 400 + 400 = 800 caben, el tercero no → 2 por chunk → 5 chunks
    assert_eq!(report.outputs.len(), 6);
    for i in 0..5 {
        let len = fs::metadata(out.join(format!("pak01_{i:03}.vpk"))).unwrap().len();
        assert_eq!(len, 800);
    }
    let a = VpkArchive::open(out.join("pak01_dir.vpk")).unwrap();
    assert_eq!(a.chunk_indices(), vec![0, 1, 2, 3, 4]);
    let mut r = a.reader();
    for i in 0..10 {
        let e = a.find(&format!("sound/a{i}.wav")).unwrap();
        assert_eq!(r.read(e).unwrap(), vec![i as u8; 400]);
    }
}

#[test]
fn archivo_mas_grande_que_chunk_va_solo() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    put(&src, "a.bin", &[1; 50]);
    put(&src, "b.bin", &[2; 5000]);
    put(&src, "c.bin", &[3; 50]);
    let out = tmp.path().join("out");
    let mut b = VpkBuilder::new().chunk_size(1000);
    b.add_dir(&src, |_| true).unwrap();
    b.write(&out, "pak01", |_, _, _| {}).unwrap();
    let a = VpkArchive::open(out.join("pak01_dir.vpk")).unwrap();
    let mut r = a.reader();
    assert_eq!(r.read(a.find("b.bin").unwrap()).unwrap(), vec![2; 5000]);
}

#[test]
fn fusiona_desde_vpks_y_gana_el_primero() {
    let tmp = tempfile::tempdir().unwrap();
    let (a_src, b_src) = (tmp.path().join("a"), tmp.path().join("b"));
    put(&a_src, "addoninfo.txt", b"A info");
    put(&a_src, "Models/AK.mdl", b"modelo de A");
    put(&a_src, "sound/solo_a.wav", b"a");
    put(&b_src, "addoninfo.txt", b"B info");
    put(&b_src, "models/ak.mdl", b"modelo de B");
    put(&b_src, "sound/solo_b.wav", b"b");

    // Empaquetar cada addon en su propio vpk, como vienen del workshop.
    for (src, name) in [(&a_src, "a"), (&b_src, "b")] {
        let mut bl = VpkBuilder::new();
        bl.add_dir(src, |_| true).unwrap();
        bl.write(tmp.path(), name, |_, _, _| {}).unwrap();
    }
    let va = VpkArchive::open(tmp.path().join("a_dir.vpk")).unwrap();
    let vb = VpkArchive::open(tmp.path().join("b_dir.vpk")).unwrap();

    let mut m = VpkBuilder::new();
    let mut lost = Vec::new();
    for arch in [&va, &vb] {
        for (i, e) in arch.entries().iter().enumerate() {
            if is_addon_metadata(&e.path) {
                continue;
            }
            if !m.add_archive_entry(arch, i).unwrap() {
                lost.push(e.path.clone());
            }
        }
    }
    assert_eq!(lost, vec!["models/ak.mdl".to_string()]);
    let out = tmp.path().join("merged");
    m.write(&out, "pak01", |_, _, _| {}).unwrap();

    let got = read_all(&out.join("pak01_dir.vpk"));
    assert_eq!(
        got,
        vec![
            ("models/ak.mdl".to_string(), b"modelo de A".to_vec()),
            ("sound/solo_a.wav".to_string(), b"a".to_vec()),
            ("sound/solo_b.wav".to_string(), b"b".to_vec()),
        ]
    );
}

#[test]
fn salida_determinista() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    sample_dir(&src);
    for out in ["o1", "o2"] {
        let mut b = VpkBuilder::new();
        b.add_dir(&src, |_| true).unwrap();
        b.write(&tmp.path().join(out), "pak01", |_, _, _| {}).unwrap();
    }
    for f in ["pak01_dir.vpk", "pak01_000.vpk"] {
        assert_eq!(
            fs::read(tmp.path().join("o1").join(f)).unwrap(),
            fs::read(tmp.path().join("o2").join(f)).unwrap()
        );
    }
}

#[test]
fn reemplaza_set_anterior_completo() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    fs::create_dir_all(&out).unwrap();
    // Set viejo con más chunks que el nuevo + archivos ajenos que no se deben tocar.
    for f in ["pak01_dir.vpk", "pak01_000.vpk", "pak01_001.vpk", "pak01_002.vpk"] {
        fs::write(out.join(f), b"viejo").unwrap();
    }
    fs::write(out.join("pak02_dir.vpk"), b"otro set").unwrap();
    fs::write(out.join("notas.txt"), b"mio").unwrap();

    let src = tmp.path().join("src");
    put(&src, "a.txt", b"nuevo");
    let mut b = VpkBuilder::new();
    b.add_dir(&src, |_| true).unwrap();
    b.write(&out, "pak01", |_, _, _| {}).unwrap();

    let mut names: Vec<_> = fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["notas.txt", "pak01_000.vpk", "pak01_dir.vpk", "pak02_dir.vpk"]);
}

#[test]
fn nombre_invalido_no_escribe_nada() {
    let tmp = tempfile::tempdir().unwrap();
    let b = VpkBuilder::new();
    let err = b.write(tmp.path(), "../pak01", |_, _, _| {}).unwrap_err();
    assert!(matches!(err, VpkError::InvalidName(_)));
}

#[test]
fn metadatos_del_addon() {
    assert!(is_addon_metadata("addoninfo.txt"));
    assert!(is_addon_metadata("AddonInfo.TXT"));
    assert!(is_addon_metadata("addonimage.jpg"));
    assert!(!is_addon_metadata("scripts/addoninfo.txt"));
    assert!(!is_addon_metadata("materials/addonimage.vtf"));
}

//! Tests de Fase 2: plan de fusión, perfil, aplicar y restaurar sobre un "juego" falso.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use l4d2mm_core::apply::{self, LoadedAddons};
use l4d2mm_core::merge::{self, Source};
use l4d2mm_core::profile::{AddOutcome, Profile};
use l4d2mm_core::steam::GameInstall;
use l4d2mm_core::vpk::{VpkArchive, VpkBuilder};

/// Crea `<dir>/<name>_dir.vpk` con los archivos dados. Devuelve la ruta.
fn addon(dir: &Path, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let src = dir.join(format!("src_{name}"));
    for (p, d) in files {
        let f = src.join(p);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, d).unwrap();
    }
    let mut b = VpkBuilder::new();
    b.add_dir(&src, |_| true).unwrap();
    b.write(dir, name, |_, _, _| {}).unwrap();
    dir.join(format!("{name}_dir.vpk"))
}

fn two_aks(tmp: &Path) -> (VpkArchive, VpkArchive) {
    let a = addon(
        tmp,
        "a",
        &[
            ("addoninfo.txt", b"\"AddonInfo\" { addontitle \"AK Roja\" addonauthor \"Ana\" }"),
            ("models/v_models/v_rifle_ak47.mdl", b"mdl A"),
            ("models/v_models/v_rifle_ak47.vvd", b"vvd A"),
            ("models/v_models/v_rifle_ak47.dx90.vtx", b"vtx A"),
            ("materials/shared.vtf", b"igual"),
            ("particles/particles_manifest.txt", b"manifest A"),
            ("sound/a.wav", b"a"),
        ],
    );
    let b = addon(
        tmp,
        "b",
        &[
            ("addoninfo.txt", b"\"AddonInfo\" { addontitle \"AK Azul\" }"),
            ("models/v_models/v_rifle_ak47.mdl", b"mdl B"),
            ("models/v_models/v_rifle_ak47.vvd", b"vvd B"),
            ("models/v_models/v_rifle_ak47.dx90.vtx", b"vtx B"),
            ("materials/shared.vtf", b"igual"),
            ("particles/particles_manifest.txt", b"manifest B"),
            ("sound/b.wav", b"b"),
        ],
    );
    (VpkArchive::open(a).unwrap(), VpkArchive::open(b).unwrap())
}

fn content(plan: &merge::MergePlan, sources: &[Source], path: &str) -> Vec<u8> {
    let c = plan.files[path];
    let a = sources[c.addon].archive;
    a.reader().read(&a.entries()[c.entry]).unwrap()
}

#[test]
fn plan_prioridad_duplicados_y_avisos() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b) = two_aks(tmp.path());
    let sources = [Source::new("a", &a), Source::new("b", &b)];
    let plan = merge::plan(&sources, &BTreeMap::new()).unwrap();

    // addoninfo.txt nunca entra.
    assert!(!plan.files.contains_key("addoninfo.txt"));
    // 4 rutas en conflicto (mdl, vvd, vtx, manifest), 1 idéntica (shared.vtf).
    assert_eq!(plan.conflicts.len(), 4);
    assert_eq!(plan.identical, 1);
    assert_eq!(plan.files.len(), 7);
    // Gana "a" (primero) en todo.
    assert!(plan.conflicts.iter().all(|c| c.winner == 0 && !c.by_override));
    assert_eq!(content(&plan, &sources, "models/v_models/v_rifle_ak47.vvd"), b"vvd A");
    assert_eq!(plan.mergeable, vec!["particles/particles_manifest.txt".to_string()]);
    assert!(plan.split_models.is_empty());

    // Al invertir el orden gana "b".
    let rev = [sources[1], sources[0]];
    let plan = merge::plan(&rev, &BTreeMap::new()).unwrap();
    assert_eq!(content(&plan, &rev, "models/v_models/v_rifle_ak47.mdl"), b"mdl B");
}

#[test]
fn archivos_excluidos_no_entran_ni_chocan() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b) = two_aks(tmp.path());
    // "a" deja fuera su manifest y su sonido: el manifest de "b" entra sin conflicto.
    let ex: std::collections::BTreeSet<String> =
        ["particles/particles_manifest.txt", "sound/a.wav"].iter().map(|s| s.to_string()).collect();
    let sources = [Source::new("a", &a).excluding(&ex), Source::new("b", &b)];
    let plan = merge::plan(&sources, &BTreeMap::new()).unwrap();
    assert!(!plan.files.contains_key("sound/a.wav"));
    assert_eq!(content(&plan, &sources, "particles/particles_manifest.txt"), b"manifest B");
    assert!(plan.mergeable.is_empty());
    assert_eq!(plan.conflicts.len(), 3);
}

#[test]
fn decision_en_modelo_aplica_a_todo_el_modelo() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b) = two_aks(tmp.path());
    let sources = [Source::new("a", &a), Source::new("b", &b)];
    let mut ov = BTreeMap::new();
    ov.insert("models/v_models/v_rifle_ak47.mdl".to_string(), "b".to_string());
    ov.insert("sound/no_existe.wav".to_string(), "b".to_string());
    let plan = merge::plan(&sources, &ov).unwrap();

    for ext in ["mdl", "vvd", "dx90.vtx"] {
        let p = format!("models/v_models/v_rifle_ak47.{ext}");
        assert_eq!(content(&plan, &sources, &p), format!("{} B", &ext[ext.len() - 3..]).as_bytes(), "{p}");
    }
    assert!(plan.split_models.is_empty(), "el modelo no debe quedar partido");
    assert_eq!(plan.unused_overrides, vec!["sound/no_existe.wav".to_string()]);
    // El manifest sigue con la prioridad normal.
    assert_eq!(content(&plan, &sources, "particles/particles_manifest.txt"), b"manifest A");
}

#[test]
fn modelo_partido_se_avisa() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, _) = two_aks(tmp.path());
    // "c" solo trae el .vvd distinto: el modelo queda mdl/vtx de A + vvd de C.
    let c = VpkArchive::open(addon(tmp.path(), "c", &[("models/v_models/v_rifle_ak47.vvd", b"vvd C")])).unwrap();
    let sources = [Source::new("c", &c), Source::new("a", &a)];
    let plan = merge::plan(&sources, &BTreeMap::new()).unwrap();
    assert_eq!(plan.split_models, vec!["models/v_models/v_rifle_ak47".to_string()]);
}

#[test]
fn perfil_agregar_ordenar_guardar() {
    let tmp = tempfile::tempdir().unwrap();
    two_aks(tmp.path());
    let mut p = Profile::default();
    assert_eq!(p.add(&tmp.path().join("a_dir.vpk")).unwrap(), AddOutcome::Added("a_dir".into()));
    assert_eq!(p.add(&tmp.path().join("b_dir.vpk")).unwrap(), AddOutcome::Added("b_dir".into()));
    assert_eq!(p.add(&tmp.path().join("a_dir.vpk")).unwrap(), AddOutcome::AlreadyPresent("a_dir".into()));
    assert!(p.add(&tmp.path().join("no_existe.vpk")).is_err());

    assert_eq!(p.addons[0].title.as_deref(), Some("AK Roja"));
    assert_eq!(p.addons[0].author.as_deref(), Some("Ana"));
    assert_eq!(p.addons[1].display_name(), "AK Azul");
    assert_eq!(p.find("2"), Some(1));
    assert_eq!(p.find("A_DIR"), Some(0));

    p.move_to(1, 0);
    assert_eq!(p.addons[0].id, "b_dir");
    p.set_override("Models\\V_Models\\v_rifle_ak47.mdl", "a_dir").unwrap();
    assert!(p.overrides.contains_key("models/v_models/v_rifle_ak47.mdl"));

    let file = tmp.path().join("cfg").join("profile.json");
    p.save(&file).unwrap();
    assert_eq!(Profile::load(&file).unwrap(), p);

    p.remove(1); // quitar a_dir borra sus decisiones
    assert!(p.overrides.is_empty());
    assert_eq!(Profile::load(&tmp.path().join("nada.json")).unwrap(), Profile::default());
}

const GAMEINFO: &str = "\"GameInfo\"\n{\n\tgame\t\"Left 4 Dead 2\"\n\tFileSystem\n\t{\n\t\tSearchPaths\n\t\t{\n\t\t\tGame\t\t\t\tupdate\n\t\t\tGame\t\t\t\t|gameinfo_path|.\n\t\t\tGame\t\t\t\thl2\n\t\t}\n\t}\n}\n";

fn fake_game(root: &Path) -> GameInstall {
    let g = root.join("Left 4 Dead 2");
    fs::create_dir_all(g.join("left4dead2")).unwrap();
    fs::write(g.join("left4dead2").join("gameinfo.txt"), GAMEINFO).unwrap();
    GameInstall::from_root(&g).unwrap()
}

#[test]
fn aplicar_y_restaurar() {
    let tmp = tempfile::tempdir().unwrap();
    let game = fake_game(tmp.path());
    assert_eq!(GameInstall::from_root(game.game_dir()).unwrap(), game);
    two_aks(tmp.path());

    let mut p = Profile::default();
    p.add(&tmp.path().join("a_dir.vpk")).unwrap();
    p.add(&tmp.path().join("b_dir.vpk")).unwrap();

    // addonlist.txt con "b" activo en el juego → aviso de doble carga.
    fs::write(game.addonlist_path(), "\"AddonList\"\n{\n\t\"b_dir.vpk\"\t\"1\"\n\t\"a_dir.vpk\"\t\"0\"\n}\n").unwrap();

    let r = apply::apply(&game, &p).unwrap();
    assert_eq!(r.write.files, 7);
    assert!(r.gameinfo.changed);
    assert_eq!(r.double_loaded, vec!["b_dir".to_string()]);
    let pak = game.mods_dir("custom_mods").join("pak01_dir.vpk");
    let a = VpkArchive::open(&pak).unwrap();
    assert_eq!(a.reader().read(a.find("models/v_models/v_rifle_ak47.mdl").unwrap()).unwrap(), b"mdl A");
    let gi = fs::read_to_string(game.gameinfo_path()).unwrap();
    assert!(gi.contains("\t\t\tGame\t\t\t\tcustom_mods\t// l4d2mm\n\t\t\tGame\t\t\t\tupdate"));
    let bak = game.game_dir().join("gameinfo.txt.l4d2mm.bak");
    assert_eq!(fs::read_to_string(&bak).unwrap(), GAMEINFO);

    let s = apply::status(&game, &p).unwrap();
    assert!(s.gameinfo_line && s.pak_present && s.backup_exists);

    // Aplicar otra vez con un addon desactivado: el pak cambia, gameinfo no.
    p.addons[0].enabled = false;
    let r = apply::apply(&game, &p).unwrap();
    assert!(!r.gameinfo.changed);
    let a = VpkArchive::open(&pak).unwrap();
    assert_eq!(a.reader().read(a.find("models/v_models/v_rifle_ak47.mdl").unwrap()).unwrap(), b"mdl B");
    assert!(a.find("sound/a.wav").is_none());

    let r = apply::restore(&game, "custom_mods", true).unwrap();
    assert!(r.line_removed);
    assert_eq!(r.deleted.len(), 2);
    assert_eq!(fs::read_to_string(game.gameinfo_path()).unwrap(), GAMEINFO);
    assert!(!game.mods_dir("custom_mods").exists());
}

#[test]
fn errores_claros() {
    let tmp = tempfile::tempdir().unwrap();
    let game = fake_game(tmp.path());
    let p = Profile::default();
    assert!(apply::apply(&game, &p).is_err()); // perfil vacío

    let mut p = Profile::default();
    two_aks(tmp.path());
    p.add(&tmp.path().join("a_dir.vpk")).unwrap();
    p.mods_folder = "left4dead2".into();
    assert!(apply::apply(&game, &p).is_err()); // carpeta del juego: prohibido
    p.mods_folder = "../fuera".into();
    assert!(apply::apply(&game, &p).is_err());

    p.mods_folder = "custom_mods".into();
    fs::remove_file(tmp.path().join("a_dir.vpk")).unwrap();
    let err = LoadedAddons::load(&p).err().unwrap().to_string();
    assert!(err.contains("a_dir"), "{err}");

    assert!(GameInstall::from_root(tmp.path()).is_err());
}

#[test]
fn cancelar_no_toca_el_juego() {
    use std::sync::atomic::AtomicBool;
    let tmp = tempfile::tempdir().unwrap();
    let game = fake_game(tmp.path());
    two_aks(tmp.path());
    let mut p = Profile::default();
    p.add(&tmp.path().join("a_dir.vpk")).unwrap();

    let cancel = AtomicBool::new(true);
    let err = apply::apply_with(&game, &p, |_, _, _| {}, Some(&cancel)).unwrap_err();
    assert!(err.to_string().contains("cancelado"), "{err}");
    let mods = game.mods_dir("custom_mods");
    assert_eq!(fs::read_dir(&mods).map(|d| d.count()).unwrap_or(0), 0, "no deben quedar .tmp");
    assert_eq!(fs::read_to_string(game.gameinfo_path()).unwrap(), GAMEINFO);

    // Sin cancelar, el progreso llega hasta el final.
    let mut last = (0, 0);
    apply::apply_with(&game, &p, |d, t, _| last = (d, t), None).unwrap();
    assert!(last.1 > 0 && last.0 == last.1);
}

#[test]
fn exportar_a_carpeta() {
    let tmp = tempfile::tempdir().unwrap();
    two_aks(tmp.path());
    let mut p = Profile::default();
    p.add(&tmp.path().join("a_dir.vpk")).unwrap();
    p.add(&tmp.path().join("b_dir.vpk")).unwrap();

    let dest = tmp.path().join("export");
    let r = apply::export(&p, &dest, |_, _, _| {}, None).unwrap();
    assert_eq!(r.files, 7); // 6 de A (gana los conflictos) + sound/b.wav; sin addoninfo
    assert_eq!(fs::read(dest.join("models/v_models/v_rifle_ak47.mdl")).unwrap(), b"mdl A");
    assert_eq!(fs::read(dest.join("sound/b.wav")).unwrap(), b"b");
    assert!(!dest.join("addoninfo.txt").exists());

    // Carpeta con cosas: se niega.
    assert!(apply::export(&p, &dest, |_, _, _| {}, None).is_err());
}

#[test]
fn nombres_de_perfil() {
    use l4d2mm_core::profile::{MAIN_PROFILE, is_valid_profile_name};
    assert!(is_valid_profile_name("Versus 2"));
    assert!(is_valid_profile_name("Campaña_(armas)"));
    assert!(!is_valid_profile_name(""));
    assert!(!is_valid_profile_name("a/b"));
    assert!(!is_valid_profile_name("../x"));
    assert!(!is_valid_profile_name(" espacio"));
    assert!(!is_valid_profile_name("punto."));
    assert_eq!(Profile::path_for(MAIN_PROFILE), Profile::default_path());
    assert!(Profile::path_for("Versus").ends_with("profiles/Versus.json"));
    assert_eq!(Profile::list()[0], MAIN_PROFILE);
}

#[test]
fn huella_cambia_con_lo_que_afecta_al_pak() {
    let tmp = tempfile::tempdir().unwrap();
    two_aks(tmp.path());
    let mut p = Profile::default();
    p.add(&tmp.path().join("a_dir.vpk")).unwrap();
    p.add(&tmp.path().join("b_dir.vpk")).unwrap();
    let base = p.fingerprint();
    assert_eq!(base, p.fingerprint(), "estable");

    let mut q = p.clone();
    q.move_to(1, 0);
    assert_ne!(q.fingerprint(), base, "orden");
    let mut q = p.clone();
    q.addons[1].enabled = false;
    assert_ne!(q.fingerprint(), base, "activos");
    let mut q = p.clone();
    q.set_override("sound/a.wav", "b_dir").unwrap();
    assert_ne!(q.fingerprint(), base, "decisiones");
    let mut q = p.clone();
    q.chunk_mb = Some(100);
    assert_ne!(q.fingerprint(), base, "chunk");
    // Un addon desactivado puede cambiar sin afectar.
    let mut q = p.clone();
    q.addons[1].enabled = false;
    let off = q.fingerprint();
    q.addons[1].title = Some("otro".into());
    assert_eq!(q.fingerprint(), off);
}

#[test]
fn desactivar_en_addonlist_con_backup() {
    use l4d2mm_core::addonlist;
    let tmp = tempfile::tempdir().unwrap();
    let game = fake_game(tmp.path());
    let list = "\"AddonList\"\n{\n\t\"workshop\\111.vpk\"\t\t\"1\"\n\t\"workshop\\222.vpk\"\t\t\"1\"\n}\n";
    fs::write(game.addonlist_path(), list).unwrap();
    let r = addonlist::disable(&game, &["111.vpk".into()]).unwrap();
    assert_eq!(r.changed, ["workshop\\111.vpk"]);
    assert_eq!(fs::read_to_string(r.backup_created.unwrap()).unwrap(), list);
    assert!(fs::read_to_string(game.addonlist_path()).unwrap().contains("\"workshop\\111.vpk\"\t\t\"0\""));
    // Segunda vez: nada que cambiar, no toca el backup.
    let r = addonlist::disable(&game, &["111.vpk".into()]).unwrap();
    assert!(r.changed.is_empty() && r.backup_created.is_none());
    assert_eq!(addonlist::disabled_by_us(&game), ["workshop\\111.vpk"]);

    // Restaurar vanilla deja el menú Complementos como estaba y olvida la nota.
    let r = apply::restore(&game, "custom_mods", false).unwrap();
    assert_eq!(r.reenabled, ["workshop\\111.vpk"]);
    assert!(r.addonlist_error.is_none());
    assert_eq!(fs::read_to_string(game.addonlist_path()).unwrap(), list);
    assert!(addonlist::disabled_by_us(&game).is_empty());
    // Otra vez: no hay nada que reactivar.
    assert!(apply::restore(&game, "custom_mods", false).unwrap().reenabled.is_empty());
}

#[test]
fn nota_de_lo_aplicado() {
    let tmp = tempfile::tempdir().unwrap();
    let game = fake_game(tmp.path());
    two_aks(tmp.path());
    let mut p = Profile::default();
    p.add(&tmp.path().join("a_dir.vpk")).unwrap();
    assert_eq!(apply::status(&game, &p).unwrap().applied, None);
    apply::apply(&game, &p).unwrap();
    assert_eq!(apply::status(&game, &p).unwrap().applied, Some(p.fingerprint()));
    p.add(&tmp.path().join("b_dir.vpk")).unwrap();
    assert_ne!(apply::status(&game, &p).unwrap().applied, Some(p.fingerprint()), "hay cambios sin aplicar");
    apply::restore(&game, "custom_mods", true).unwrap();
    assert!(!game.mods_dir("custom_mods").exists(), "la nota también se borra");
}

fn ids(p: &Profile) -> Vec<&str> {
    p.addons.iter().map(|r| r.id.as_str()).collect()
}

fn letters(names: &[&str]) -> Profile {
    let mut p = Profile::default();
    for n in names {
        p.addons.push(l4d2mm_core::profile::AddonRecord {
            id: n.to_string(),
            source: PathBuf::from(format!("{n}.vpk")),
            title: None,
            author: None,
            enabled: true,
            files: 0,
            size: 0,
            group: None,
            excluded: Default::default(),
        });
    }
    p
}

#[test]
fn mover_un_bloque() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let mut p = letters(&["a", "b", "c", "d", "e"]);
    // b y d (separados) arriba del todo, en su orden.
    p.move_block(&s(&["d", "b"]), 0);
    assert_eq!(ids(&p), ["b", "d", "a", "c", "e"]);
    // Al final (el destino se recorta al largo).
    p.move_block(&s(&["b", "d"]), 99);
    assert_eq!(ids(&p), ["a", "c", "e", "b", "d"]);
    // En medio.
    p.move_block(&s(&["b", "d"]), 1);
    assert_eq!(ids(&p), ["a", "b", "d", "c", "e"]);
}

#[test]
fn grupos_se_juntan_y_se_guardan() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = letters(&["a", "b", "c", "d"]);
    p.addons[1].group = Some("Armas".into());
    p.addons[3].group = Some("Armas".into());
    p.join_group("Armas");
    assert_eq!(ids(&p), ["a", "b", "d", "c"]);
    assert_eq!(p.groups(), ["Armas"]);

    let path = tmp.path().join("p.json");
    p.save(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("\"group\"").count(), 2, "solo se guarda en los que tienen grupo");
    assert_eq!(Profile::load(&path).unwrap(), p);
}

#[test]
fn compartir_e_importar_perfil() {
    use l4d2mm_core::share::SharedProfile;
    let tmp = tempfile::tempdir().unwrap();
    let game = fake_game(tmp.path());
    // Dos addons "del workshop": uno en mi carpeta de addons, otro en addons/workshop del juego.
    two_aks(tmp.path());
    let mine = tmp.path().join("111111.vpk");
    fs::copy(tmp.path().join("a_dir.vpk"), &mine).unwrap();
    fs::create_dir_all(game.workshop_dir()).unwrap();
    fs::copy(tmp.path().join("b_dir.vpk"), game.workshop_dir().join("222222.vpk")).unwrap();

    // El amigo tiene 222222 primero (desactivado, en un grupo), luego 111111, y uno que yo no tengo.
    let mut friend = Profile::default();
    for (src, id) in [("b_dir.vpk", "222222"), ("a_dir.vpk", "111111"), ("a_dir.vpk", "333333")] {
        let p = tmp.path().join("amigo").join(format!("{id}.vpk"));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::copy(tmp.path().join(src), &p).unwrap();
        friend.add(&p).unwrap();
    }
    friend.addons[0].enabled = false;
    friend.addons[0].group = Some("Armas".into());
    friend.set_override("models/v_models/v_rifle_ak47.mdl", "111111").unwrap();
    let code = SharedProfile::from_profile(&friend).0.to_code();

    // Yo pego el código.
    let shared = SharedProfile::parse(&code).unwrap();
    let mut me = Profile::default();
    me.add(&mine).unwrap();
    let found = shared.locate(&me, Some(&game));
    assert!(found[0].as_ref().unwrap().ends_with("222222.vpk"), "lo encuentra en addons/workshop");
    assert!(found[1].as_ref().unwrap().ends_with("111111.vpk"), "lo encuentra en mi perfil");
    assert!(found[2].is_none(), "me falta suscribirme");

    let (p, failed) = shared.to_profile(&found, &me);
    assert!(failed.is_empty());
    assert_eq!(ids(&p), ["222222", "111111"], "mismo orden que el amigo");
    assert!(!p.addons[0].enabled);
    assert_eq!(p.addons[0].group.as_deref(), Some("Armas"));
    assert_eq!(p.overrides.get("models/v_models/v_rifle_ak47.mdl").map(String::as_str), Some("111111"));
}

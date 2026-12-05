use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::{VPK_SIGNATURE, VpkArchive, VpkError, VpkReader, safe_relative_path};

/// Tamaño por defecto de cada chunk (`pak01_000.vpk`, ...).
pub const DEFAULT_CHUNK_SIZE: u64 = 200 * 1024 * 1024;

/// Máximo índice de chunk (0x7FFF está reservado para "embebido").
const MAX_CHUNKS: u32 = 0x7FFF;

/// Normaliza una ruta para guardarla en un VPK: `/`, sin `.`/vacíos, minúsculas ASCII.
pub fn normalize_path(path: &str) -> Result<String, VpkError> {
    safe_relative_path(path)?;
    Ok(path
        .replace('\\', "/")
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect::<Vec<_>>()
        .join("/")
        .to_ascii_lowercase())
}

enum Source {
    Loose(PathBuf),
    Packed { archive: usize, entry: usize },
}

struct Item {
    source: Source,
    size: u64,
}

/// Resultado de escribir un VPK.
#[derive(Debug, Default, Clone)]
pub struct WriteReport {
    pub files: usize,
    pub bytes: u64,
    /// Archivos escritos: `_dir.vpk` primero y luego los chunks.
    pub outputs: Vec<PathBuf>,
    /// Archivos de origen cuyo CRC32 no coincidía con su índice (se copiaron igual).
    pub crc_mismatches: Vec<String>,
}

/// Construye un VPK v1 multi-chunk a partir de archivos sueltos y/o archivos
/// dentro de otros VPK (copia directa, sin extraer).
///
/// Si se agrega dos veces la misma ruta, **gana la primera** (`add_*` devuelve `false`).
pub struct VpkBuilder<'a> {
    archives: Vec<&'a VpkArchive>,
    files: BTreeMap<String, Item>,
    chunk_size: u64,
    cancel: Option<&'a AtomicBool>,
}

impl Default for VpkBuilder<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> VpkBuilder<'a> {
    pub fn new() -> Self {
        Self { archives: Vec::new(), files: BTreeMap::new(), chunk_size: DEFAULT_CHUNK_SIZE, cancel: None }
    }

    /// Cambia el tamaño de chunk (mínimo 1 byte; un archivo nunca se parte).
    pub fn chunk_size(mut self, bytes: u64) -> Self {
        self.chunk_size = bytes.clamp(1, u64::from(u32::MAX));
        self
    }

    /// Si `flag` se pone en `true` durante [`write`](Self::write), se detiene con
    /// [`VpkError::Cancelled`] sin dejar nada a medias.
    pub fn cancel_flag(mut self, flag: &'a AtomicBool) -> Self {
        self.cancel = Some(flag);
        self
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn contains(&self, path: &str) -> bool {
        normalize_path(path).is_ok_and(|p| self.files.contains_key(&p))
    }

    /// Agrega un archivo del disco con la ruta interna `vpk_path`.
    pub fn add_loose(&mut self, vpk_path: &str, disk_path: impl Into<PathBuf>) -> Result<bool, VpkError> {
        let key = normalize_path(vpk_path)?;
        if self.files.contains_key(&key) {
            return Ok(false);
        }
        let disk_path = disk_path.into();
        let size = fs::metadata(&disk_path).map_err(|e| VpkError::io(&disk_path, e))?.len();
        self.files.insert(key, Item { source: Source::Loose(disk_path), size });
        Ok(true)
    }

    /// Agrega la entrada `entry_index` de `archive`, con su misma ruta.
    pub fn add_archive_entry(&mut self, archive: &'a VpkArchive, entry_index: usize) -> Result<bool, VpkError> {
        let entry = &archive.entries()[entry_index];
        let key = normalize_path(&entry.path)?;
        if self.files.contains_key(&key) {
            return Ok(false);
        }
        let archive_id = match self.archives.iter().position(|a| std::ptr::eq(*a, archive)) {
            Some(i) => i,
            None => {
                self.archives.push(archive);
                self.archives.len() - 1
            }
        };
        self.files.insert(
            key,
            Item { source: Source::Packed { archive: archive_id, entry: entry_index }, size: entry.size() },
        );
        Ok(true)
    }

    /// Agrega recursivamente una carpeta. `keep(ruta_interna)` decide qué archivos entran.
    /// Devuelve cuántos archivos se agregaron.
    pub fn add_dir(&mut self, root: &Path, keep: impl Fn(&str) -> bool) -> Result<usize, VpkError> {
        let mut added = 0;
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let read = fs::read_dir(&dir).map_err(|e| VpkError::io(&dir, e))?;
            for item in read {
                let item = item.map_err(|e| VpkError::io(&dir, e))?;
                let path = item.path();
                let ty = item.file_type().map_err(|e| VpkError::io(&path, e))?;
                if ty.is_dir() {
                    stack.push(path);
                } else if ty.is_file() {
                    let rel = path.strip_prefix(root).unwrap_or(&path);
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    if keep(&rel) && self.add_loose(&rel, &path)? {
                        added += 1;
                    }
                }
            }
        }
        Ok(added)
    }

    /// Escribe `<out_dir>/<name>_dir.vpk` y `<name>_000.vpk`, `<name>_001.vpk`...
    ///
    /// Se escribe primero a archivos `.tmp`; solo si todo sale bien se borra el set
    /// anterior con el mismo nombre y se renombran. Si algo falla, no queda nada a medias.
    pub fn write(
        self,
        out_dir: &Path,
        name: &str,
        mut on_progress: impl FnMut(usize, usize, &str),
    ) -> Result<WriteReport, VpkError> {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err(VpkError::InvalidName(name.to_string()));
        }
        fs::create_dir_all(out_dir).map_err(|e| VpkError::io(out_dir, e))?;

        let mut temps: Vec<(PathBuf, PathBuf)> = Vec::new(); // (tmp, final)
        let result = self.write_temps(out_dir, name, &mut temps, &mut on_progress);
        let report = match result {
            Ok(r) => r,
            Err(e) => {
                for (tmp, _) in &temps {
                    let _ = fs::remove_file(tmp);
                }
                return Err(e);
            }
        };

        // Borrar set anterior y poner el nuevo.
        remove_set(out_dir, name)?;
        for (tmp, fin) in &temps {
            fs::rename(tmp, fin).map_err(|e| VpkError::io(fin, e))?;
        }
        on_progress(report.files, report.files, "");
        Ok(report)
    }

    fn write_temps(
        &self,
        out_dir: &Path,
        name: &str,
        temps: &mut Vec<(PathBuf, PathBuf)>,
        on_progress: &mut impl FnMut(usize, usize, &str),
    ) -> Result<WriteReport, VpkError> {
        // ext -> dir -> [(nombre, ruta completa, item)]
        type Names<'i> = Vec<(&'i str, &'i str, &'i Item)>;
        let mut groups: BTreeMap<&str, BTreeMap<&str, Names>> = BTreeMap::new();
        for (path, item) in &self.files {
            let (dir, name, ext) = split_path(path);
            groups.entry(ext).or_default().entry(dir).or_default().push((name, path, item));
        }

        let mut report = WriteReport::default();
        let mut readers: Vec<Option<VpkReader>> = (0..self.archives.len()).map(|_| None).collect();
        let mut chunk: Option<(u16, BufWriter<File>, PathBuf)> = None;
        let mut chunk_len: u64 = 0;
        let mut tree = Vec::new();
        let total = self.files.len();

        for (ext, dirs) in &groups {
            push_cstr(&mut tree, ext);
            for (dir, names) in dirs {
                push_cstr(&mut tree, dir);
                for (file_name, full_path, item) in names {
                    if self.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                        return Err(VpkError::Cancelled);
                    }
                    on_progress(report.files, total, full_path);
                    if item.size > u64::from(u32::MAX) {
                        return Err(VpkError::TooLarge(full_path.to_string()));
                    }

                    // ¿Hace falta un chunk nuevo?
                    let need_new = match &chunk {
                        None => true,
                        Some(_) => chunk_len > 0 && chunk_len + item.size > self.chunk_size,
                    };
                    if need_new {
                        let index = match chunk.take() {
                            None => 0,
                            Some((i, mut w, p)) => {
                                w.flush().map_err(|e| VpkError::io(&p, e))?;
                                i + 1
                            }
                        };
                        if u32::from(index) >= MAX_CHUNKS {
                            return Err(VpkError::TooLarge(crate::t!("demasiados chunks", "too many chunks").into()));
                        }
                        let fin = out_dir.join(format!("{name}_{index:03}.vpk"));
                        let tmp = tmp_path(&fin);
                        let f = File::create(&tmp).map_err(|e| VpkError::io(&tmp, e))?;
                        temps.push((tmp.clone(), fin));
                        chunk = Some((index, BufWriter::new(f), tmp));
                        chunk_len = 0;
                    }
                    let (index, writer, _) = chunk.as_mut().unwrap();
                    let index = *index;
                    let offset = chunk_len as u32;

                    let crc = match &item.source {
                        Source::Loose(disk) => {
                            let mut src = File::open(disk).map_err(|e| VpkError::io(disk, e))?;
                            let mut hw = HashingWriter::new(&mut *writer);
                            let copied = io::copy(&mut src, &mut hw).map_err(|e| VpkError::io(disk, e))?;
                            if copied != item.size {
                                return Err(VpkError::Truncated(
                                    disk.clone(),
                                    crate::t!(
                                        "el archivo cambió de tamaño mientras se empaquetaba",
                                        "the file changed size while it was being packed"
                                    )
                                    .into(),
                                ));
                            }
                            hw.finish()
                        }
                        Source::Packed { archive, entry } => {
                            let a = self.archives[*archive];
                            let e = &a.entries()[*entry];
                            let r = readers[*archive].get_or_insert_with(|| a.reader());
                            let crc = r.copy_to(e, &mut *writer)?;
                            if crc != e.crc32 {
                                report.crc_mismatches.push(full_path.to_string());
                            }
                            crc
                        }
                    };
                    chunk_len += item.size;

                    push_cstr(&mut tree, file_name);
                    tree.extend_from_slice(&crc.to_le_bytes());
                    tree.extend_from_slice(&0u16.to_le_bytes()); // preload
                    tree.extend_from_slice(&index.to_le_bytes());
                    tree.extend_from_slice(&offset.to_le_bytes());
                    tree.extend_from_slice(&(item.size as u32).to_le_bytes());
                    tree.extend_from_slice(&0xFFFFu16.to_le_bytes());

                    report.files += 1;
                    report.bytes += item.size;
                }
                tree.push(0);
            }
            tree.push(0);
        }
        tree.push(0);

        if let Some((_, mut w, p)) = chunk.take() {
            w.flush().map_err(|e| VpkError::io(&p, e))?;
        }

        // _dir.vpk: cabecera v1 + árbol (los datos van todos en los chunks).
        let fin = out_dir.join(format!("{name}_dir.vpk"));
        let tmp = tmp_path(&fin);
        let mut dir_file = Vec::with_capacity(12 + tree.len());
        dir_file.extend_from_slice(&VPK_SIGNATURE.to_le_bytes());
        dir_file.extend_from_slice(&1u32.to_le_bytes());
        dir_file.extend_from_slice(&(tree.len() as u32).to_le_bytes());
        dir_file.extend_from_slice(&tree);
        fs::write(&tmp, dir_file).map_err(|e| VpkError::io(&tmp, e))?;
        temps.insert(0, (tmp, fin));

        report.outputs = temps.iter().map(|(_, f)| f.clone()).collect();
        Ok(report)
    }
}

/// `"materials/a/b.vmt"` → `("materials/a", "b", "vmt")`; vacíos como `" "`.
fn split_path(path: &str) -> (&str, &str, &str) {
    let (dir, file) = path.rsplit_once('/').unwrap_or((" ", path));
    match file.rsplit_once('.') {
        Some((n, e)) if !n.is_empty() && !e.is_empty() => (dir, n, e),
        _ => (dir, file, " "),
    }
}

fn push_cstr(buf: &mut Vec<u8>, s: &str) {
    buf.extend_from_slice(s.as_bytes());
    buf.push(0);
}

fn tmp_path(fin: &Path) -> PathBuf {
    let mut s = fin.as_os_str().to_owned();
    s.push(".tmp");
    PathBuf::from(s)
}

/// Borra `<name>_dir.vpk` y `<name>_NNN.vpk` de `dir`. Devuelve los archivos borrados.
pub fn remove_set(dir: &Path, name: &str) -> Result<Vec<PathBuf>, VpkError> {
    let mut removed = Vec::new();
    let read = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(removed),
        Err(e) => return Err(VpkError::io(dir, e)),
    };
    for item in read.flatten() {
        let file_name = item.file_name();
        let Some(f) = file_name.to_str() else { continue };
        let Some(rest) = f.strip_prefix(name).and_then(|r| r.strip_prefix('_')) else {
            continue;
        };
        let is_set = rest == "dir.vpk"
            || rest.strip_suffix(".vpk").is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()));
        if is_set {
            let p = item.path();
            fs::remove_file(&p).map_err(|e| VpkError::io(&p, e))?;
            removed.push(p);
        }
    }
    Ok(removed)
}

struct HashingWriter<W> {
    inner: W,
    hasher: crc32fast::Hasher,
}

impl<W: Write> HashingWriter<W> {
    fn new(inner: W) -> Self {
        Self { inner, hasher: crc32fast::Hasher::new() }
    }

    fn finish(self) -> u32 {
        self.hasher.finalize()
    }
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

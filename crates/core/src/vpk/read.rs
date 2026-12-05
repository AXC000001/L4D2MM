use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::{EMBEDDED_ARCHIVE, VPK_SIGNATURE, VpkEntry, VpkError};

const HEADER_V1: u64 = 12;
const HEADER_V2: u64 = 28;
const TERMINATOR: u16 = 0xFFFF;

/// Índice de un VPK ya abierto y validado. No mantiene archivos abiertos:
/// para leer datos se usa [`VpkArchive::reader`].
#[derive(Debug, Clone)]
pub struct VpkArchive {
    dir_path: PathBuf,
    version: u32,
    /// Posición donde empiezan los datos embebidos (cabecera + árbol).
    data_start: u64,
    entries: Vec<VpkEntry>,
}

impl VpkArchive {
    /// Abre un `.vpk` (single-file o `_dir.vpk` de un set multi-chunk) y lee su índice.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, VpkError> {
        let path = path.as_ref();
        let mut file = File::open(path).map_err(|e| VpkError::io(path, e))?;
        let file_len = file.metadata().map_err(|e| VpkError::io(path, e))?.len();

        let truncated = |what: &str| VpkError::Truncated(path.to_path_buf(), what.to_string());

        if file_len < HEADER_V1 {
            return Err(truncated(crate::t!(
                "el archivo es más pequeño que la cabecera",
                "the file is smaller than the header"
            )));
        }
        let mut header = [0u8; HEADER_V1 as usize];
        file.read_exact(&mut header).map_err(|e| VpkError::io(path, e))?;
        let signature = u32::from_le_bytes(header[0..4].try_into().unwrap());
        let version = u32::from_le_bytes(header[4..8].try_into().unwrap());
        let tree_size = u64::from(u32::from_le_bytes(header[8..12].try_into().unwrap()));

        if signature != VPK_SIGNATURE {
            return Err(VpkError::BadSignature(path.to_path_buf(), signature));
        }
        let header_size = match version {
            1 => HEADER_V1,
            2 => HEADER_V2,
            v => return Err(VpkError::UnsupportedVersion(path.to_path_buf(), v)),
        };
        // En v2 los 16 bytes extra (tamaños de secciones MD5/firma) no nos hacen falta.
        let data_start = header_size + tree_size;
        if data_start > file_len {
            return Err(truncated(crate::t!(
                "el índice dice ser más grande que el archivo",
                "the index claims to be larger than the file"
            )));
        }

        file.seek(SeekFrom::Start(header_size)).map_err(|e| VpkError::io(path, e))?;
        let mut tree = vec![0u8; tree_size as usize];
        file.read_exact(&mut tree).map_err(|e| VpkError::io(path, e))?;

        let entries = parse_tree(&tree).map_err(|msg| VpkError::BadTree(path.to_path_buf(), msg))?;

        // Validar desde ya que los datos embebidos caben en el archivo.
        let embedded_len = file_len - data_start;
        for e in entries.iter().filter(|e| e.is_embedded()) {
            if u64::from(e.offset) + u64::from(e.length) > embedded_len {
                return Err(truncated(&crate::tr!(
                    "los datos de {} salen del archivo",
                    "the data of {} goes past the end of the file",
                    e.path
                )));
            }
        }

        Ok(Self { dir_path: path.to_path_buf(), version, data_start, entries })
    }

    pub fn path(&self) -> &Path {
        &self.dir_path
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn entries(&self) -> &[VpkEntry] {
        &self.entries
    }

    /// Suma del tamaño de todos los archivos.
    pub fn total_size(&self) -> u64 {
        self.entries.iter().map(VpkEntry::size).sum()
    }

    /// Índices de chunk externos que usa el VPK (vacío si todo es embebido).
    pub fn chunk_indices(&self) -> Vec<u16> {
        let mut v: Vec<u16> = self.entries.iter().filter(|e| !e.is_embedded()).map(|e| e.archive_index).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Ruta del chunk `index` (`pak01_dir.vpk` → `pak01_003.vpk`).
    /// `None` si el archivo no se llama `*_dir.vpk`.
    pub fn chunk_path(&self, index: u16) -> Option<PathBuf> {
        let stem = self.dir_path.file_stem()?.to_str()?;
        let base = stem.strip_suffix("_dir")?;
        Some(self.dir_path.with_file_name(format!("{base}_{index:03}.vpk")))
    }

    pub fn find(&self, path: &str) -> Option<&VpkEntry> {
        self.entries.iter().find(|e| e.path.eq_ignore_ascii_case(path))
    }

    /// Lector de datos; mantiene abiertos los archivos que va necesitando.
    pub fn reader(&self) -> VpkReader<'_> {
        VpkReader { archive: self, files: HashMap::new() }
    }
}

/// Lee los datos de las entradas de un [`VpkArchive`].
pub struct VpkReader<'a> {
    archive: &'a VpkArchive,
    /// archivo abierto + offset base + bytes disponibles, por índice de chunk.
    files: HashMap<u16, (File, u64, u64)>,
}

impl VpkReader<'_> {
    fn source(&mut self, index: u16) -> Result<&mut (File, u64, u64), VpkError> {
        if !self.files.contains_key(&index) {
            let (path, base) = if index == EMBEDDED_ARCHIVE {
                (self.archive.dir_path.clone(), self.archive.data_start)
            } else {
                let p = self.archive.chunk_path(index).ok_or_else(|| {
                    VpkError::BadTree(
                        self.archive.dir_path.clone(),
                        crate::tr!(
                            "usa el chunk {index} pero el archivo no se llama *_dir.vpk",
                            "uses chunk {index} but the file is not named *_dir.vpk"
                        ),
                    )
                })?;
                (p, 0)
            };
            let file = File::open(&path).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => VpkError::MissingChunk(path.clone()),
                _ => VpkError::io(&path, e),
            })?;
            let len = file.metadata().map_err(|e| VpkError::io(&path, e))?.len();
            self.files.insert(index, (file, base, len.saturating_sub(base)));
        }
        Ok(self.files.get_mut(&index).unwrap())
    }

    /// Copia el contenido completo de `entry` a `out` y devuelve el CRC32 calculado.
    pub fn copy_to<W: Write>(&mut self, entry: &VpkEntry, out: &mut W) -> Result<u32, VpkError> {
        let mut hasher = crc32fast::Hasher::new();
        let out_err = |e| VpkError::io(crate::t!("(archivo de salida)", "(output file)"), e);

        out.write_all(&entry.preload).map_err(out_err)?;
        hasher.update(&entry.preload);

        if entry.length > 0 {
            let chunk_path = if entry.is_embedded() {
                self.archive.dir_path.clone()
            } else {
                self.archive.chunk_path(entry.archive_index).unwrap_or_default()
            };
            let (file, base, available) = self.source(entry.archive_index)?;
            if u64::from(entry.offset) + u64::from(entry.length) > *available {
                return Err(VpkError::Truncated(
                    chunk_path,
                    crate::tr!(
                        "los datos de {} salen del archivo",
                        "the data of {} goes past the end of the file",
                        entry.path
                    ),
                ));
            }
            file.seek(SeekFrom::Start(*base + u64::from(entry.offset))).map_err(|e| VpkError::io(&chunk_path, e))?;

            let mut remaining = u64::from(entry.length);
            let mut buf = vec![0u8; 64 * 1024];
            while remaining > 0 {
                let want = remaining.min(buf.len() as u64) as usize;
                file.read_exact(&mut buf[..want]).map_err(|e| VpkError::io(&chunk_path, e))?;
                hasher.update(&buf[..want]);
                out.write_all(&buf[..want]).map_err(out_err)?;
                remaining -= want as u64;
            }
        }
        Ok(hasher.finalize())
    }

    /// Lee el archivo completo a memoria.
    pub fn read(&mut self, entry: &VpkEntry) -> Result<Vec<u8>, VpkError> {
        let mut v = Vec::with_capacity(entry.size() as usize);
        self.copy_to(entry, &mut v)?;
        Ok(v)
    }
}

/// Recorre el árbol extensión → carpeta → archivo.
fn parse_tree(tree: &[u8]) -> Result<Vec<VpkEntry>, String> {
    let mut c = Cursor { buf: tree, pos: 0 };
    let mut entries = Vec::new();

    loop {
        let ext = c.cstr()?;
        if ext.is_empty() {
            break;
        }
        loop {
            let dir = c.cstr()?;
            if dir.is_empty() {
                break;
            }
            loop {
                let name = c.cstr()?;
                if name.is_empty() {
                    break;
                }
                let crc32 = c.u32()?;
                let preload_len = c.u16()?;
                let archive_index = c.u16()?;
                let offset = c.u32()?;
                let length = c.u32()?;
                let term = c.u16()?;
                if term != TERMINATOR {
                    return Err(crate::tr!(
                        "terminador inválido 0x{term:04X} en {name}",
                        "invalid terminator 0x{term:04X} in {name}"
                    ));
                }
                let preload = c.bytes(preload_len as usize)?.to_vec();
                entries.push(VpkEntry {
                    path: join_path(&dir, &name, &ext),
                    crc32,
                    archive_index,
                    offset,
                    length,
                    preload,
                });
            }
        }
    }
    Ok(entries)
}

/// `" "` significa "vacío" (carpeta raíz o archivo sin extensión).
fn join_path(dir: &str, name: &str, ext: &str) -> String {
    let mut p = String::new();
    let dir = dir.trim_matches('/');
    if dir != " " && !dir.is_empty() {
        p.push_str(dir);
        p.push('/');
    }
    p.push_str(name);
    if ext != " " {
        p.push('.');
        p.push_str(ext);
    }
    p
}

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.buf.len())
            .ok_or(crate::t!("el índice termina antes de tiempo", "the index ends too early"))?;
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }

    fn cstr(&mut self) -> Result<String, String> {
        let rest = &self.buf[self.pos..];
        let len = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or(crate::t!("texto sin terminar en el índice", "unterminated text in the index"))?;
        let s = String::from_utf8_lossy(&rest[..len]).into_owned();
        self.pos += len + 1;
        Ok(s)
    }
}

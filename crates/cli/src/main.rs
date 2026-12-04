use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use l4d2mm_core::addon::is_addon_metadata;
use l4d2mm_core::vpk::{VpkArchive, VpkBuilder, WriteReport, extract_all, normalize_path};

mod manage;

#[derive(Parser)]
#[command(name = "l4d2mm", version, about = "Herramienta de addons VPK para Left 4 Dead 2")]
struct Cli {
    /// Archivo de perfil (por defecto en la carpeta de configuración del usuario).
    #[arg(long, global = true)]
    profile: Option<PathBuf>,
    /// Carpeta "Left 4 Dead 2" (si no, se detecta sola).
    #[arg(long, global = true)]
    game: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(flatten)]
    Manage(manage::ManageCmd),
    /// Muestra un resumen del VPK (versión, archivos, tamaño, chunks).
    Info { vpk: PathBuf },
    /// Lista los archivos del VPK: tamaño, CRC32 y ruta.
    List { vpk: PathBuf },
    /// Extrae el VPK en una carpeta.
    Extract { vpk: PathBuf, out: PathBuf },
    /// Empaqueta una carpeta como <nombre>_dir.vpk + chunks.
    Pack {
        folder: PathBuf,
        /// Carpeta de salida.
        #[arg(short, long)]
        out: PathBuf,
        #[command(flatten)]
        opts: PackOpts,
    },
    /// Fusiona varios addons .vpk directo en un pak (sin extraer).
    /// El orden importa: si dos addons traen el mismo archivo, gana el primero.
    Build {
        #[arg(required = true)]
        vpks: Vec<PathBuf>,
        /// Carpeta de salida.
        #[arg(short, long)]
        out: PathBuf,
        #[command(flatten)]
        opts: PackOpts,
    },
}

#[derive(clap::Args)]
struct PackOpts {
    /// Nombre del set (genera <nombre>_dir.vpk, <nombre>_000.vpk...).
    #[arg(long, default_value = "pak01")]
    name: String,
    /// Tamaño máximo de cada chunk en MB.
    #[arg(long, default_value_t = 200)]
    chunk_mb: u64,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Manage(cmd) => manage::run(cmd, cli.profile, cli.game)?,
        Command::Info { vpk } => {
            let a = open(&vpk)?;
            println!("Archivo:   {}", vpk.display());
            println!("Versión:   {}", a.version());
            println!("Archivos:  {}", a.entries().len());
            println!("Tamaño:    {}", human(a.total_size()));
            let chunks = a.chunk_indices();
            if chunks.is_empty() {
                println!("Chunks:    ninguno (todo dentro del archivo)");
            } else {
                println!("Chunks:    {chunks:?}");
            }
            let info = a.find("addoninfo.txt").is_some();
            println!("addoninfo: {}", if info { "sí" } else { "no" });
        }
        Command::List { vpk } => {
            let a = open(&vpk)?;
            println!("{:>12}  {:>8}  {:>5}  {:>10}  {:>4}  ruta", "tamaño", "crc32", "chunk", "offset", "pre");
            for e in a.entries() {
                let chunk = if e.is_embedded() { "dir".to_string() } else { e.archive_index.to_string() };
                println!(
                    "{:>12}  {:08x}  {:>5}  {:>10}  {:>4}  {}",
                    e.size(),
                    e.crc32,
                    chunk,
                    e.offset,
                    e.preload.len(),
                    e.path
                );
            }
        }
        Command::Extract { vpk, out } => {
            let a = open(&vpk)?;
            let report = extract_all(&a, &out, |_, _, _| {})
                .with_context(|| format!("no se pudo extraer {}", vpk.display()))?;
            println!(
                "Extraídos {} archivos ({}) en {}",
                report.files,
                human(report.bytes),
                out.display()
            );
            if !report.crc_mismatches.is_empty() {
                println!("AVISO: {} archivos con CRC32 distinto al índice:", report.crc_mismatches.len());
                for p in &report.crc_mismatches {
                    println!("  {p}");
                }
            }
        }
        Command::Pack { folder, out, opts } => {
            let mut b = VpkBuilder::new().chunk_size(opts.chunk_mb * 1024 * 1024);
            b.add_dir(&folder, |p| !is_addon_metadata(p))
                .with_context(|| format!("no se pudo leer {}", folder.display()))?;
            let report = b.write(&out, &opts.name, |_, _, _| {})?;
            print_write(&report);
        }
        Command::Build { vpks, out, opts } => {
            let archives = vpks.iter().map(open).collect::<Result<Vec<_>>>()?;
            let mut b = VpkBuilder::new().chunk_size(opts.chunk_mb * 1024 * 1024);
            // ruta normalizada -> (addon ganador, crc, tamaño)
            let mut winners: HashMap<String, (usize, u32, u64)> = HashMap::new();
            let mut identical = 0usize;
            let mut conflicts: Vec<(String, usize, usize)> = Vec::new();

            for (ai, a) in archives.iter().enumerate() {
                for (ei, e) in a.entries().iter().enumerate() {
                    if is_addon_metadata(&e.path) {
                        continue;
                    }
                    let key = normalize_path(&e.path)?;
                    if b.add_archive_entry(a, ei)? {
                        winners.insert(key, (ai, e.crc32, e.size()));
                    } else {
                        let (w, crc, size) = winners[&key];
                        if crc == e.crc32 && size == e.size() {
                            identical += 1;
                        } else {
                            conflicts.push((key, w, ai));
                        }
                    }
                }
            }

            let report = b.write(&out, &opts.name, |_, _, _| {})?;
            print_write(&report);
            let name = |i: usize| vpks[i].file_name().unwrap_or_default().to_string_lossy().into_owned();
            println!("Duplicados idénticos omitidos: {identical}");
            println!("Conflictos (ganó el primero): {}", conflicts.len());
            for (path, w, l) in &conflicts {
                println!("  {path}\n      gana {}  /  pierde {}", name(*w), name(*l));
            }
        }
    }
    Ok(())
}

fn print_write(r: &WriteReport) {
    println!("Empaquetados {} archivos ({}):", r.files, human(r.bytes));
    for p in &r.outputs {
        println!("  {}", p.display());
    }
    if !r.crc_mismatches.is_empty() {
        println!("AVISO: {} archivos de origen con CRC32 distinto al índice", r.crc_mismatches.len());
    }
}

fn open(vpk: &PathBuf) -> Result<VpkArchive> {
    VpkArchive::open(vpk).with_context(|| format!("no se pudo abrir {}", vpk.display()))
}

pub(crate) fn human(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

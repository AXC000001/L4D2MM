<p align="center"><img src="crates/gui/assets/icon.png" width="128" alt="L4D2MM"></p>

<h1 align="center">L4D2MM</h1>

<p align="center"><b>Organiza tus addons de Left 4 Dead 2 y júntalos en un solo pak01.</b><br>
Programa libre y gratuito para Windows (GPL-3.0).</p>

---

## ¿Qué hace?

Left 4 Dead 2 carga cada addon `.vpk` por separado y, cuando dos traen el mismo archivo (el mismo modelo,
textura o sonido), no siempre gana el que tú quieres. L4D2MM:

- **Lista tus addons en orden de prioridad**: arriba gana. Arrastra para reordenar, agrúpalos y actívalos o
  desactívalos con un clic.
- **Muestra los conflictos** (qué addons pisan los mismos archivos) y te deja elegir quién gana cada uno.
- **Junta todo en un solo `pak01`** dentro de una carpeta `custom_mods` y la registra en `gameinfo.txt`
  con **una sola línea**. Tus `.vpk` originales no se tocan.
- **Restaurar vanilla** quita esa línea y deja el juego como estaba.
- Perfiles, deshacer/rehacer, excluir archivos sueltos de un addon, vista previa de texturas (VTF),
  imágenes y textos, y compartir tu lista con un amigo como un código.

## Descargar y usar

1. Descarga `L4D2MM.exe` de la página de [Releases](https://github.com/AXC000001/L4D2MM/releases/latest).
   No necesita instalación: es un solo archivo.
2. Ábrelo. Busca solo la carpeta de Left 4 Dead 2 (si no, elígela en **Configuración**).
3. Agrega tus addons con **Agregar .vpk**, **Agregar carpeta** o **Del juego** (los que ya tienes del
   Workshop), o arrastrándolos a la ventana.
4. Ordénalos, revisa la pestaña **Conflictos** y pulsa **Aplicar al juego** con el juego cerrado.
5. Si los mismos addons siguen activos en el menú *Complementos* del juego se cargarían dos veces: la app
   te avisa y puede desactivarlos ahí por ti.

> Windows puede mostrar «Windows protegió su PC» porque el programa no está firmado.
> Pulsa *Más información → Ejecutar de todas formas*. El código está aquí para quien quiera revisarlo.

### En Linux y Steam Deck

1. Descarga `L4D2MM-x86_64.AppImage` de [Releases](https://github.com/AXC000001/L4D2MM/releases/latest).
2. Dale permiso de ejecución: clic derecho → *Propiedades* → *Permisos* → «Es ejecutable»
   (o en una terminal: `chmod +x L4D2MM-x86_64.AppImage`).
3. Doble clic para abrirlo. En el Steam Deck úsalo en el **Modo Escritorio**.

Funciona en cualquier distro de 64 bits desde 2020 (Ubuntu 20.04, Debian 11, Fedora, Arch, Mint, SteamOS…),
con el L4D2 nativo de Linux. Si no abre con doble clic, en una terminal prueba
`./L4D2MM-x86_64.AppImage --appimage-extract-and-run`. También hay un `.tar.gz` con el programa suelto.

En escritorios con Wayland la ventana abre por XWayland para que funcione arrastrar addons y salga el
icono. Si con escala de pantalla de 125 % o 150 % se ve borrosa, ábrela con `L4D2MM_WAYLAND=1` (así no
se puede arrastrar, usa los botones Agregar).

## Antes de usarlo, ten en cuenta

- **VAC:** L4D2MM no toca el juego mientras corre (ni su memoria ni su código); solo arma archivos de
  contenido, como cualquier addon. VAC detecta trampas que se meten en el juego, no addons. Aun así,
  nadie fuera de Valve puede prometer nada sobre sus reglas.
- **Servidores con `sv_consistency`** pueden sacarte (no banearte) si cambias modelos o scripts. Sonidos y
  texturas normalmente pasan.
- Si Steam verifica o actualiza el juego puede quitar la línea de `gameinfo.txt`. La app lo detecta y te
  ofrece **Re-aplicar**.
- Antes de desinstalar, usa **Restaurar vanilla**.

## ¿Dónde guarda las cosas?

| Qué | Dónde |
|---|---|
| Perfiles, ajustes y registro (`l4d2mm.log`) | Windows: `%APPDATA%\l4d2mm\` · Linux: `~/.config/l4d2mm/` |
| El pak01 generado | `Left 4 Dead 2\custom_mods\` (o el nombre que elijas) |
| Copia de seguridad de `gameinfo.txt` | `left4dead2\gameinfo.txt.l4d2mm.bak` |

El registro sirve para reportar problemas. Ojo: incluye rutas de tu PC, revísalo antes de compartirlo.

**Internet:** la app solo se conecta a `api.github.com` para ver si hay una versión nueva (se puede apagar
en Configuración) y, al compartir, no envía nada: el código lo copias y lo pegas tú.

## Compilar desde el código

Necesitas [Rust](https://rustup.rs) (versión estable reciente).

```sh
cargo build --release -p l4d2mm-gui   # → target/release/L4D2MM.exe
cargo test --workspace
```

El `.exe` de los Releases lo compila GitHub Actions (`.github/workflows/release.yml`) a partir de este código,
al subir una etiqueta `vX.Y.Z`; junto al `.exe` va su huella SHA-256. Para compilarlo igual en tu PC usa
`tools/release.ps1`: quita del ejecutable las rutas de tu PC. En Linux, `bash tools/release.sh` hace lo
mismo y además arma el AppImage (en `target/dist/`).

También hay una herramienta de consola, `l4d2mm` (`cargo run -p l4d2mm -- --help`), con los mismos pasos:
`detect`, `add`, `ls`, `mv`, `conflicts`, `prefer`, `apply`, `restore`, y utilidades de VPK
(`info`, `list`, `extract`, `pack`, `build`).

| Carpeta | Qué hay |
|---|---|
| `crates/core` | Lector/escritor VPK, fusión, perfiles, `gameinfo.txt`, VTF, compartir |
| `crates/gui` | La ventana (egui) |
| `crates/cli` | La herramienta de consola |
| `tools/icongen` | Dibuja el icono |

El plan de trabajo y las decisiones de diseño están en [`PLAN.md`](PLAN.md).

## Licencia

[GPL-3.0](LICENSE). Puedes usarlo, estudiarlo, cambiarlo y compartirlo; si compartes una versión
modificada, también debe ser libre y con su código.

L4D2MM es un proyecto de fans y **no está afiliado ni respaldado por Valve**. Left 4 Dead 2, Steam y
sus logotipos son marcas de Valve Corporation.

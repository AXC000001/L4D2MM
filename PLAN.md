# L4D2MM — L4D2 Mod Merger (Rust) — Planos y plan de trabajo

> App de escritorio en Rust (Windows 11 primero, Linux después) que toma addons `.vpk` de Left 4 Dead 2,
> los extrae, los fusiona resolviendo conflictos y genera `pak01_dir.vpk` + `pak01_000.vpk…` en una
> carpeta de la raíz del juego registrada en `gameinfo.txt`, para que funcionen en Versus/online.
>
> Es la misma idea que la versión en Python (vpk.exe + response file), pero **sin vpk.exe ni response
> file**: la app lleva su propio lector/escritor de VPK.

Nombre provisional del proyecto: `l4d2mm`. Objetivo: Windows 10/11, Linux y Steam Deck.

---

## 0. DECISIÓN 2026-12-04 — Diseño v2: fusión directa (manda sobre todo lo demás)

Se reemplaza el flujo de 3 carpetas físicas por **fusión directa**:

```
addons .vpk ──leer solo el índice (ruta, tamaño, CRC32)──► mapa en memoria: ruta → addon ganador
                                                              │ conflictos resueltos aquí
                                                              ▼
                                  pak01_dir.vpk + pak01_000.vpk... escritos copiando directo
                                  desde los .vpk originales → custom_mods/ + gameinfo.txt
```

- **Sin carpetas 2 y 3.** Extraer a carpeta queda como botón opcional **"Exportar a carpeta"** (depurar/revisar).
- Duplicado idéntico = misma ruta + mismo tamaño + mismo CRC32 (del índice, sin leer datos).
- Conflictos se calculan al instante al marcar/desmarcar addons.
- **UI de una sola pantalla**: lista de addons (checkbox + orden por arrastre + miniatura), panel de
  conflictos, barra de estado, botón **Aplicar al juego**. Selector de **perfiles** arriba.
- Extras: vigilar `addons/workshop` para mostrar mods nuevos; al aplicar, desactivar en
  `addonlist.txt` los addons que van dentro del pak (evita doble carga).
- Se mantiene: carpeta en la raíz + línea en `gameinfo.txt`, pak01 multi-chunk, reglas de conflicto (3.3).
- El método viejo (3 carpetas) es el respaldo conocido que funciona si este falla.

Las secciones 1, 3.2, 3.3 paso 7 y Fase 3 de abajo describen el diseño viejo; donde choquen, manda esta sección.

---

## 1. Flujo de la app (diseño viejo: las 3 carpetas = 4 pestañas)

```
[Pestaña 1: EXTRAER]
  Carpeta 1 (ORIGEN)   → .vpk del usuario o left4dead2/addons(/workshop). Solo lectura, nunca se toca.
        │  el usuario marca qué addons usar → [Iniciar]
        ▼
  Carpeta 2 (EXTRAÍDO) → una subcarpeta por addon:  <id>/materials, models, sound, addoninfo.txt...
        │
[Pestaña 2: FUSIONAR]
        │  la app copia todo a la carpeta 3 según prioridades; pregunta en conflictos
        ▼
  Carpeta 3 (FUSIONADO) → un solo árbol con el contenido de todos los addons
        │
[Pestaña 3: EMPAQUETAR]
        │  escritor VPK propio → pak01_dir.vpk + pak01_000.vpk, pak01_001.vpk...
        ▼
[Pestaña 4: APLICAR]
  <raíz L4D2>/custom_mods/pak01_*.vpk   +  línea "Game custom_mods" en gameinfo.txt (con backup)
```

Pestaña extra: **Configuración** (rutas de las 3 carpetas, ruta del juego, tamaño de chunk).

---

## 2. Arquitectura

Workspace de Cargo con 3 crates. Toda la lógica vive en `core`; la GUI y la CLI solo la llaman.

```
l4d2mm/
├─ Cargo.toml                 (workspace)
├─ crates/
│  ├─ core/                   (librería, sin UI)
│  │  └─ src/
│  │     ├─ lib.rs
│  │     ├─ vpk/
│  │     │  ├─ mod.rs         tipos comunes (VpkEntry, VpkIndex)
│  │     │  ├─ read.rs        leer/extraer VPK v1 y v2, single y multi-chunk
│  │     │  └─ write.rs       escribir VPK v1 multi-chunk
│  │     ├─ steam.rs          detectar Steam/L4D2 (steamlocate + libraryfolders.vdf)
│  │     ├─ extract.rs        pestaña 1: carpeta 1 → carpeta 2
│  │     ├─ addoninfo.rs      leer addoninfo.txt (título, autor, descripción)
│  │     ├─ merge.rs          pestaña 2: carpeta 2 → carpeta 3 + detección de conflictos
│  │     ├─ pack.rs           pestaña 3: carpeta 3 → pak01_*.vpk
│  │     ├─ apply.rs          pestaña 4: mover paks + gameinfo.txt
│  │     ├─ gameinfo.rs       edición quirúrgica de gameinfo.txt + backup/restaurar
│  │     ├─ manifest.rs       estado guardado (JSON): addons, prioridades, decisiones
│  │     ├─ config.rs         rutas y opciones (JSON)
│  │     └─ error.rs          tipos de error (thiserror)
│  ├─ cli/                    para probar el core sin GUI (fases 0–2)
│  └─ gui/                    egui/eframe (fase 3)
└─ tests/fixtures/            addons .vpk de prueba
```

**GUI elegida: egui/eframe** (100% Rust, sin dependencias extra en Linux, fácil de iterar).

Crates: `steamlocate`, `keyvalues-parser`, `walkdir`, `crc32fast`, `blake3`, `serde` + `serde_json`,
`thiserror` + `anyhow`, `rfd` (diálogos de carpeta), `eframe`/`egui`, `sysinfo` (detectar juego abierto).

---

## 3. Planos técnicos

### 3.1 Formato VPK (lo que reemplaza a vpk.exe)

Todo little-endian.

**Cabecera v1 (12 bytes)**
| Campo | Tipo | Valor |
|---|---|---|
| signature | u32 | `0x55AA1234` |
| version | u32 | `1` |
| tree_size | u32 | bytes del árbol |

**Cabecera v2 (28 bytes)** = v1 + `file_data_section_size`, `archive_md5_section_size`,
`other_md5_section_size`, `signature_section_size` (u32 cada uno). Solo hay que **leerla**; escribimos v1.

**Árbol** (3 niveles, cada string termina en `\0`, cada nivel termina con un string vacío `\0`):
```
por cada extensión   ("vmt", "mdl"...; sin extensión = " ")
  por cada carpeta   ("materials/models/weapons"; raíz = " ")
    por cada archivo ("v_rifle"  — sin extensión)
      CRC32           u32   (del archivo completo)
      PreloadBytes    u16   (escribimos 0)
      ArchiveIndex    u16   (n.º de chunk; 0x7FFF = datos dentro del _dir.vpk)
      EntryOffset     u32   (offset dentro del chunk)
      EntryLength     u32   (tamaño)
      Terminator      u16   0xFFFF
      [PreloadBytes bytes de datos]
```

**Reglas al escribir**
- Rutas en **minúsculas** y con `/`.
- Siempre multi-chunk, como los oficiales: `pak01_dir.vpk` (cabecera + árbol) y `pak01_000.vpk`,
  `pak01_001.vpk`… con los datos.
- Tamaño de chunk configurable (default 200 MB). Un archivo nunca se parte entre chunks.
- Orden determinista (ordenado por extensión → carpeta → nombre) para que dos builds iguales den bytes iguales.

**Reglas al leer**
- Validar firma, versión y que offsets/tamaños no salgan del archivo → error claro por addon.
- Soportar `0x7FFF` (datos en el propio archivo: así vienen casi todos los addons) y multi-chunk.
- Verificar CRC32 al extraer (aviso si no coincide).
- Proteger contra rutas maliciosas (`..`, rutas absolutas) al escribir en disco.

### 3.2 Extracción (pestaña 1)
- Carpeta 2 → `<carpeta2>/<id>/` donde `id` = ID de Workshop si el archivo es `workshop/123456.vpk`,
  si no, nombre del archivo saneado + 6 caracteres del hash blake3.
- Leer `addoninfo.txt` y `addonimage.jpg` de cada addon → guardarlos en el manifest para mostrarlos
  en la UI. Si faltan o están rotos: usar el nombre del archivo. Nunca es un error fatal.
- Addon ya extraído con el mismo hash → se salta.

### 3.3 Fusión y conflictos (pestaña 2)
1. Recorrer cada `<carpeta2>/<id>/`, normalizar rutas a minúsculas.
2. **Excluir siempre**: `addoninfo.txt`, `addonimage.jpg`, `addonimage.vtf`.
3. Mapa `ruta → [(addon, tamaño, hash)]`.
4. Misma ruta y **mismo hash** → duplicado idéntico, se copia uno sin preguntar.
5. Misma ruta y **hash distinto** → conflicto real:
   - **Lista de prioridad de addons** (el usuario la ordena). Por defecto, gana el addon más alto
     **con todos sus archivos en conflicto** (no se mezclan piezas).
   - Diálogo por par de addons: *Gana A / Gana B / Omitir / Elegir archivo por archivo*, con
     casilla "recordar esta decisión".
   - **Grupos de modelo**: `.mdl .vvd .vtx .dx90.vtx .sw.vtx .phy` del mismo nombre deben salir del
     mismo addon; si el usuario los separa → advertencia.
   - **Archivos combinables** (`particles/particles_manifest.txt`, `scripts/game_sounds*.txt`,
     `scripts/soundmixers.txt`, `missions/*.txt`): advertir que reemplazar uno rompe el otro.
6. Las decisiones se guardan en el manifest → reconstruir no vuelve a preguntar.
7. Copiar a carpeta 3 (hardlink si está en el mismo disco, si no copia normal). La carpeta 3 se
   borra y se regenera completa en cada fusión.

### 3.4 Empaquetado (pestaña 3)
- Escritor VPK (3.1) sobre la carpeta 3, con barra de progreso y botón cancelar.
- Se genera en una carpeta temporal; si algo falla, no se toca nada del juego.

### 3.5 Aplicar (pestaña 4)
- Bloquear si `left4dead2.exe` está abierto.
- Mover los paks viejos de `custom_mods/` a `custom_mods/.bak/`, poner los nuevos (rename).
- `gameinfo.txt` (`<raíz>/left4dead2/gameinfo.txt`):
  - Backup la primera vez → `gameinfo.txt.l4d2mm.bak`.
  - Insertar **una sola línea** antes de `Game update` (la primera línea `Game` de `SearchPaths`),
    sin tocar el resto del archivo:
    ```
    Game    custom_mods    // l4d2mm
    ```
  - El comentario `// l4d2mm` sirve para detectar si nuestra línea sigue ahí.
- Al abrir la app: si la línea desapareció (Steam verificó/actualizó) → botón **Re-aplicar**.
- Botón **Restaurar vanilla**: quita la línea, restaura backup, opcionalmente borra `custom_mods/`.
- Avisar si esos mismos addons siguen activos en `addons/` (`addonlist.txt`) → se cargarían dos veces.

### 3.6 Manifest (`manifest.json`, en la carpeta de datos de la app)
```json
{
  "addons": [
    { "id": "123456789", "source": "A:/.../addons/workshop/123456789.vpk",
      "blake3": "...", "title": "AK-47 Remake", "author": "...", "priority": 0, "enabled": true }
  ],
  "decisions": [
    { "winner": "123456789", "loser": "987654321", "scope": "addon" },
    { "path": "models/v_models/v_rifle_ak47.mdl", "winner": "987654321", "scope": "file" }
  ],
  "last_build": { "files": 1234, "bytes": 456789012, "chunks": 3, "at": "2026-12-04T20:00:00Z" }
}
```

### 3.7 Catálogo de errores
| Error | Qué hace la app |
|---|---|
| VPK corrupto / firma o versión desconocida | Lo marca en rojo y sigue con los demás |
| `addoninfo.txt` ausente o roto | Usa el nombre del archivo |
| Addon sin carpetas reconocibles (`materials`, `models`, `sound`, `scripts`…) | Advierte; si todo está dentro de una carpeta extra, ofrece "desenvolver" |
| Espacio insuficiente | Revisa antes de empezar y lo dice con cifras |
| Sin permiso de escritura | Mensaje claro + sugerir otra ruta |
| Rutas largas / con acentos en Windows | Soporte de rutas largas; avisa si falla |
| L4D2 abierto | Permite extraer/fusionar/empaquetar, bloquea Aplicar |
| Antivirus bloquea un archivo | Reintenta 3 veces y luego informa |
| Corte a mitad de Aplicar | Al abrir, detecta el estado incompleto y restaura el `.bak` |
| `gameinfo.txt` revertido por Steam | Botón Re-aplicar |

---

## 4. Plan de trabajo

Cada fase termina con algo que se puede probar. **(Tú)** = prueba que haces tú en el juego.

### Fase 0 — Base y lector VPK
- [x] Instalar Rust (`rustup`), crear el workspace (core + cli; la gui se crea en Fase 3).
- [x] `vpk/read.rs`: leer cabecera v1/v2, árbol, `0x7FFF` y multi-chunk.
- [x] CLI: `l4d2mm info|list|extract`.
- [x] Tests con VPK sintéticos (`crates/core/tests/read.rs`, 9 tests) y 3 addons reales.

**Hecho 2026-12-04:** los 3 addons de `Addons/` (290 archivos) extraen idénticos (SHA256) a `vpk.exe`.

**Listo cuando:** la extracción de nuestros addons da los mismos archivos (mismo hash) que `vpk.exe`.

### Fase 1 — Escritor VPK (la pieza clave)
- [x] `vpk/write.rs`: v1 multi-chunk, CRC32, rutas en minúsculas, orden determinista.
- [x] **Diseño v2:** el escritor recibe una lista `ruta → origen` donde el origen puede ser un archivo
      dentro de otro `.vpk` (copia directa de bytes) o un archivo suelto.
- [x] CLI: `l4d2mm build a.vpk b.vpk c.vpk -o <salida>` (fusiona directo, gana el primero)
      y `l4d2mm pack <carpeta> -o <salida>` (`--name`, `--chunk-mb`).
- [x] Test: empaquetar → leer con nuestro lector → mismos archivos (`tests/write.rs`, 8 tests).
- [x] `vpk.exe l pak01_dir.vpk` lista todo sin errores.

**Hecho 2026-12-04:** con la misma carpeta, nuestro pak tiene el mismo índice (ruta, CRC32, tamaño) que el
que genera `vpk.exe -M`. Fusión de los 3 addons de prueba: 287 archivos idénticos.
**Ojo:** `vpk.exe` extrae en blanco los paks multi-chunk (incluso los suyos) → no usarlo como juez de
extracción multi-chunk; usar comparación de índice.
- [x] **Prueba en juego (2026-12-04):** con los addons del workshop desactivados, `custom_mods/` con nuestro
      pak01 + `Game custom_mods` antes de `Game update` → los mods **funcionan en local y en Versus online**.
      El juego no escribió nada dentro de `custom_mods/` (aunque sea el primer `Game`).

**FASE 1 COMPLETA.**
- [ ] **(Tú)** Poner el pak en `custom_mods/`, editar `gameinfo.txt` a mano y probar un addon de armas
      en una partida local y en Versus.

**Listo cuando:** el juego carga nuestro pak igual que el que hacía la versión en Python.

### Fase 2 — Pipeline completo por CLI
- [x] `steam.rs`: detectar L4D2 con `steamlocate` (sin rutas fijas) + detectar si el juego está abierto (`sysinfo`).
- [x] `kv.rs` (lector tolerante de KeyValues, UTF-8/UTF-16) + `addon.rs` (addoninfo) + `profile.rs` (perfil JSON
      en `%APPDATA%\l4d2mm\profile.json`: addons en orden de prioridad, activos, decisiones).
- [x] `merge.rs`: plan desde los índices; duplicados idénticos por CRC32+tamaño; prioridad por orden;
      `prefer` por ruta (en modelos aplica a todo el modelo); avisos de archivos combinables, modelos
      partidos y decisiones que ya no aplican; excluye addoninfo/addonimage.
- [x] `gameinfo.rs` + `apply.rs`: backup (sin nuestra línea) la primera vez, insertar/quitar solo una línea
      (respeta CRLF, reconoce la línea puesta a mano), restaurar, aviso de doble carga vía `addonlist.txt`.
- [x] CLI: `detect`, `status`, `add`, `rm`, `ls`, `mv`, `enable`, `disable`, `conflicts`, `prefer`, `unprefer`,
      `apply`, `restore [--delete-paks]` (+ `info`, `list`, `extract`, `pack`, `build`). Opciones `--profile`, `--game`.
- [x] Tests: 34 (unitarios + `tests/manage.rs` con un juego falso).

**Hecho 2026-12-04:** detecta L4D2 en una biblioteca de Steam fuera de `C:`, lee los títulos de los 3 addons, y sobre una copia de tu
`gameinfo.txt`/`addonlist.txt`: `apply` genera un pak idéntico (SHA256) al de la Fase 1 y `restore` deja el
gameinfo byte a byte como el original. Pendiente: `apply` sobre la instalación real (decisión del usuario).
Licencia: GPL-3.0 (`LICENSE`); dependencias revisadas: MIT/Apache/MPL-2.0, todas compatibles.

**Listo cuando:** con comandos se hace todo el flujo de 3 carpetas y el juego arranca con los mods;
`restore` deja `gameinfo.txt` idéntico al original.

### Fase 3 — GUI (Windows 10/11)
> Diseño v2: una sola pantalla (lista + conflictos + Aplicar) con perfiles y botón "Exportar a carpeta",
> en lugar de las 4 pestañas descritas abajo.

- [x] Crate `crates/gui` (egui/eframe 0.38) → `l4d2mm-gui.exe`. Una sola pantalla + ventana de Configuración
      (carpeta del juego: detectar/elegir, carpeta de mods, tamaño de chunk).
- [x] Perfiles: selector arriba, Nuevo (vacío o copia), Borrar. "Principal" = `profile.json` (el mismo de la CLI);
      los demás en `%APPDATA%\l4d2mm\profiles\<nombre>.json`. Se guarda solo al cambiar algo.
- [x] Lista de addons: checkbox, miniatura (`addonimage.jpg` del vpk o el `.jpg` de al lado, como en workshop;
      detecta PNG/GIF disfrazados de .jpg), título/autor/tamaño, ▲▼, arrastrar por las rayitas ☰ para ordenar
      (arrastre propio, probado con ratón simulado vía `egui_kittest`), quitar, buscar.
      Agregar: botones .vpk/carpeta, arrastrar archivos a la ventana, "Del juego (N nuevos)" (addons/ y workshop/).
      Addons que no abren → en rojo con el error; bloquean Aplicar.
- [x] Panel de conflictos al instante: grupos ganador/perdedores, "Que gane X en estos N", selector por archivo,
      ↺ quitar decisión, avisos (combinables, modelo partido, decisiones que ya no aplican).
- [x] Barra inferior: Aplicar al juego, Restaurar vanilla (con opción de borrar pak01), Exportar a carpeta;
      estado (juego abierto, línea en gameinfo, pak01), Re-aplicar si Steam quitó la línea, aviso de doble carga.
- [x] Trabajo pesado en hilos (análisis, estado del juego cada 4 s, agregar, aplicar, exportar) con barra
      de progreso y **Cancelar** (core: `VpkBuilder::cancel_flag`, `apply::apply_with`, `apply::export`).
- [x] Tests: 41 (nuevos: cancelar no deja nada a medias, exportar, nombres de perfil, arrastrar para ordenar).

**Hecho 2026-12-04:** la ventana abre con tu perfil real, muestra los 3 addons con miniatura, detecta el juego y
el estado; con addons de prueba en conflicto muestra grupos y avisos. Para pruebas: `L4D2MM_CONFIG_DIR=<carpeta>`
usa otra carpeta de perfiles y `L4D2MM_SCREENSHOT=<archivo.png>` guarda una captura de la ventana y la cierra.
- [ ] **(Tú)** Probar con el ratón: elegir ganador de un conflicto, Aplicar, Restaurar,
      Exportar; y luego el juego en local/Versus.

**Listo cuando:** el flujo completo se hace sin consola.

### Fase 4 — Pulido

**Hecho 2026-12-04 (calidad de vida en la GUI):**
- [x] "Del juego": diálogo con foto, título, autor, tamaño, buscador, "solo marcados", clic en la fila para marcar;
      se va llenando en segundo plano (290 addons sin congelar la ventana).
- [x] Arrastre en vivo: la fila agarrada flota bajo el ratón, las demás se acomodan al momento, la lista se
      desplaza sola cerca de los bordes; el perfil solo cambia al soltar.
- [x] Clic derecho en un addon: abrir carpeta contenedora, ver en el Steam Workshop, copiar ruta,
      mover arriba/abajo del todo, activar/desactivar, quitar. También en "Del juego".
- [x] Miniatura grande al pasar el ratón; miniaturas sin deformar. Activar/Desactivar todos. Borrar búsqueda.
- [x] Configuración explicada: tamaño de parte del pak01 limitado a 32–1024 MB (por defecto 200, botón
      Restablecer) y botones "Abrir" para la carpeta del juego, de mods y de perfiles.
- [x] Tests GUI: 6 (arrastres, no cambia hasta soltar, menú de clic derecho).

**Hecho 2026-12-04 (segunda tanda de calidad de vida):**
- [x] Botón "Desactivarlos en el juego" en el aviso de doble carga: pone "0" en `addonlist.txt`, guarda
      `addonlist.txt.l4d2mm.bak` la primera vez y se niega si el juego está abierto (`core::addonlist`).
- [x] Deshacer / Rehacer (Ctrl+Z, Ctrl+Y o Ctrl+Shift+Z; botones arriba): agregar, quitar, mover, arrastrar,
      activar y decisiones de conflictos. Hasta 100 pasos; se reinicia al cambiar de perfil.
- [x] Atajos: Ctrl+F buscar, ↑/↓ seleccionar, Alt+↑/↓ mover, Espacio activar, Supr quitar, Esc deseleccionar.
      Menú "Atajos de teclado" con la lista.
- [x] Pestaña "Detalles" del addon seleccionado: foto grande, autor/versión, botones, rivales (le gana / pierde),
      descripción del addoninfo y lista de archivos con filtro (⚠ = en conflicto).
- [x] Marca "⚠ N" en cada addon con conflictos y casilla "Solo con conflictos"; "Ver estos conflictos" filtra
      la pestaña Conflictos por ese addon.
- [x] "Hay cambios sin aplicar": Aplicar guarda la huella del perfil en `custom_mods/l4d2mm_aplicado.txt`
      y la barra de abajo la compara (también detecta addons actualizados por el Workshop).
- [x] Se arrastra agarrando cualquier parte de la fila (las rayitas siguen ahí); al agarrar queda seleccionado.
      Doble clic en la fila = activar/desactivar.
- [x] Tests: 53 en total (core 13 unitarios + 12 de manage + 9 read + 8 write; GUI 11).

**Hecho 2026-12-04 (tercera tanda):**
- [x] Fix: con la ventana angosta se cortaban ▲▼✖. Ahora la fila dibuja primero los botones y el ⚠; el título
      y el texto de abajo se recortan con "…". El texto de ayuda de arriba también se recorta, y los botones
      de agregar bajan a otra línea si no caben.
- [x] Selección múltiple: Ctrl+clic, Mayús+clic, Mayús+↑/↓, Ctrl+A. Barra "N seleccionados" con Activar,
      Desactivar, Grupo, Arriba, Abajo, Quitar. Espacio, Supr, Alt+↑/↓ y el clic derecho actúan sobre todos.
      Si arrastras uno de los seleccionados, se mueven todos juntos (`Profile::move_block`).
- [x] Grupos: `AddonRecord.group` (solo organiza la lista, no cambia el pak01). Clic derecho → Grupo
      (existente, nuevo, sacar, volver a juntar). Chip de color junto al título; clic en el chip = seleccionar
      el grupo entero (y luego arrastrarlo). El buscador también busca por grupo.
- [x] Menú "Ordenar…": por nombre, más grandes arriba, activos arriba, con conflictos arriba, por grupo
      (orden estable; Ctrl+Z deshace).
- [x] `rustfmt.toml` (líneas de 120) y `cargo fmt` en todo el proyecto. Clippy sin avisos.
- [x] Tests: 61 en total (core 13 unitarios + 14 de manage + 9 read + 8 write; GUI 17).
- Descartado por ahora: historial de lo aplicado.

**Hecho 2026-12-04 (estilo visual "Left 4 Dead"):**
- [x] `crates/gui/src/theme.rs`: todos los colores (negro cálido, rojo sangre de acento, verde/ámbar/rojo
      de estado) y medidas (botones de 28 px, 3 tamaños de letra 19/14/12, esquinas de 6 px). Piezas:
      `primary`, `danger`, `icon`, `tab`, `card`, `help`, `row_frame`, `panel_frame`, `bar_frame`.
- [x] Filas de la lista como tarjetas (la seleccionada con borde rojo); ▲▼× del mismo tamaño.
- [x] Un solo botón rojo fuerte por pantalla: "Aplicar al juego" (y "Agregar"/"Crear" en sus ventanas).
- [x] Configuración ya no es ventanita: es una pestaña del panel derecho, con tarjetas por sección.
- [x] "Addons del juego" se puede mover y cambiar de tamaño, y abre más grande.
- [x] Iconos que salían como emoji de color (✔ ✖ ➕ ▶ ⏫ ⏬) cambiados por símbolos que toman el color del texto.

**Hecho 2026-12-04 (vista previa, compartir, aviso de versión):**
- [x] Clic en un archivo de Detalles: vista previa de VTF (DXT1/3/5 y sin comprimir), imágenes y texto.
- [x] Compartir el perfil como código `L4D2MM-1.…` o archivo `.l4d2mm.json` (solo addons del Workshop, sin
      rutas) e importar el de un amigo (✓/× por addon, botón Suscribirse).
- [x] Aviso opcional de versión nueva (releases de GitHub). Tamaños de interfaz Chico 80 / Normal 90 / Grande 100 %.

**Hecho 2026-12-04 (nombre e icono, cierre de la fase):**
- [x] El proyecto se llama **L4D2MM** (repo `AXC000001/L4D2MM`). Los códigos viejos `MML4D2-1.` se siguen aceptando.
- [x] Icono propio (letras dibujadas con polígonos, `tools/icongen`) en la ventana y dentro del `.exe` (`build.rs`).
- [x] Registro `%APPDATA%\l4d2mm\l4d2mm.log`: todos los avisos y los cierres inesperados; botón "Abrir registro"
      en Configuración. Rota a `.log.old` pasando de 1 MB.
- [x] `L4D2MM.exe` único: release con LTO y runtime de C estático (`.cargo/config.toml`), no pide instalar nada.
- [x] `README.md` para GitHub.
- [x] Aviso de addons duplicados en `addonlist.txt` → es el aviso de doble carga (Fase 3).
- [x] Advertencia de archivos combinables → ya la da `merge.rs` en la pestaña Conflictos.

Pendientes:
- [x] Primer release `v0.1.0` publicado en GitHub (2026-12-05).
- [x] `v0.2.0` (2026-12-05): primera versión con AppImage para Linux y Steam Deck.
- [ ] Resto del catálogo de errores (3.7): espacio insuficiente antes de aplicar, reintentos si el antivirus
      bloquea, detectar un Aplicar cortado a la mitad, "desenvolver" addons con carpeta extra.

### Fase 5 — Linux y Steam Deck
**Análisis 2026-12-05:** casi todo ya es multiplataforma (Rust + egui + rutas con `Path`). Ya funciona:
- Detección: `steamlocate` 2.1 busca Steam nativo, Flatpak y Snap, y lee `libraryfolders.vdf`
  (incluye la microSD del Deck).
- Juego abierto: ya reconoce `hl2_linux` (nativo) y `left4dead2.exe` (si se fuerza Proton).
- Abrir carpetas/enlaces con `xdg-open`; perfiles en `~/.config/l4d2mm/`; rutas de VPK en minúsculas y con `/`;
  `addonlist.txt` con `\` o `/`; aviso de versión por HTTPS sin OpenSSL (rustls).
- Compartir: el código solo lleva IDs del Workshop, así que sirve entre Windows y Linux.

Qué falta (2026-12-05: hechos 5a, 5b y 5d en el código; falta que GitHub Actions lo confirme y probarlo):
- [x] 5a. **Compilar en Linux**: GitHub Actions compila y prueba dentro de Debian 11 (`rust:1-bullseye`,
      glibc 2.31 → corre en Ubuntu 20.04+, Debian 11+, SteamOS, Fedora, Arch…). `cargo test --workspace`
      en Linux y Windows; el paso «Glibc que pide» muestra la versión mínima que exige el programa.
- [x] 5b. **Ajustes de código**:
  - Carpeta de mods en minúsculas en Linux al escribirla en Configuración (`Custom_Mods` ≠ `custom_mods`).
  - Ventana inicial de 1260×760 en Linux (cabe en el Deck); en Windows sigue en 1320×840.
  - "Abrir carpeta contenedora" marca el archivo por D-Bus (`FileManager1.ShowItems` vía `dbus-send`);
    si nadie responde, abre la carpeta con `xdg-open`.
  - Ventana por X11 (XWayland en sesiones Wayland): con Wayland directo winit 0.30 no recibe archivos
    arrastrados ni el escritorio halla el icono. `L4D2MM_WAYLAND=1` fuerza Wayland (por si se ve borrosa).
  - Diálogos de archivo: `rfd` 0.18 ya usa el portal XDG por defecto (sin GTK).
  - `tools/release.sh`: compila sin rutas de la PC y arma AppImage + tar.gz en `target/dist/`.
- [ ] 5c. **(Tú)** Probar en Linux o Steam Deck (Modo Escritorio): detectar, agregar, Aplicar, entrar a una
      partida local, Restaurar. Confirmar que el L4D2 nativo carga `custom_mods` desde `gameinfo.txt`.
- [x] 5d. **Empaquetar**: `L4D2MM-x86_64.AppImage` + `L4D2MM-linux-x86_64.tar.gz` con sus `.sha256`, en el
      mismo Release que el `.exe` (trabajo `release` del workflow). El AppImage no lleva librerías dentro:
      usa las del sistema (X11/Wayland, OpenGL), así funciona con cualquier tarjeta de video. El aviso de
      versión abre la página del Release, donde cada quien baja el suyo. Flatpak, quizá más adelante.

Notas del Steam Deck: la app se usa en Modo Escritorio (no en Modo Juego); el teclado en pantalla sale con
Steam+X. Arrastrar con la pantalla táctil funciona como ratón.

---

## 5. Riesgos y avisos para el usuario final
- Servidores con `sv_consistency` pueden expulsar por modelos/scripts modificados. Sonidos y
  texturas suelen pasar; probar por tipo de mod.
- VAC: la app no toca el juego mientras corre (ni memoria ni código), solo arma archivos de contenido como
  cualquier addon; riesgo prácticamente nulo, pero nadie fuera de Valve puede garantizar sus reglas.
- La app no debe facilitar mods que den ventaja (paredes transparentes, glows exagerados).
- Steam puede revertir `gameinfo.txt` en verificaciones o actualizaciones.

---

## 6. Para retomar con una IA
> "Lee `PLAN.md`. Estamos en la Fase N. Implementa la siguiente tarea sin marcar de la fase,
> con tests, y dime qué prueba tengo que hacer yo en el juego."

**Hecho 2026-12-05 (idioma español / inglés):**
- [x] `l4d2mm_core::i18n`: `t!("es", "en")` (texto fijo) y `tr!("es {x}", "en {x}")` (como `format!`). Cada texto
      lleva sus dos idiomas en el mismo lugar: si falta uno, no compila.
- [x] Traducidos todos los textos de la GUI y los errores del core que ve el usuario (`Error` y `VpkError` ahora
      tienen `Display` a mano; se quitó `thiserror`). La CLI y el registro (log) siguen en español.
- [x] Botón 🌐 ES/EN arriba y tarjeta "Idioma · Language" en Configuración. Se guarda en `gui.json`; la primera vez
      usa el idioma de Windows (español si es español, si no inglés). `L4D2MM_LANG=en` lo fuerza para probar.

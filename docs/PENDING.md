# PM3 Studio: trabajo pendiente (especificación para los paquetes A, B y C)

Este documento contiene todo lo que falta por hacer en PM3 Studio. Lo leerán agentes que no tienen otro contexto, así que contiene todo lo necesario.

- Las partes 1 a 5 son el marco común: estado actual, reglas globales, convenciones del código y reparto en paquetes.
- El **Anexo R** reproduce **íntegro y sin resumir** el texto de cada requisito (R-08 … R-86) tal como lo pidió el usuario, en inglés. **Es normativo**: si una lista de este documento y el anexo discrepan, manda el anexo. Cada tarea de los paquetes remite a su R-xx; léelo entero antes de empezar esa tarea.
- La sección "ya hecho" de cada tarea indica lo que existe hoy, para no rehacerlo.

Fecha de corte: 2026-12-16. Commit base: el que añade este fichero.

---

## 1. Estado actual (qué existe y funciona)

Hay una app Rust (eframe/egui 0.38) para Windows y Linux, verificada con `cargo build --release`, `cargo clippy --all-targets` (sin avisos) y `cargo test` (109 pruebas). Ya existen:

| Área | Qué hay | Dónde |
|---|---|---|
| Sesión con el cliente | Proceso `proxmark3` persistente por stdin, con un centinela `rem PM3STUDIO_<n>` → `remark: PM3STUDIO_<n>` para saber cuándo acaba cada orden. Backends Persistent, Spawn (`-c`) y Mock. Cancelación. `--incognito`. | `src/session.rs` |
| Dispositivo | Detección por VID/PID (`device::classify`, `pick_port`), conexión automática, conexión en caliente, tarjeta de `hw version`, `hw tune` con veredicto, nota RDV4, panel "Solucionar" de Linux | `src/device.rs`, `src/ui/device.rs`, `src/parse/hw.rs` |
| LF | `lf search` analizado y auto-detección que salta al protocolo. Hay un **panel genérico por protocolo**, generado desde commands.json: lectura (salida clave/valor), formulario de clonado con confirmación, formulario de simulación y prueba de lector (`brute`) plegada con casilla "Entiendo". Hay un panel T55xx (detect/dump). **No hay** paneles específicos por protocolo: ni decodificadores propios, ni codificadores, ni formatos impresos, ni lotes, ni Flipper `.rfid`. | `src/ui/lf.rs`, `src/parse/lf.rs` |
| HF | `hf search` analizado (UID/ATQA/SAK/tipos/mágicas/PRNG). Hay un **panel genérico por familia**, generado desde commands.json: botones de lectura sin parámetros, salida clave/valor, simulación, lista de órdenes y banner de límites (`limits_key`). Hay un **panel MIFARE Classic completo**: autopwn con progreso, editor de sectores con roles y bits de acceso, abrir/guardar, restauración normal/gen1 `cload`/gen2 y `csetblk`. El modelo `mifare::Dump` ya admite Mini/1K/2K/4K. | `src/ui/hf.rs`, `src/parse/hf.rs`, `src/mifare.rs` |
| Volcados | Biblioteca (índice JSON, búsqueda, etiqueta, notas, borrado con confirmación). Importación y exportación de MIFARE Classic en `.bin`, `.eml`, `.json` (Iceman), Flipper `.nfc` (solo MFC), MCT, claves `.dic`/`.bin` e informes `.txt`/`.html`. Arrastrar y soltar. Exportación por lotes. | `src/library.rs`, `src/export.rs`, `src/ui/dumps.rs` |
| Simular | Sección con las órdenes `* sim` del catálogo, formulario tipado, estado "Simulando…", registro en vivo, botón Detener, análisis de líneas de nonces/claves (`parse_sim_line`) y pre-relleno desde lf/hf search | `src/ui/simulate.rs` |
| Comandos | Explorador del árbol completo: 896 órdenes y 3975 opciones, todas con widget tipado (prueba de cobertura). Formulario, vista previa, ejemplos, favoritos, recientes, paleta Ctrl+K, scripts Lua/cmd/py con cabecera Lua analizada | `src/commands.rs`, `src/ui/commands.rs` |
| Consola | Colores ANSI con el tema, historial, Tab para completar, confirmación de órdenes destructivas | `src/ui/console.rs`, `src/ansi.rs` |
| Firmware | Comprobación de versión frente a proxmarkbuilds, descarga de `.7z`, asistente de flasheo en dos pasos con detección de puerto y modo de prueba | `src/builds.rs`, `src/flasher.rs`, `src/ui/firmware.rs` |
| Linux | Asistente de instalación (pkexec, clonado y compilación del cliente, udev/dialout/ModemManager), modo `--mock` | `src/linux_setup.rs`, `src/ui/setup.rs` |
| Temas e idiomas | Temas Claro, Oscuro, Cyberpunk y Sistema. Español e inglés con Fluent, cambio en caliente | `src/theme.rs`, `src/i18n.rs`, `locales/` |

---

## 2. Reglas globales (obligatorias en los tres paquetes)

### 2.1 Seguridad y pruebas con hardware real
- **Prohibido** hacer capturas de pantalla o enviar teclado o ratón global al PC del usuario. Para revisar la UI usa solo el modo e2e de la app (§3.8).
- Con la Proxmark real (Proxmark3 Easy, normalmente en COM6, VID 9AC4 PID 4B8F) **solo se permiten órdenes de lectura**: `hw version`, `hw tune`, `lf search`, `hf search` y las órdenes `info`/`reader`/`dump` de cada familia, **si casualmente hay una tarjeta de ese tipo en la antena**.
- **Prohibido en pruebas**: flashear; cualquier escritura, clonado, borrado o restauración en tarjeta; escrituras de configuración de tarjetas mágicas; bucles `chk`/`brute`/ataques en hardware; autenticaciones que no sean con la clave por defecto donde el requisito lo diga.
- `hf mf autopwn` se puede ejecutar **una vez** y solo si hay una tarjeta presente. No lo repitas en bucle.
- Se permite un `lf em 410x sim` corto, un `hf 14a sim` (arrancar y parar desde la GUI) y un sniff corto. También una simulación breve de Thinfilm o Texkom desde la GUI.
- Prueba las escrituras, el clonado y el flasheo con el backend Mock o el modo de prueba (`settings.dry_run`: las órdenes destructivas no se envían).
- Al terminar no puede quedar ningún `proxmark3.exe` ni `pm3-studio.exe` vivo ocupando el puerto.
- Hardware de cada familia: el apartado "Hardware" de cada R-xx dice qué se puede ejecutar y prevalece si es más restrictivo.

### 2.2 Órdenes del cliente
- **Comprueba cada orden y cada opción** contra el `commands.json` de esta build (catálogo `Catalog::bundled()`, en `assets/commands.json`, commit `da509461b`). **Nunca adivines** nombres ni flags. Si una orden no existe, la UI dice "No disponible en esta build" y por qué. Si existe una actualización, añade la pista "la comprobación de actualizaciones avisará cuando una build la incluya".
- Las funciones se activan **a partir del catálogo** (`app.catalog.get("lf io clone").is_some()`), no con una lista fija, para que sigan funcionando cuando cambie la build.
- Cuando el requisito dice "si el cliente lo documenta en `cmdlfxxx.c`", consulta el código fuente RRG en el commit `da509461b734a61994f8e430e3151e9084bf9718` (raw.githubusercontent.com/RfidResearchGroup/proxmark3/<sha>/client/src/…). No te bases en la memoria.

### 2.3 Confirmaciones (regla uniforme)
- **Escritura, clonado, restauración, borrado o cambio de configuración**: diálogo `app.ask_confirm(título, cuerpo, órdenes, None)`.
- **Irreversible** (bits de bloqueo, OTP, destroy, formatear PICC, `formatall`, cambio de nivel de seguridad de MFP, MC de Lite-S, contadores que solo bajan, LEGIC wipe, borrado permanente de ST25TA, cambio de la clave 0 de NTAG424): confirmación **tecleando una palabra** con `ask_confirm(…, Some(palabra))`. La palabra es "IRREVERSIBLE" o la que diga el requisito.
- **Cambio de clave o contraseña**: aviso rojo, mostrar la clave nueva, casilla obligatoria "He guardado la clave" o "He guardado la contraseña" y generador de claves.
- **LTO**: casilla "He hecho copia" antes de cualquier escritura (R-76).
- La **simulación** no escribe tarjetas, así que no lleva confirmación destructiva.
- Prueba de lector (`brute`): bloque plegado "Probar lector (pentest autorizado)", aviso de uso solo en sistemas propios o autorizados, casilla "Entiendo", rango con tope máximo, retardo, botón Detener y registro de lo probado.
- Escrituras con comprobación: siempre que se pueda, vuelve a leer y compara (clonado LF por la ruta detect/verify de T5577, NDEF, `lf ti write`…).

### 2.4 Privacidad y claves
- **EMV** (R-25): PAN, pista 2 (57/9F6B/56) y titular (5F20) enmascarados por defecto en todas partes: resumen, árbol TLV, consola, traza, portapapeles y registros. El conmutador "Mostrar" vale solo para la sesión y no se persiste nunca. Nada de CSV ni lotes. Guardar en la biblioteca es opcional y por defecto solo guarda el resumen enmascarado. Guardar los datos completos exige un diálogo de riesgo y queda excluido de la exportación por lotes. Nunca relay, pagos, clonado, emulación, CVV ni PIN. Los subcomandos de roleplay/sim se ocultan del panel EMV y llevan aviso en el explorador.
- **eMRTD** (R-54): número de documento, fecha de nacimiento y foto ocultos por defecto. Nunca se guardan sin consentimiento explícito.
- **Transporte** (Calypso, Clipper, ORCA, Opal, Myki, HSL, Suica…): los viajes son datos personales. Nada de CSV. Solo se guardan en la biblioteca si el usuario lo pide. Nombre y fecha de nacimiento del titular enmascarados con "Mostrar". Las pruebas usan **solo fixtures sintéticos**, nunca datos de personas reales.
- **Claves** (SEOS, DESFire, iClass, NTAG424, CIPURSE, UL-C, ICODE DNA, Hitag, MFP AES, Gallagher HF): las introduce el usuario. La app **nunca** las incluye, descarga ni adivina. Se guardan en el almacén de claves del directorio de datos (§5-B, `keystore`). Las exportaciones de volcados excluyen las claves salvo que el usuario lo active.
- Ningún fixture, captura ni informe contiene datos reales de tarjetas de pago o de transporte.

### 2.5 Límites honestos
Cada familia tiene un panel de límites que dice qué **no** puede hacer la Easy: no tiene ranura de smartcard ni SAM de HID; no hay ataques prácticos contra AES, 3DES ni EV2; no puede emular ciertas tarjetas. Usa los textos y matices de cada R-xx. Nunca des a entender que la app rompe claves que no puede romper.

### 2.6 Calidad de la UI
- Español e inglés: cada texto visible va en los `.ftl` (§3.4). Comprueba el desbordamiento de longitud en los dos idiomas.
- Los tres temas (Claro, Oscuro, Cyberpunk): usa solo tokens (§3.5), nunca colores fijos.
- El usuario odia la UI genérica "de IA": jerarquía tipográfica clara, monoespaciada para hex/IDs, estados vacío/cargando/error explícitos. Interpreta la salida del cliente en lugar de volcarla en bruto (aunque la salida en bruto siga disponible en un plegable).
- Revisión: tras cada panel nuevo, captura e2e en ES y EN y en los tres temas, mira los PNG con la herramienta Read, critica y corrige. Haz al menos dos pasadas. Después borra los PNG temporales.

### 2.7 Disco y limpieza
- Un único `target\` (el del proyecto). No crees otros `CARGO_TARGET_DIR`. Borra `target\debug` cuando pases a verificar solo en release.
- Borra cada artefacto temporal en cuanto deje de servir: `.7z`, extracciones, capturas e2e ya revisadas (las definitivas van comprimidas a `docs/screenshots/`), logs del cliente en `rrg_other\client\.proxmark3\logs\*` y volcados temporales.
- **Nunca borres** lo que no hayas creado tú: la carpeta `rrg_other`, la caché del registro de cargo ni los ficheros del usuario. Lista antes de borrar y nunca hagas un prune masivo. El informe final lleva una sección "Limpieza".
- En WSL: `apt-get clean` tras instalar dependencias. Borra el `target/` de WSL tras compilar.

### 2.8 Criterio de "hecho" para cada paquete
- `cargo build --release` limpio, `cargo clippy --all-targets` sin avisos y `cargo test` en verde (Windows; si tocas código específico de Linux, también en WSL Ubuntu-22.04).
- Pruebas unitarias de cada analizador con **salida real** (de la Proxmark si hay tarjeta, o de la documentación o las pruebas del repositorio RRG), y pruebas de ida y vuelta de cada formato.
- Sin `TODO`, sin funciones a medias, sin `test.skip`. Lo que no se pueda hacer se dice explícitamente en el informe y en la UI ("No disponible en esta build…").
- README (`README.md` en español y `README.en.md`): añade tu apartado **dentro de tu bloque marcado** (§4.3).
- Informe final: funciones hechas, cobertura por protocolo o familia, qué se verificó con hardware (con extractos, enmascarados si son datos sensibles), capturas revisadas (descríbelas antes de borrarlas), limitaciones y Limpieza.

### 2.9 Identidad de los commits
- Autor de los commits: el del mantenedor, sin correo corporativo.
- Última línea del mensaje: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Mensajes en español, con commits pequeños por tarea. No subas `dist/`, `target/`, `.omc/` ni volcados de tarjetas reales.

### 2.10 Licencia: decidida — GPL-3.0-or-later
El usuario eligió **GPL-3.0-or-later** (2026-12-16). `Cargo.toml` ya la declara y `LICENSE` contiene el texto completo de la GPL-3.0. El código de Flipper Zero y Metrodroid (GPL-3.0) puede usarse como referencia o portarse, **citando la fuente** (fichero y commit) en comentarios y en los créditos del README. El paquete C puede hacer C2–C5 sin esperar.
---

## 3. Convenciones del código

### 3.1 Estructura de módulos (hoy)
```
src/main.rs           mods + arranque (--linux-setup → linux_setup::run_cli; si no, ui::run)
src/ansi.rs           ANSI → líneas planas (to_plain_lines) y terminal con colores
src/builds.rs         proxmarkbuilds: listado, versiones y comparación
src/commands.rs       Catalog (commands.json), OptSpec/ValueKind/HexLen, FormState, build_line,
                      is_destructive_name, raw_line_is_destructive
src/device.rs         classify(vid,pid), PortInfo, pick_port, scan, diagnóstico de Linux
src/export.rs         Format, export/import de MFC, Flipper MFC, MCT, claves, informes, import_bytes
src/flasher.rs        flasheo en dos pasos
src/i18n.rs           Fluent, tr!, AREAS (ficheros por área)
src/icons.rs          constantes Phosphor (ic::KEY, ic::LOCK, …)
src/library.rs        biblioteca de volcados (Kind, Entry, Library)
src/linux_setup.rs    asistente de Linux
src/mifare.rs         modelo MFC (Dump, MfcSize vía parse::hf, bloques/sectores, AccessBits)
src/mock.rs           respuestas simuladas por orden (respond(cmd)) y mock_dump()
src/parse/{mod,hw,lf,hf}.rs  analizadores de salida del cliente (kv, hex_tokens, …)
src/platform.rs       rutas (data_dir, dumps_dir, builds_dir), ClientConfig, detect_client
src/session.rs        sesión del cliente (Backend, SessionEvent, JobStatus)
src/settings.rs       ajustes persistidos (JSON en data_dir)
src/sysinfo.rs        locale, tema del SO, datos de Linux
src/theme.rs          Tokens por tema, card/card_colored, blend, fuentes
src/ui/mod.rs         App, Section, Job, DeviceState, on_done (enrutado de resultados), run()
src/ui/{chrome,widgets,device,lf,hf,dumps,simulate,commands,console,firmware,settings,setup}.rs
locales/es.ftl, locales/en.ftl                  núcleo (no tocar salvo necesidad)
locales/{hf,lf,transit}/{es,en}.ftl             un fichero por área y paquete
tests/samples/*.ansi.txt                        salida real capturada (con ANSI)
assets/                                         commands.json, fuentes (OFL) y su licencia
```

### 3.2 Cómo se ejecuta una orden y se recoge el resultado (API de sesión)
- `app.run(cmd: &str, job: Job) -> Option<u64>` encola la orden en la sesión persistente. Devuelve `None` si no hay sesión, o si es destructiva y está activo el modo de prueba. Antes comprueba `app.connected() && !app.busy()`, y desactiva los botones si no se cumple.
- El resultado llega a `App::on_done(kind: Job, output: String, status: JobStatus, elapsed)` (`src/ui/mod.rs`). Allí se hace `let lines = crate::ansi::to_plain_lines(&output);` y se enruta por `Job` al estado de la sección (`self.lf.on_done(&kind, &lines)`, `self.hf.on_done(...)`).
- Para la salida en streaming (progreso), `SessionEvent::Output` se enruta en `poll_session` según el `Job` (hoy `Job::Autopwn → hf.on_autopwn_chunk`, `Job::Sim → sim.on_chunk`).
- Las órdenes que bloquean el cliente (sim, sniff, `-@` continuo) se paran con `session.cancel()` (botón Detener). No se encola nada más mientras corren (`busy()` lo cubre).
- `JobStatus::Cancelled`/`Lost` se tratan antes del `match`.
- Mock: `crate::mock::respond(cmd) -> (salida_ansi, ms)`. Cada paquete añade respuestas de ejemplo **reales** para sus órdenes, para el modo e2e y la demo.
- Sin puerto, el cliente arranca en modo offline (`proxmark3 -c "hf mf view -f x"` sin puerto). Sirve para validar ficheros con el propio cliente (no existe el flag `--offline`).

### 3.3 Cómo se registra un panel
- **LF**: `ui::lf::protocols(&catalog)` genera un `Proto { prefix, read, clone, sim, brute, others }` por subárbol `lf *`. `show()` despacha: `Some("lf t55xx") => t55_panel`, y el resto va a `proto_panel` (genérico). Para un panel específico: crea su módulo en `src/ui/lf/` y añade un brazo al `match` de despacho. Los fijados están en `PINNED`.
- **HF**: `ui::hf::families(&catalog)` genera `Family { prefix, read, write, sim, sniff, … }`. `show()` despacha: `Some("hf mf") => mifare_panel`, y el resto va a `family_panel`. `family_label(prefix)` da el nombre visible, `limits_key(prefix)` la clave i18n del banner de límites y `PINNED` los fijados.
- **Secciones** (barra lateral): `enum Section` + `Section::MAIN` + `key()`/`icon()` en `src/ui/mod.rs`, y el despacho en `App::ui`. Añadir una sección toca un fichero compartido (§4.2).
- **Trabajos**: `enum Job` en `src/ui/mod.rs`. Cada paquete añade **una sola variante** con su propio enum dentro (`Job::HfX(crate::hf::HfJob)`, `Job::LfX(crate::lf::LfJob)`, `Job::Tr(crate::transit::TrJob)`) y **un solo brazo** en `on_done`/`poll_session` que delega en su módulo. Así no hay conflictos en ese `match`.
- **Biblioteca**: `library::Kind` (añadir variantes) y `library::inspect` (detectar el tipo por contenido).
- **Simular**: `app.sim.start(linea, nombre)` arranca una simulación. `SimState::prefill_from_lf/hf` rellena desde una lectura. Para "Simular la tarjeta leída", llama a la API existente y cambia a `Section::Simulate`.
- **Explorador**: `app.cmds.select(nombre, &app.catalog); app.set_section(Section::Commands)` abre cualquier orden en su formulario (botón "Abrir en el explorador").

### 3.4 i18n: claves y ficheros por área (evita conflictos)
- Uso: `tr!("clave")` o `tr!("clave", n = 3, puerto = "COM6")`. Los plurales siguen la sintaxis Fluent (`{ $n -> [one] … *[other] … }`).
- **Ficheros por área** (soporte añadido en este commit): `src/i18n.rs` carga en un mismo bundle todas las áreas de `AREAS`:
  - `core` → `locales/es.ftl`, `locales/en.ftl` (claves existentes; **los paquetes no las editan** salvo para corregir un texto propio);
  - `hf` → `locales/hf/es.ftl`, `locales/hf/en.ftl` (**paquete A**);
  - `lf` → `locales/lf/es.ftl`, `locales/lf/en.ftl` (**paquete B**);
  - `transit` → `locales/transit/es.ftl`, `locales/transit/en.ftl` (**paquete C**: transporte, NDEF, traza, overrides y pre-relleno).
- **Prefijos obligatorios** para que no choquen: A usa `hf-…`, B usa `lf-…` (y `kst-…` para el almacén de claves, `batch-…` para lotes, `flp-…` para Flipper, `port-…` para el selector de puertos), C usa `tr-…`, `ndef-…`, `trace-…`, `ovr-…`.
- Pruebas que tienen que pasar: misma lista de claves ES/EN **por área**; ninguna clave repetida entre áreas; todos los ficheros se analizan sin error; cada `tr!("…")` usado en `src/` existe; cada clave de cada área se resuelve en el bundle; y el test `no_hardcoded_ui_strings` (sin literales visibles en `src/ui`; los nombres de producto o patrones de salida del cliente se marcan con `// i18n-ok`).
- Para añadir otra área: crea sus dos ficheros y añade una línea a `AREAS`.
- Los textos de ayuda del cliente (commands.json) se quedan en inglés. Solo se traducen las etiquetas y la interfaz.

### 3.5 Tokens del tema (`crate::theme::Tokens`, `app.t`)
`bg, surface, raised, border, text, muted, accent, on_accent, accent_soft, secondary, success, warning, danger, hex_uid, hex_trailer, hex_key_a, hex_key_b, hex_access, hex_modified, hex_unknown, titlebar`. Ayudas: `theme::card(ui, &t, |ui| …)`, `card_colored`, `blend(a, b, f)`, `t.radius()`, `t.small_radius()`, `t.heading_family()`, `t.is_cyber()`, `t.tone(...)`.

Para los visores de bloques/páginas reutiliza los colores `hex_*`: UID/fabricante → `hex_uid`; trailer/configuración → `hex_trailer`; claves/contraseñas → `hex_key_a`/`hex_key_b`; bits de acceso/bloqueo → `hex_access`; modificado → `hex_modified`; desconocido/no leído → `hex_unknown`.

Widgets en `src/ui/widgets.rs`: `header`, `subheading`, `banner(ui,t,color,icon,título,cuerpo,acciones)`, `empty(ui,t,icon,título,pista)`, `kv`, `kv_tip`, `primary`, `danger`, `badge`, `spinner_label`, `output_kv(lines)`, `command_form(ui,t,&Command,&mut FormState,id)`, `mono_block`. Para formularios de una orden con botón: `ui::lf::form_card(app, ui, nombre, título, pista, Action::Write|Sim)`.

### 3.6 Pruebas
- Pruebas unitarias **dentro de cada módulo** (`#[cfg(test)] mod tests`).
- Muestras reales en `tests/samples/` con ANSI tal cual (`*.ansi.txt`). Cada paquete usa su subcarpeta: `tests/samples/hf/`, `tests/samples/lf/`, `tests/samples/transit/` (esta, solo sintéticos).
- Carga: `include_str!("../../tests/samples/hf/x.ansi.txt")` + `crate::ansi::to_plain_lines`.
- En pruebas, `platform::data_dir()` devuelve `%TEMP%/pm3-studio-test-data`: nunca escribas en el directorio de datos real.
- Pruebas de cobertura del catálogo: si añades paneles, añade su prueba de cobertura. Por ejemplo, "cada subárbol `lf *` con `reader`/`demod` tiene una definición de protocolo", y lo mismo para `hf *`.

### 3.7 Datos de la app
`platform::data_dir()`: `%LOCALAPPDATA%\pm3-studio` o `~/.local/share/pm3-studio`; se cambia con `PM3STUDIO_DATA_DIR`. Dentro están `dumps/`, `builds/`, `library.json` y `settings.json`. El almacén de claves y los ficheros de lotes también irán ahí (paquete B).

### 3.8 Modo e2e (revisión visual sin tocar el PC del usuario)
- `PM3STUDIO_E2E=1`: guion de secciones que guarda PNG con `ViewportCommand::Screenshot`.
- `PM3STUDIO_E2E_DIR=<carpeta>`: dónde se guardan.
- `PM3STUDIO_E2E_ONLY=<sección>`: solo una sección.
- `PM3STUDIO_E2E_REAL=1`: usa el backend Persistent con la Proxmark real; si no, Mock.
- `PM3STUDIO_DATA_DIR`: directorio de datos aislado.
- Los pasos están en `src/ui/chrome.rs` (`struct E2E`). Cada paquete añade los pasos de sus paneles en su propio bloque.

---

## 4. Reparto y reglas de convivencia

### 4.1 Ficheros propios de cada paquete
| Paquete | Directorios y ficheros que posee (solo él los edita) |
|---|---|
| **A — HF** | `src/hf/**` (nuevo: modelos, analizadores y decodificadores por familia), `src/ui/hf.rs` → pasa a `src/ui/hf/mod.rs` + `src/ui/hf/*.rs`, `src/parse/hf.rs`, `src/mifare.rs`, `locales/hf/*`, `tests/samples/hf/*` |
| **B — LF, Flipper, lotes, claves, puertos** | `src/lf/**` (nuevo), `src/ui/lf.rs` → `src/ui/lf/mod.rs` + `src/ui/lf/*.rs`, `src/parse/lf.rs`, `src/flipper/**` (nuevo: `.nfc` neutro, `.rfid`, `.picopass`, diccionarios), `src/export.rs`, `src/ui/dumps.rs`, `src/ui/simulate.rs`, `src/keystore.rs` + `src/ui/keystore.rs` (nuevos), `src/batch.rs` + `src/ui/batch.rs` (nuevos), `src/device.rs`, `src/ui/device.rs`, `locales/lf/*`, `tests/samples/lf/*`, `tests/samples/flipper/*` |
| **C — Transporte, NDEF, traza, overrides, pre-relleno** | `src/transit/**` (nuevo), `src/ndef/**` (nuevo), `src/trace.rs` + `src/ui/trace.rs` (nuevos), `src/ui/transit.rs` (nuevo), `src/ui/ndef.rs` (nuevo), `src/cardctx.rs` (nuevo), `src/commands.rs`, `src/ui/commands.rs`, `assets/overrides/*.json` (nuevo), `locales/transit/*`, `tests/samples/transit/*` |

### 4.2 Ficheros compartidos: solo "líneas de enganche"
`src/main.rs` (`mod …`), `src/ui/mod.rs` (`Section`, `Job`, campos de `App`, brazos de `on_done`/`poll_session`), `src/ui/chrome.rs` (pasos e2e), `src/library.rs` (`Kind`), `src/mock.rs`, `src/settings.rs`, `src/ui/settings.rs`, `Cargo.toml`, `README*.md`.

Reglas:
1. En estos ficheros cada paquete añade **solo** líneas de enganche que delegan en su propio módulo. Por ejemplo, en `mock::respond` añade **un** brazo `n if n.starts_with("hf ") => if let Some(r) = crate::hf::mock::respond(n, c) { return r }` antes del comodín.
2. Pon cada enganche en un bloque con comentario `// [A]`, `// [B]` o `// [C]`. No reformatees ni reordenes código ajeno: **prohibido** `cargo fmt` del crate entero (reformatea todo y genera conflictos). Formatea solo tus ficheros con `rustfmt --edition 2024 <fichero>`.
3. Si necesitas cambiar código que pertenece a otro paquete, no lo hagas: descríbelo en tu informe.
4. Dependencias nuevas en `Cargo.toml`: añádelas al final del bloque `[dependencies]` con comentario `# [A]`, `# [B]` o `# [C]`. Solo crates maduros, Rust puro y con licencia compatible.

### 4.3 README
Cada paquete añade su apartado entre marcadores `<!-- [A] -->…<!-- /[A] -->` (o `[B]`, `[C]`) en `README.md` y `README.en.md`. Los créditos (Flipper, Metrodroid, FareBot, NXP AN…) van en un apartado "Créditos" del bloque de su paquete.

### 4.4 Contratos entre paquetes
Cada paquete funciona por sí solo. Donde uno usa algo de otro, lo integra **cuando el otro lo haya fusionado**. Hasta entonces muestra la alternativa indicada, que es funcional y no un stub. Las APIs son fijas: quien las implementa no las cambia sin avisar en su informe.

| Contrato | Lo crea | Lo usa | API | Mientras no esté |
|---|---|---|---|---|
| NDEF | C (tarea C1, la primera) | A (NTAG/UL, 15693 tipo 5, Topaz tipo 1, ST25TA tipo 4, NTAG424, FeliCa tipo 3, MFP `ndefread`) | `crate::ndef::parse_message(&[u8]) -> Result<Vec<ndef::Record>, String>`; `crate::ndef::parse_tlv_area(&[u8]) -> Result<Vec<ndef::Tlv>, String>` (TLVs de tipo 1/2: Lock/Memory Control, NDEF Message, Terminator); `crate::ndef::encode_message(&[ndef::Record]) -> Vec<u8>`; `crate::ndef::wrap_tlv(&[u8]) -> Vec<u8>`; `crate::ui::ndef::show(ui, &Tokens, &[ndef::Record])` (visor con URI clicable, Wi-Fi con "Mostrar"…); `crate::ui::ndef::composer(ui, &Tokens, &mut ndef::Draft, capacidad: usize) -> Option<Vec<u8>>` (editor con medidor de capacidad) | A muestra la salida decodificada por el propio cliente (`ndefread`/`nfc decode`) en kv |
| Almacén de claves | B (B1, la primera) | A (DESFire, MFP AES, UL-C, NTAG424, iClass, SEOS, CIPURSE, ICODE, Gallagher HF), B (Hitag, T55xx, EM4305), C (overrides de claves no) | `crate::keystore::{Store, Family, KeyEntry}`; `Store::load() -> Store`; `store.list(Family) -> &[KeyEntry]`; `store.add(Family, KeyEntry) -> Result<(), String>` (deduplica); `store.remove(Family, id)`; `KeyEntry { id: String, label: String, site: Option<String>, key_hex: String, kind: String /* DES/2K3DES/3K3DES/AES/Crypto1/Hitag2/PWD32/… */, key_no: Option<u8>, notes: String }`; `Family` = `MfClassic, MfUltralightC, MfPlusAes, Desfire, Ntag424, Iclass, Seos, Cipurse, Icode, Hitag, T55xx, Em4x05, St25ta, Felica, Legic, Gallagher, Other(String)`; `crate::ui::keystore::picker(ui, &Tokens, &Store, Family) -> Option<KeyEntry>`. Se guarda en `data_dir()/keys/<family>.json`, nunca en la biblioteca ni en las exportaciones salvo que el usuario lo active. Incluye importar diccionarios (`.dic`, Flipper `mf_classic_dict*.nfc`). | A usa un campo de clave manual (sin persistir) |
| Lotes | B (B2) | A (registro de UID HF con CSV), B (todos los LF) | `crate::batch::{Batch, Column}`; `Batch::new(nombre, columnas: Vec<Column>)`; `batch.push(Vec<String>)`; `batch.set_note(fila, texto)`; `batch.to_csv() -> String`; `crate::ui::batch::show(app, ui, &mut Batch)` (tabla, nota editable, exportar CSV con `rfd`, botón Detener). **Prohibido** usarlo con EMV y transporte. | — |
| Flipper | B (B4) | A (UL/NTAG/UL-C, SLIX/SLIX2, FeliCa, DESFire info, 14443 genérico, `.picopass`) | `crate::flipper::nfc::{NfcFile, parse(&str) -> Result<NfcFile,String>, NfcFile::to_string()}`; `NfcFile { version: u32, device_type: String, uid: Vec<u8>, fields: Vec<(String,String)> /* resto de cabecera en orden */, pages: Vec<Option<[u8;4]>>, blocks: Vec<Option<Vec<u8>>> }`; `crate::flipper::picopass::{PicopassFile, parse, to_string}` con bloques de 8 bytes `Option`; `crate::flipper::rfid::{RfidFile, parse, to_string}`. **A** escribe en `src/hf/` las conversiones `From<&NfcFile>` a sus modelos y viceversa. **B** no conoce los modelos HF. | A: importa con información o UID solamente |
| Traza | C (C6) | A y B (botón "Sniff → ver traza") | `crate::trace::{TraceRow, parse_trace_list(&[String]) -> Vec<TraceRow>}`; `app.trace.open(proto: &str)` abre la sección Traza y ejecuta `trace list -t <proto>` | A y B ofrecen "Abrir en consola" con `trace list -t <proto>` |
| Transporte | C (C2–C5) | A (paneles DESFire y FeliCa) | `crate::transit::detect_desfire(aids: &[u32]) -> Option<transit::Kind>`; `crate::transit::detect_felica(system_codes: &[u16]) -> Option<transit::Kind>`; `crate::ui::transit::show(app, ui)` (panel propio "Transporte" que lanza su secuencia de lectura). A añade en el despacho HF un brazo `Some("transit") => crate::ui::transit::show(app, ui)` y una entrada de familia "Transporte". C puede añadir ese brazo **como enganche [C]** si A aún no lo ha hecho. | DESFire y FeliCa muestran solo el panel genérico |
| APDU/TLV | A (A0) | C (Calypso) | `crate::hf::apdu::{sw_text(sw1,sw2) -> String, parse_ber_tlv(&[u8]) -> Result<Vec<Tlv>,String>, select_aid_apdu(&[u8]) -> String}` | C decodifica sus registros desde bytes en bruto y muestra SW en hex |
| Contexto de tarjeta | C (C8) | A y B lo alimentan | `crate::cardctx::CardContext { uid, atqa, sak, keys: Vec<(String /*nombre de campo*/, String)>, blocks: Vec<(usize,String)>, lf_id: Option<String>, proto: Option<String> }`, guardado en `app.card` y relleno con `app.card.update_from_hf(...)`/`update_from_lf(...)` | C lo deduce de `app.hf.search`, `app.lf.search` y `app.hf.dump` (ya existen) |

### 4.5 Orden de entrega recomendado
- **Contratos primero**: A0 (APDU), B1 (claves), B2 (lotes), B4 (Flipper neutro), C1 (NDEF) y C6 (traza), cada uno en su propio commit lo antes posible.
- Después, cada paquete sigue con sus tareas en el orden de la tabla.

---

## 5. Paquetes de trabajo

Formato de cada tarea: **ID — nombre** · requisito(s) del anexo · *ya hecho* · notas y añadidos. Si en una tarea no pone "ya hecho", no hay nada.

### Paquete A — Familias HF (13,56 MHz)

**Directorio de trabajo**: `src/hf/` con un módulo por familia (`apdu.rs`, `mfu.rs`, `ulc.rs`, `ntag424.rs`, `sun.rs` (AN12196), `desfire.rs`, `mfp.rs`, `iclass.rs`, `seos.rs`, `iso15.rs`, `icode.rs`, `iso14b.rs`, `felica.rs`, `legic.rs`, `topaz.rs`, `st25ta.rs`, `cipurse.rs`, `fudan.rs`, `thinfilm.rs`, `texkom.rs`, `lto.rs`, `emv.rs` (+ `mask.rs`), `magic.rs`, `gallagher.rs`, `mock.rs`) y `src/ui/hf/` con un fichero por panel. Estructura de cada familia: un modelo (struct), un analizador de la salida del cliente, decodificadores, un panel y pruebas.

**A0 — Base del framework HF** · R-20
- Infraestructura común a todas las familias: identificar/info con vista analizada; lectura o volcado a un visor tipado (bloques, páginas o ficheros); claves con almacén por familia (contrato de B); decodificadores; escrituras con confirmación; simular solo si existe `sim`; biblioteca con importación y exportación; registro de UID por lotes (contrato de B); sniff y traza (contrato de C); panel de límites honestos.
- Prueba de cobertura: cada subárbol `hf *` (y `emv`, `nfc`, `smart`) con `info`/`reader` tiene entrada en el framework.
- Contrato `src/hf/apdu.rs`: decodificador de SW ISO7816, BER-TLV y SELECT por AID.
- **Consola APDU 14a** (`hf 14a apdu`/`raw`/`sim`/`sniff`, con decodificador de SW). Familias del R-20 sin requisito propio: **CryptoRF**, **Vas**, **Ksx6924/T-money**, **xerox**, **aliro**, `nfc` (decode/type1/2/4a/barcode), y `smart` marcado como "no disponible en la Easy (sin ranura de smartcard)". Cada una lleva lo que permitan sus órdenes; si solo tiene info, se dice en la UI.
- **Panel "Tarjetas mágicas"** (fijado): `hf mf info` + detección gen1a/gen2/gen3/gen4 GTU/GDM con sus órdenes propias. Lee y escribe configuración, fija el UID, con avisos fuertes en las escrituras de configuración que pueden inutilizar las gen4.
- Navegación: buscador de familias con distintivos de lectura/escritura/sim/sniff y "Auto-detectar" (`hf search` → panel). Fijados: MIFARE Classic, NTAG/Ultralight, iClass, DESFire, ISO15693 y Mágicas.
- *Ya hecho*: `families()`, `family_panel` genérico, `PINNED` (falta el panel de Mágicas), `limits_key` con textos de DESFire/MFP/iClass/SEOS/EMV/FeliCa/LEGIC, auto-detección básica.

**A1 — MIFARE Classic: extras** · R-57 (EV1), R-58 (4K), R-59 (Mini/2K), R-73 (Fudan compatibles y FM11RF08S), R-78 (Oyster antigua: solo la etiqueta, en coordinación con C, que define el texto `tr-oyster-classic`)
- *Ya hecho*: modelo para todos los tamaños, autopwn con progreso por fases, editor, exportaciones de 1K y 4K en todos los formatos con pruebas de ida y vuelta, restauración gen1/gen2, sonda de backdoor.
- Falta:
  - detección de EV1 y firma (sector 17 / bloque 69);
  - mostrar en autopwn qué ataque se ejecuta, por qué y la ETA; hardnested exige una clave conocida, así que primero se comprueba el diccionario;
  - `hf mf isen` y el flujo FM11RF08S solo si existen;
  - flags `--4k/--2k/--mini` elegidos según SAK, con forzado manual, en autopwn, dump, restore, chk, fchk, eload, sim y cload;
  - editor con sectores plegables y desplazamiento virtualizado para 256 bloques;
  - MAD v1/v2 (sector 16) + `hf mf mad`;
  - progreso por sector en los 40 sectores;
  - pruebas de los límites 127/128, 31/32 y 255, y de ida y vuelta con fixtures de Mini y 2K;
  - Flipper "MINI" y 2K, según su documentación (con el contrato Flipper de B);
  - `eload`/`sim` con tamaño.

**A2 — NTAG / Ultralight / Ultralight C** · R-12 (salvo el analizador/escritor NDEF, que es de C), R-55, Flipper `.nfc` UL/NTAG de R-09 (las conversiones del modelo son de A; el analizador neutro es de B)
- Incluye `hf mfu pwdgen` (amiibo, Xiaomi…), visor de páginas por roles, tipos de magic, restauración, setuid, contraseña, bits de bloqueo con IRREVERSIBLE, eload + `sim -t` según el modelo, y `.ndef`.
- UL-C: clave 3DES por defecto `49454D4B41455242214E4143554F5946`. Toma el valor exacto y el orden de bytes de los ficheros y la ayuda del cliente.

**A3 — NTAG 424 DNA / TagTamper** · R-56
- Verificación SUN local en Rust con los vectores de NXP AN12196.
- Asistente "Configurar SUN".

**A4 — DESFire EV1/EV2/EV3/Light** · R-13, R-60, R-61, R-62
- Tabla de AID conocidos desde `aid_desfire.json` del cliente, si existe.
- El SUN de EV3 reutiliza A3.
- Integración del contrato de transporte de C (Clipper, ORCA, Opal, Myki, HSL, Oyster): botón "Ver como tarjeta de transporte".

**A5 — MIFARE Plus (S/X/SE/EV1/EV2)** · R-24, R-63, R-64, R-65, R-66
- En SL1 se redirige a A1.
- Diccionario AES `mfp_default_keys.dic` del cliente.

**A6 — iCLASS / Picopass + SE/SR** · R-11, R-26
- Diccionario `iclass_default_keys.dic` del cliente.
- El fichero de clave de transporte lo aporta el usuario.
- loclass funciona sobre la infraestructura de Simular.
- Panel "Requiere RDV4 + SAM de HID".
- Detección de SIO (ASN.1).
- `.picopass` mediante el contrato Flipper.

**A7 — SEOS** · R-27

**A8 — ISO15693 + ICODE (SLI/SLIX/SLIX-S/SLIX-L/SLIX2/DNA)** · R-21, R-67, R-68, R-69, y R-73 (fabricante Fudan en la tabla de fabricantes)

**A9 — ISO14443-B (SRx/ST25TB, 14443-4 B, eMRTD)** · R-54
- La parte Calypso es de C, que usa el transporte 14b.

**A10 — FeliCa** · R-22
- Panel FeliCa, Lite/Lite-S y escrituras.
- El decodificador de historial Suica y los nombres de familia (R-86) son de **C**. A llama a `transit::detect_felica` y enlaza al panel Transporte. Mientras no esté, muestra los bloques del servicio 0x090F en bruto.

**A11 — LEGIC** · R-23

**A12 — EMV** · R-25. Privacidad según §2.4. Pruebas de enmascarado en todas las rutas de visualización.
- La redacción de PAN/pista en consola y traza es un filtro que A expone como `crate::hf::mask::redact(&str) -> String`.
- C lo aplica en el visor de traza. La consola (`src/ui/console.rs`, compartido) se engancha con **una** línea `// [A]`.

**A13 — Familias pequeñas**
- **Topaz** · R-70
- **ST25TA** · R-71
- **CIPURSE** · R-72. Clave de prueba pública `73737373…`, exacta según el cliente.
- **Fudan** · R-73: panel `hf fudan`, CPU FM1208/1216 por la consola APDU y enrutado en la auto-detección.
- **Thinfilm** · R-74
- **Texkom** · R-75
- **LTO** · R-76

**A14 — Gallagher HF** · R-34 (parte HF), enlazado con el panel LF de B
- Enlace "misma credencial" cuando coinciden los cuatro campos: B expone `crate::lf::gallagher::Fields { region, facility, card, issue }` y A compara.

Hardware del paquete A: solo info/reader/dump (y `search`) de la familia presente, según cada R-xx. La autenticación solo con la clave por defecto donde se indique (UL-C, NTAG424, CIPURSE).

### Paquete B — LF, Flipper, lotes, almacén de claves y puertos

**Panel de acciones por tarjeta (disponible, lo creó A)**: para ofrecer en LF las mismas acciones contextuales que en HF, B puede reutilizar `crate::ui::hf::context::panel(app, ui, prefix, export)`.
- `prefix` es el subárbol del catálogo (p. ej. `"lf t55xx"`). Lista sus órdenes agrupadas por intención (Leer, Escribir, Claves, Irreversible, Simular, Sniff, Recuperar claves, Cálculo local) con `crate::hf::actions::classify`.
- Cada orden abre un formulario tipado (`view::form_body`) con UID/clave precargados de la tarjeta identificada y la confirmación de su tipo: escritura, "He guardado la clave" o teclear IRREVERSIBLE.
- `export: Option<fn(&mut App, &mut egui::Ui)>` dibuja la pestaña "Exportar" de la familia (`None` la oculta).
- Las escrituras se lanzan como `Job::HfX(HfJob { fam, step: "write:<orden>" })` y se verifican releyendo; para LF habría que añadir el enrutado de esos trabajos en `lf.on_done` (enganche `[B]`).

**Directorio de trabajo**: `src/lf/` con un trait de protocolo y una definición por protocolo (`mod.rs` con `trait LfProtocol { prefix, fields, parse_reader(lines), encode(fields) -> raw, flipper_key_type(), printed_formats() … }`), más `wiegand.rs`, `em.rs` (formatos impresos), `t55xx.rs` (bloque 0), `fdxb.rs` (+ tabla de países ES/EN), `hitag.rs`, uno por protocolo, y `mock.rs`. `src/ui/lf/` con el panel común "destacado" y extras por protocolo.

**B1 — Almacén de claves de usuario** (contrato §4.4) · R-11/R-13/R-20/R-24/R-27/R-28/R-55/R-56/R-72 (todas las referencias a "key store")
- UI en Ajustes → "Claves": listar, añadir, importar `.dic` y diccionarios Flipper, exportar (con opción expresa) y borrar con confirmación.
- *Ya hecho*: importación de diccionarios Flipper MFC como lista de claves en Volcados (`Imported::Keys`).

**B2 — Modo lote con CSV** (contrato §4.4) · R-14, R-16, R-19, R-29 (columna nombre/nota), R-20 (UID HF)
- Lectura continua `-@` o lectura repetida con botón Detener; cada lectura añade una fila.

**B3 — Paneles LF destacados (todos los protocolos)** · R-19 (framework + AWID), R-32 (Viking y "promover todos"), R-14 (HID), R-16 (EM4100 + chips EM4305/4x50/4x70), R-17 (T5577 completo), R-18 (Indala), R-29 (FDX-B), R-30 (ioProx), R-31 (Paradox), R-33 (Keri), R-34 (Gallagher LF), R-35 (NexWatch), R-36 (PAC/Stanley), R-37 (Securakey), R-38 (Noralsy), R-39 (Jablotron), R-40 (Presco), R-41 (Visa2000), R-42 (Motorola), R-43 (Cotag), R-44 (Idteck), R-45 (Nedap), R-46 (Guardall G-Prox II, que también se encuentra buscando "Guardall"), R-47 (Destron), R-48 (ZX8211), R-49 (TI), R-53 (Pyramid), más los que haya en commands.json y no estén en la lista.
- Cada uno lleva:
  - campos decodificados y formato impreso;
  - codificador validado;
  - clonado a T5577 (y `--q5`/`--em`) **siempre por la ruta detect/verify de B3-T5577**;
  - sim;
  - brute solo si existe;
  - lotes;
  - Flipper `.rfid`;
  - pruebas de codificación frente a los resultados del cliente y de ida y vuelta con Flipper;
  - ayuda para reintentar la demodulación PSK/FSK;
  - pista de antena a 134 kHz para FDX-B/TI/Cotag, con el último `hw tune`.
- *Ya hecho*: panel genérico por protocolo (lectura kv, formulario de clonado/sim/brute con "Entiendo"), `PINNED`, auto-detección y panel T55xx básico (detect/dump analizados).
- Informe: cobertura por protocolo.

**B4 — Flipper Zero** · R-09 completo (menos MFC `.nfc`, que ya existe)
- `.nfc` v2/v3/v4 neutro (contrato §4.4), `.rfid` (todos los tipos de clave, verificados contra la documentación `LfRfidFileFormat.md`), `.picopass`, diccionarios.
- UX: arrastrar carpetas (`nfc/`, `lfrfid/`), vista previa, importación masiva con resultado por fichero y acciones tras importar (escribir, emular, exportar).
- Fixtures fieles a `documentation/file_formats/` de flipperdevices/flipperzero-firmware: **descárgalos y léelos**, no trabajes de memoria.

**B5 — Hitag 1/2/S/µ** · R-28, R-50, R-51, R-52

**B6 — Simular: lo que falta** · R-10
- Formularios manuales por tipo con campos "amigables": EM4100 ID, HID FC/CN con formato, FDX-B país+ID, 14a UID de 4/7/10 bytes con ATQA/SAK.
- Botón "guardar claves recuperadas en el diccionario" (usa B1).
- Detectar que el botón de la Proxmark detuvo la simulación.
- Indicador de antena LF/HF y nota de alcance.
- *Ya hecho*: sección, sim del catálogo, registro, Detener y `parse_sim_line`.

**B7 — Exportación T55xx/LF** · R-08 (parte LF)
- `.bin`/`.json` (esquema Iceman `lf t55xx dump`) + resumen del bloque de configuración; importar con "Restaurar a tarjeta".

**B8 — Selector de puertos y detección** · R-82
- *Ya hecho*: VID/PID (`classify`), `pick_port` (actual → preferido → primero) con pruebas, combo de puertos, `preferred_port`, estado vacío y panel de Linux.
- Falta:
  - etiquetas legibles (serie USB o puerto + Rev A/B de `hw version`, en caché por puerto);
  - selector solo si hay más de una;
  - recordar la elección;
  - `/dev/serial/by-id` en Linux;
  - IDs del bootloader;
  - texto de estado "Proxmark3 conectada en COM6";
  - reconexión transparente cuando cambia el número de puerto, con pruebas de un enumerador simulado;
  - forzado manual de puerto en Ajustes (desactivado por defecto).

Hardware del paquete B: solo `lf search` y `lf <proto> reader`/`info`/`dump` del tag presente. T55xx: solo `detect`/`dump`/`info`/`trace`. Hitag: solo con la contraseña por defecto. Nada de clonar, borrar, chk ni brute.

### Paquete C — Transporte, NDEF, traza, overrides, pre-relleno e investigación

**Directorio de trabajo**: `src/transit/` (`mod.rs` con `Kind`, detección y modelo de vista común `TransitView { card_name, serial, balance, currency, passes, trips, notes, source_credits }`; `calypso.rs` + `intercode.rs`, `clipper.rs`, `orca.rs`, `opal.rs`, `myki.rs`, `hsl.rs`, `suica.rs`, `oyster.rs`), `src/ndef/`, `src/trace.rs`, `src/ui/{transit,ndef,trace}.rs`, `src/cardctx.rs` y la parte de overrides y scripts de `src/commands.rs`/`src/ui/commands.rs`.

**C1 — NDEF: analizador y escritor** (contrato §4.4) · R-12 (bloques NDEF y "NDEF writer"), y lo usan R-21/R-22/R-56/R-70/R-71
- Registros: URI (tabla de prefijos, clicable), Text (idioma + texto), Wi-Fi (WSC: SSID/autenticación/contraseña con "Mostrar"), vCard, Smart Poster, AAR, MIME (bruto/hex) y desconocido en hex.
- Compositor: URL, texto, Wi-Fi, vCard, teléfono, email, SMS, geo y lanzar app, con medidor de capacidad y TLV correcto.
- Pruebas con los vectores de ejemplo del NFC Forum.
- La escritura en tarjeta la orquesta el panel de A (páginas y orden de escritura). C solo codifica.

**C2 — Calypso** (Navigo, MOBIB, Lisboa Viva…) · R-77

**C3 — Oyster** · R-78
- Etiqueta "Oyster (TfL)" mediante la tabla de AID: solo AID públicos (`aid_desfire.json` u otras fuentes públicas).
- Texto de la Oyster antigua sobre MFC.

**C4 — DESFire de transporte: Clipper, ORCA, Opal, Myki y HSL** · R-79, R-80, R-81, R-84, R-85
- Se siguen los fuentes de Flipper (`applications/main/nfc/plugins/supported_cards/*.c`), Metrodroid y FareBot. Cítalos y respeta §2.10.

**C5 — Familia Suica** (FeliCa) · R-86
- Nombres de tarjeta, saldo, 20 registros e base de estaciones de Metrodroid **solo si su licencia lo permite**. Si no, se muestran los códigos en bruto.

**C6 — Visor de traza** (contrato §4.4) · R-20 ("Trace viewer"), y lo usan R-21/R-22/R-23/R-27/R-28/R-54/R-70/R-74
- `trace list -t <proto>` analizado en una tabla (tiempo, origen lector/tag, hex, CRC correcto, anotación) con filtros.
- `trace save/load` (`.trace`) mediante la biblioteca.
- Flujo "Sniff → ver traza".
- Aplica `crate::hf::mask::redact` de A cuando exista.
- Sección nueva `Section::Trace`, añadida como enganche [C].

**C7 — Fichero de overrides y cobertura de scripts** · R-15
- Tabla de overrides en un fichero de datos (`assets/overrides/commands.json`, `scripts.json`, una entrada revisable por override): mejor widget, rango, enlace a la biblioteca, "texto libre correcto" o "sin argumentos".
- La prueba de cobertura informa del número de overrides.
- Scripts: formulario desde `arguments`, `.cmd` con su contenido, `pyscripts` "no disponibles en Windows (Python script support: absent)".
- Prueba de cobertura: cada script tiene formulario u override.
- Scripts destructivos con distintivo y confirmación.
- *Ya hecho*: análisis de la cabecera Lua, listado de los tres tipos, formularios tipados de órdenes (100 %).

**C8 — "Cargar valores de la última tarjeta leída"** · R-15
- `CardContext` (contrato) más un botón en cada formulario del explorador que rellena UID, claves y bloques cuando el nombre del campo coincide.

**C9 — Investigación** · R-79 (último punto)
- Lista de otras tarjetas de transporte que decodifican los proyectos de código abierto a partir de datos de lectura libre: candidatos, fuente, licencia y qué datos dan. Va en el informe y en `docs/transit-candidatos.md`.
- **No se implementan** salvo que lo pida el usuario.

Hardware del paquete C: solo lectura (`hf search`, `hf 14b info`, `hf mfdes info`/`lsapp`, `hf felica reader`/`info`) si hay una tarjeta presente. Los datos personales quedan enmascarados en registros e informes y nunca se guardan en fixtures.

---

## 6. Checklist rápido antes de pedir revisión
- [ ] Cada orden y flag comprobado en commands.json (con prueba de cobertura donde aplique).
- [ ] Confirmaciones según §2.3, privacidad según §2.4 y límites según §2.5.
- [ ] Claves i18n solo en tus ficheros de área, con tu prefijo, en ES y EN.
- [ ] Tokens de tema; e2e revisado en 3 temas × 2 idiomas.
- [ ] Analizadores con muestras reales y pruebas de ida y vuelta.
- [ ] `cargo build --release`, `cargo clippy --all-targets` y `cargo test` en verde.
- [ ] Ficheros compartidos tocados solo en tus líneas `[A]`/`[B]`/`[C]`.
- [ ] Commit con el autor del mantenedor + trailer; sin artefactos; Limpieza hecha.

---

## Anexo R — Requisitos originales (texto íntegro, normativo)

Texto exacto de los mensajes de requisitos, en inglés, con su número. Los mensajes R-00 a R-07 (explorador de órdenes, Linux, actualizaciones, temas, Cyberpunk, idiomas) ya están implementados y no se repiten. R-08, R-10 y R-15 aparecen porque aún tienen partes pendientes (ver B6, B7, C7 y C8).

### R-08 · paquete(s): B

Another requirement: exporting dumps, with a proper "Exportar" feature that goes beyond load/save.

- **Dump library**: a "Dumps" section listing every dump the app has created or imported (autopwn results, `hf mf dump`, T55xx dumps, keys files), with card type, UID, date, an optional user label and notes, kept in the app data dir with a small index. Search and filter; rename/label/delete (delete asks for confirmation).
- **Export formats** for MIFARE Classic, all from the same in-memory model, so a dump imported as any format can be exported as any other:
  - `.bin` (raw binary, Proxmark/libnfc compatible);
  - `.eml` (Proxmark emulator format, one block of hex per line);
  - `.json` (the Iceman client's dump JSON schema: Created/FileType/Card/blocks/SectorKeys; match what `hf mf dump` writes in this build so the client can load it back);
  - **Flipper Zero `.nfc`** (`Filetype: Flipper NFC device`, Version 4, Device type MIFARE Classic with UID/ATQA/SAK/Mifare Classic type 1K/4K and the `Block N:` lines, `??` for unknown bytes);
  - **MCT `.mct`** (MIFARE Classic Tool for Android: `+Sector: N` headers, `--` for unread bytes);
  - **keys** `.dic` (unique keys found, one per line) and `.bin` key file (the Proxmark `hf mf` keyfile layout: all key A, then all key B);
  - **human-readable** `.txt`/`.html` report: card info, a per-sector table with keys and decoded access conditions, and the value blocks decoded.
  T55xx/LF: export the raw block dump as `.bin`/`.json` plus a summary of the config block.
- **Import** the same formats (auto-detect by content, not only by extension). Report partial dumps (unknown blocks/keys) and keep them marked as unknown, never silently as zeros.
- **Export UX**: "Exportar" button with a format picker that shows a short description of what each format is for (e.g. "Flipper Zero", "Android MIFARE Classic Tool"), a native save dialog (`rfd` crate) and a multi-select batch export to a folder. Also "Copiar como hex" to the clipboard for a single sector/block.
- Round-trip unit tests: for each format, export then import gives an identical model, including unknown-byte handling, using a real captured dump as the fixture. Validate the Iceman JSON by loading it with the real client (`hf mf eload` / `-f` in a read-only way, e.g. `hf mf view -f <file>`) against the device or offline.

### R-09 · paquete(s): B

Extension of the dumps feature: first-class import of Flipper Zero files, beyond MIFARE Classic `.nfc`.

- **NFC `.nfc`**: support file Versions 2, 3 and 4 (older firmware wrote different headers and key fields). Device types: MIFARE Classic 1K/4K/Mini, MIFARE Ultralight / NTAG (213/215/216, Ultralight EV1; pages, signature, counters, tearing, password if present), and a generic ISO14443-3A/4A UID-only file. Anything else (DESFire, Felica, ISO15693, SLIX): import as UID/info-only and say so clearly instead of failing.
- **RFID `.rfid`** (`Filetype: Flipper RFID key`): Key type EM4100, H10301 (HID 26-bit), HIDProx/generic HID, Indala26, IOProxXSF, AWID, FDX-B, Paradox, Viking, Pyramid, Jablotron, Keri, Gallagher, Nexwatch, PAC/Stanley, Securakey, GProxII, Noralsy, Electra, Idteck, Hitag1. Map each to the matching Proxmark clone command (`lf em 410x clone --id`, `lf hid clone -w H10301 --fc --cn` or raw, `lf indala clone`, `lf awid clone`, `lf fdxb clone`, `lf paradox clone`, `lf viking clone`, `lf pyramid clone`, `lf jablotron clone`, `lf keri clone`, `lf gallagher clone`, `lf nexwatch clone`, `lf pac clone`, `lf securakey clone`, `lf gproxii clone`, `lf noralsy clone`, `lf idteck clone`…). Verify every command and its flags against commands.json of this build; if the build has no clone command for a type, mark it "solo lectura/info" rather than guessing flags. Decode the Flipper data bytes into human fields (FC/CN for HID, card number for EM, etc.).
- **Picopass `.picopass`** (iClass from the Flipper Picopass app): import blocks/credential and map to the `hf iclass` equivalents where the build supports it.
- **Flipper key dictionaries** (`mf_classic_dict.nfc` / `mf_classic_dict_user.nfc`, which are plain key lists despite the extension): import them into the app's key dictionary, deduplicated, for use in autopwn (`hf mf autopwn -f <dic>`) and `hf mf chk`.
- **Import UX**: drag-and-drop files or a whole folder (e.g. a copied Flipper SD `nfc/` or `lfrfid/` folder) onto the window, or pick them with a dialog. Show a preview before importing: type, UID/ID, decoded fields, what's unknown. Bulk import with a per-file result list (ok / partial / unsupported + reason).
- **After import**, actions for each item, all behind the usual confirmation dialog:
  - "Escribir a tarjeta" with the Proxmark: LF clone to T5577, MFC restore to a magic card or a normal card with keys, Ultralight/NTAG restore to a magic card;
  - "Emular" (`lf <type> sim`, `hf mf eload` + `hf mf sim`, `hf mfu eload`/`sim`);
  - "Exportar" to the other formats.
- Unit tests with real Flipper sample files of each version and type (write accurate fixtures following the Flipper format specs in flipperdevices/flipperzero-firmware `documentation/file_formats/`, e.g. NfcFileFormats.md and LfRfidFileFormat.md; fetch and read them rather than going from memory). Round-trip Flipper → model → Flipper must be identical for MFC and Ultralight/NTAG.

### R-10 · paquete(s): B

Another requirement: a dedicated **"Simular" (card emulation) section**, beyond the per-dump "Emular" action.

- **Sources**:
  - any dump from the library (Proxmark, Flipper, MCT…);
  - a card just read ("Simular la tarjeta leída" right after lf/hf search or autopwn);
  - manual entry with forms per type (EM4100 ID, HID FC/CN with format picker, Indala, AWID, FDX-B country+national ID, ISO14443A UID-only of 4/7/10 bytes with ATQA/SAK, etc.).
- **Types**: wire every `lf * sim` and `hf * sim` command that exists in THIS build's commands.json, with each type's options exposed in friendly form, e.g.:
  - LF: em 410x, hid, indala, awid, fdxb, paradox, viking, pyramid, keri, gallagher, nexwatch, pac, securakey, gproxii, noralsy, jablotron, io, t55xx-based raw;
  - HF: `hf 14a sim` (types 1–n with UID), `hf mf sim` after `hf mf eload` (1K/4K/Mini, with options like `--crypto1`/`-x` nonce collection for reader attacks if present), `hf mfu sim` after `hf mfu eload` (NTAG/Ultralight), `hf iclass sim`, `hf 15 sim`, and others in the build.
  Verify flags against commands.json; never guess.
- **Live session panel**: big "Simulando…" state with type, ID and elapsed time, plus a live log of reader interactions the client prints (e.g. reader auth attempts, reads). For `hf mf sim`, show and decode collected reader nonces/keys (the "mfkey32"-style output) when that mode is used, with a button to save the recovered keys to the dictionary.
- **Stopping**: a clear "Detener" button. The Proxmark's own button also ends a simulation, so detect that from the client output and update the UI. Sim commands block the client, so make sure the persistent session (or the spawned process) is handled correctly: no other command is queued while a sim runs, and stopping returns the session to a clean prompt.
- Show a note on what the Easy can and can't do (LF sim range is short; the reader must be placed right on the antenna), and pick the right antenna per type with an indicator (LF vs HF).
- Simulation doesn't write any card, so it doesn't need the destructive-confirmation dialog. It can still be tested against the real device only briefly: one short `lf em 410x sim` and one `hf 14a sim` started and stopped from the GUI is allowed. No long-running sims, and stop them cleanly.
- i18n strings in both languages, all three themes, plus parser unit tests for the sim output (nonce lines, auth logs).

### R-11 · paquete(s): A

Another requirement: a dedicated **iClass section** (HID iCLASS / Picopass), like the MIFARE one.

- **Identify**: `hf iclass info` / `hf iclass reader` parsed into a card view: CSN, config block, card type (Legacy, Legacy Elite, iCLASS SE/SR, SEOS-capable), memory size (2k/16k/32k, app areas AA1/AA2), and fuses/personalisation mode. If the card is SE/SEOS-only, clearly say the Easy can't read the secured part (it needs an RDV4 SIM module/SAM) and show only what is readable.
- **Keys**:
  - try the default and known keys automatically with `hf iclass chk` against the bundled dictionary (`iclass_default_keys.dic` from the client dir) plus the user's dictionary (credit/debit key, standard vs elite `--elite` and raw);
  - progress bar;
  - save found keys to the dictionary;
  - manual key entry too.
- **Read/dump**: `hf iclass dump` with the found key (AA1, and AA2 if the key is known), shown in a block viewer with block roles (CSN, config, e-purse, Kd, Kc, app issuer area, PACS blocks 6–9). Progress and partial-read handling.
- **Decode credential**: `hf iclass decrypt` needs the 3DES transport key file, which isn't shipped. Detect whether the client finds its key file. If it doesn't, explain this and let the user point to their own key file (stored in the app data dir, never bundled or downloaded by the app). When decrypted, decode the PACS with `wiegand decode` and show the format (H10301 26-bit, Corporate 1000 35/48, etc.) with FC/CN, plus a "Clonar a LF" shortcut (e.g. `lf hid clone`) when the format allows it.
- **loclass (elite key recovery)**: a guided flow to collect MACs from a reader by simulating (`hf iclass sim -t 2`), then run `hf iclass loclass` on the collected file and show and save the recovered key. Step-by-step instructions on placing the Proxmark on the reader (it counts as a simulation, so no write confirmation is needed, but it runs from the Simular infrastructure).
- **Write** (all behind the destructive-confirmation dialog): `hf iclass wrbl` single block, `hf iclass restore` of a dump, and changing keys (`hf iclass calcnewkey` + write). Use a big red warning for key changes, since a wrong key change can brick the card for the user's reader.
- **Dumps**: iClass dumps go into the Dumps library with export/import as `.bin`, `.json` (Iceman schema), `.eml` and Flipper `.picopass`. Round-trip tests.
- **Simulate**: from a dump (`hf iclass eload` + `hf iclass sim -t 3`), wired into the Simular section.
- Verify every command and flag against this build's commands.json, never guess. Add parser unit tests with real `hf iclass info`/`reader`/`dump`/`chk` output samples (take them from the RRG repo docs/tests or real runs). i18n in both languages, all themes.
- Hardware test: only `hf iclass info`/`reader` (read-only) if an iClass card happens to be present. No writes, no key changes.

### R-12 · paquete(s): A, B, C

Another requirement: a dedicated **NTAG / MIFARE Ultralight section**.

- **Identify**: `hf mfu info` parsed into a card view: exact type (NTAG203/210/212/213/215/216, NTAG I2C, Ultralight / C / EV1 / Nano / AES), UID with the BCC checks, version info (GET_VERSION), the originality signature with its verification result (valid NXP / unknown / clone), lock bits and dynamic lock bits decoded, CC (capability container), the config pages (AUTH0, ACCESS, PROT, CFGLCK, NFC counter, mirror), password protection status, and whether it's a magic card (gen1a/gen2/"UL-C magic"/ NTAG21x magic) when detectable.
- **Read**: `hf mfu dump`/`rdbl`, with a page viewer (4 bytes per page) that colours page roles: UID/BCC, lock, CC, user memory, dynamic lock, config, PWD/PACK. Support password-protected tags: a password field (`-k`), plus known-password helpers. Amiibo-style tags derive the PWD from the UID, so offer that derivation as an optional button, along with the Xiaomi and other derivations the client supports via `hf mfu pwdgen`. For Ultralight-C, use the 3DES key with default keys tried automatically.
- **NDEF**: decode the content with `hf mfu ndefread` / `nfc decode`, plus a native Rust NDEF parser for display. Show the records in a friendly form: URI (clickable), Text (language + text), Wi-Fi credential (SSID/auth/password with "show" toggle), vCard, Smart Poster, Android Application Record, MIME (raw/hex), and unknown records as hex.
- **NDEF writer** (destructive-confirmation): compose records (URL, text, Wi-Fi, vCard, phone, email, SMS, geo, app launch) with a capacity meter for the chosen tag type, encode the TLV correctly, and write with `hf mfu wrbl` page by page or the client's ndef write command if this build has one. Verify with a read-back. Warn and refuse if the tag is locked or password-protected without the password.
- **Other writes** (destructive-confirmation, red warning for irreversible ones):
  - restore a dump (`hf mfu restore`, with options for magic cards / skip special pages);
  - set the UID on magic cards (`hf mfu setuid`);
  - set or remove the password (writing PWD/PACK/AUTH0) with explanations;
  - lock bits, with a strong "IRREVERSIBLE" warning and typing the word to confirm.
- **Dumps**: Ultralight/NTAG dumps go into the Dumps library with export/import as `.bin`, `.json` (Iceman `hf mfu dump` schema), `.eml`, Flipper `.nfc` (Ultralight/NTAG device type) and an NDEF-only `.ndef`. Round-trip tests.
- **Simulate**: `hf mfu eload` + `hf mfu sim -t 7` (NTAG215 etc. with the right `-t` from commands.json), wired into Simular, including the type mapping per NTAG model.
- Verify every command/flag against this build's commands.json. Parser unit tests with real `hf mfu info`/`dump` output samples and NDEF test vectors (from the NFC Forum examples). i18n both languages, all themes.
- Hardware test: `hf mfu info`/`dump`/`ndefread` only (read-only), if an NTAG happens to be present.

### R-13 · paquete(s): A

Another requirement: a dedicated **MIFARE DESFire section** (EV1/EV2/EV3/Light), following the Iceman `hf mfdes` command family of THIS build. Verify every command and flag in commands.json; the mfdes CLI changed a lot over time, so never guess.

- **Identify**: `hf mfdes info` parsed into a card view:
  - UID, hardware/software version mapped to the product name (EV1/EV2/EV3/Light, storage size), free memory;
  - the originality signature check;
  - PICC key settings (master key type DES/2K3DES/3K3DES/AES, key version, whether listing apps is free) and default-key status.
- **Applications/files explorer**:
  - `hf mfdes lsapp` / `getappnames` / `getaids` gives a tree of AID → files, with the app's key settings and number of keys;
  - per file: type (standard, backup, value, linear/cyclic record), size, communication mode (plain/MAC/encrypted) and access rights (read/write/RW/change), decoded into human terms.
  - Known AIDs get names from a bundled lookup table, using the client's `aid_desfire.json` from the client resources dir if present (HID SIO/Seos-on-DESFire, transit cards, university/campus, LEAF, etc.).
  - Show MAD (`hf mfdes mad`) when present.
- **Authentication**: try the default keys automatically (`hf mfdes detect` if available, otherwise `hf mfdes auth` with the common defaults per key type: all-zero DES/2K3DES/3K3DES/AES, factory keys), app by app, with progress. Manual key entry per app/key number with type, KDF options (`--kdf` AN10922/Gallagher if the build supports them), and secure channel choice (D40/EV1/EV2). Save found keys to a DESFire key store in the app data dir (separate from the MIFARE dictionary).
- **Read**: read files you have access to (`hf mfdes read`/`getvalue`/record reads), shown in a hex viewer with an ASCII column and a value-file decoder. "Leer todo lo accesible" button that walks every app/file with the known keys and builds a structured dump.
- **Be honest about limits**: DESFire uses DES/3DES/AES with no known practical attack for the Proxmark Easy. Without the keys the app can only show public info and free-access files. State this in the UI ("sin la clave no se puede leer este fichero") and never imply it can crack keys.
- **Writes** (all behind the destructive-confirmation dialog):
  - create/delete app, create/delete file, write data/value/record, change key/key settings.
  - **Format PICC** (`hf mfdes formatpicc`) gets a big red IRREVERSIBLE warning with a typed confirmation.
  - **Change key** gets the same, plus a check that the user has saved the new key first (show it, require "He guardado la clave").
- **Dumps**: a structured DESFire dump (apps → files → data + key settings + which parts were unreadable) in the Dumps library, exported as Iceman-compatible JSON where one exists or the app's own documented JSON, plus a human-readable `.html`/`.txt` report. Import back for viewing. Flipper `.nfc` DESFire files import as info/data-only.
- **Simulation**: the Easy can't fully emulate DESFire. If this build has any DESFire sim, wire it in; otherwise offer UID-only `hf 14a sim` with the correct ATQA/SAK and say clearly that it only fakes the UID.
- Parser unit tests with real `hf mfdes info`/`lsapp`/`getappnames` output samples (from the RRG repo docs or the client's own tests). i18n both languages, all themes.
- Hardware test: only `hf mfdes info`/`lsapp` (read-only) if a DESFire happens to be present. No auth brute loops, no writes.

### R-14 · paquete(s): B

Another requirement: give **HID Prox** (125 kHz HID ProxCard II / ISOProx / ProxKey) its own section, expanding the basic HID support already in the LF flows.

- **Read**: `lf hid reader` (with a continuous mode `-@` if the build supports it, stoppable) and `lf search` fallback. Show:
  - the raw value;
  - bit length;
  - the decoded Wiegand formats the client lists, prioritising the most likely one with the parity check result (✔/✘);
  - the facility code (FC), card number (CN), issue level/OEM where the format has them;
  - the number printed on the card when it's derivable.
  Use `wiegand decode --raw` for formats the reader output didn't decode.
- **Format catalogue**: a reference panel listing every format this build supports (`wiegand list`), with bit length, field layout (a coloured bit diagram showing parity/FC/CN/other) and a short description (H10301 26-bit, H10302 37-bit, H10304 37-bit with FC, Corporate 1000 35/48-bit, Indala-style, Casi-Rusco, Kantech, etc.).
- **Encoder**: pick a format and enter FC/CN (with validated ranges per format). It computes the raw/wiegand value with parity (`wiegand encode`), shows the bit diagram, and allows copy/save to the library.
- **Clone** (destructive-confirmation) to a T5577 with `lf hid clone` (`-w <format> --fc --cn` or `-r <raw>`), choosing the right variant for long formats. Optionally clone to EM4305 if the build supports it (`--em`). Verify by reading back automatically and comparing.
- **Simulate** with `lf hid sim` (same format/FC/CN inputs), wired into Simular.
- **Reader testing**: `lf hid brute` exists for testing readers you own. Include it as an advanced, collapsed "Probar lector (pentest autorizado)" tool:
  - a notice that it's only for systems you own or are authorised to test;
  - FC/CN range with a hard upper bound;
  - a delay option and a clear stop button;
  - a log of what it tried.
  It is a simulation, so it doesn't need the write confirmation, but it needs an explicit "Entiendo" checkbox before the first run.
- **Batch**: read many cards in a row ("modo lote"), each read appended to a table (time, format, FC, CN, raw) with CSV export. Useful for cataloguing a stack of badges.
- **Dumps/library**: HID credentials are saved with their decoded fields, export/import as Flipper `.rfid` (H10301 and the HIDProx generic type), Proxmark-compatible JSON and CSV.
- Verify every command/flag against commands.json. Unit tests for the Wiegand encode/decode (with parity) of the main formats against the client's own results, and parsers with real `lf hid reader` output. i18n both languages, all themes.
- Hardware test: `lf hid reader` only (read-only) if a HID card happens to be present. No clone, no brute.

### R-15 · paquete(s): C

Requirement upgrade from the user: map EVERY field of EVERY command and EVERY script of the Proxmark3 client into the GUI. Not just a list with a generic text box.

**1. Every command, every option (100% coverage, enforced by a test):**
- From this build's commands.json, generate a typed form field for every option of every command; no option is left as free text unless it really is free text. Infer the type from the help text and option syntax:
  - flags → checkbox;
  - `<hex>` with a byte length (e.g. "key, 6 hex bytes") → hex input with a length check and formatting;
  - `<dec>` with ranges → number with bounds;
  - `<fn>` / file options → a file picker filtered by the expected extension, plus "from library" for dumps/keys;
  - enumerations listed in the help (e.g. `--1k --2k --4k`, `-t <1..10>` types with descriptions, key type A/B, cipher DES/2TDEA/3TDEA/AES, channel d40/ev1/ev2, wiegand formats) → dropdown with each option's description;
  - mutually exclusive groups → radio group;
  - repeated options → list editor;
  - required vs optional highlighted.
- Keep a hand-written override table (in a data file, not scattered code) for options the heuristics get wrong, e.g. a better widget, a range, or a link to the library. Each override is a reviewable entry.
- A **coverage test** iterates all commands × all options in commands.json and fails if any option has no widget mapping, or only falls back to generic text without an override saying that text is correct. Report the coverage numbers in the final report.
- Each form shows the option's original help text as a tooltip, a live preview of the exact command line, examples from commands.json as one-click "Rellenar con este ejemplo", and a "Cargar valores de la última tarjeta leída" helper that prefills UID/keys/blocks from the current card context where the field names match.

**2. Every script:**
- Enumerate the scripts that ship with the installed build, re-scanning when the build changes:
  - Lua scripts in `client/luascripts/*.lua` (run with `script run <name> <args>`; `script list` to cross-check);
  - command scripts in `client/cmdscripts/*.cmd` (run with `-s`/`script run` or by feeding lines);
  - Python scripts in `client/pyscripts` only if this build has Python support (`hw version` said "Python script support: absent" on Windows, so show them as unavailable with the reason on Windows and enable them on Linux if the compiled client has Python).
- Parse each Lua script's header. RRG scripts declare `author`, `version`, `desc`, `example` and `usage` strings, and an `arguments` block listing `-x <val>  description`. Generate a typed form from the arguments with the same type heuristics as for commands. Show the description, author, version and examples, and categorise the scripts (MIFARE, LF, iClass, utilities…) from the name and description.
- `.cmd` scripts: show their contents (the list of commands they run) and a "Ejecutar" button with confirmation if any line is destructive.
- Script runs stream output live into the result panel and are cancellable, sharing the queue/session rules with commands.
- Override data file for scripts too, plus a coverage test: every script found in the build has a form or an explicit override (e.g. "sin argumentos").
- Mark destructive scripts (the ones that write/format/wipe/clone, from name and description keywords plus the override list) with the warning badge and the confirmation dialog.

**3. Integration:**
- Commands and scripts both appear in the Comandos explorer (with a "Scripts" category) and in the Ctrl+K palette, with favourites and recents.
- The final report must include: total commands, total options, % with a specific widget, number of overrides; and total Lua/cmd/py scripts, % with a parsed form.

### R-16 · paquete(s): B

Another requirement: give **EM4100 / EM410x** its own section, mirroring the HID Prox one, plus the EM chips commonly used as writable blanks.

- **Read**: `lf em 410x reader` (continuous `-@` mode if available, stoppable), with `lf search` as cross-check. Show:
  - the 5-byte ID (10 hex), version/customer byte;
  - **every common printed-number interpretation**, so the user can match it to what's printed on the fob:
    - the 10-digit decimal of the last 4 bytes (e.g. `0012345678`);
    - the "XXX,YYYYY" 3-byte Wiegand-26 style (facility byte + 16-bit number);
    - the full 13-digit decimal;
    - reversed-bit/byte variants that some readers print (the client shows several, so mirror and label them).
  - the 26-bit Wiegand output a typical reader would send.
  - Parity/checksum status from the client output.
- **Clone** (destructive-confirmation) to T5577 (`lf em 410x clone --id`) or EM4305/4469 (the `--em` option if the build has it, otherwise via `lf em 4x05` writes the client supports). Pick the blank type automatically by running `lf t55xx detect` / `lf em 4x05 info` first, and tell the user what blank is on the antenna. Verify by reading back and comparing the ID.
- **Writable EM chips panel**:
  - EM4305/EM4205/EM4469 (`lf em 4x05 info`, `dump`, `read`, decoded config word, lock/protect status; writes and wipe behind confirmation);
  - EM4x50 and EM4x70 when present (`lf em 4x50 info/dump`, `lf em 4x70 info`) in read-only views.
  - Password-protected EM4305: password field plus the client's known-password check if it has one.
- **Encoder**: enter the ID as 10 hex, or from the printed decimal formats (convert back to the ID with ambiguity warnings). Show the resulting ID and allow saving/cloning/simulating.
- **Simulate**: `lf em 410x sim --id`, wired into Simular.
- **Reader testing**: `lf em 410x brute` as an advanced, collapsed "Probar lector (pentest autorizado)" tool, with the same safeguards as HID brute: notice, "Entiendo" checkbox, bounded ID list/range, delay, stop, log.
- **Batch mode**: read many fobs in a row into a table (time, ID, decimal formats) with CSV export.
- **Library/export**: EM credentials stored with the decoded formats, exported/imported as Flipper `.rfid` (EM4100), Proxmark JSON and CSV. EM4305 dumps as `.bin`/`.json`.
- Verify every command/flag against commands.json, never guess. Unit tests for the ID ↔ printed-number conversions (all variants), the 26-bit Wiegand derivation, and parsers with real `lf em 410x reader`/`lf em 4x05 info` output. i18n both languages, all themes.
- Hardware test: `lf em 410x reader` / `lf em 4x05 info` (read-only) only if a fob happens to be present. No clone, no wipe, no brute.

### R-17 · paquete(s): B

Another requirement: a dedicated **T5577 / T55xx section**. The basic detect/dump/wipe was in the LF brief; make it a full tool.

- **Detect**: `lf t55xx detect` (and with password `-p`), parsed into a card view: chip type (T5577/T5557/T5567/Q5/ATA5577), modulation, bit rate, offset, sequence terminator, inverted, password set yes/no, AOR/OTP/fast-write. If detection fails, offer step-by-step diagnosis:
  - try `lf t55xx detect` with the known-password list;
  - try `lf t55xx chk` (with the bundled `t55xx_default_pwds.dic` and the user dictionary);
  - try `lf t55xx detect --force`/downlink modes (`-r 0..3`, fixed-bit/long-leading/leading-zero/1-of-4) if the build has them;
  - explain that a card may be password-locked or wrongly configured.
- **Config block decoder/editor**: block 0 decoded bit by bit into named fields (master key, data bit rate, X-mode, modulation, PSK clock, AOR, OTP, max block, password enable, ST, fast downlink, inverse data, init delay) with a visual bit map. Editing any field recomputes the hex and vice versa. Presets for the common emulation targets (EM4100, HID, Indala, AWID, FDX-B, Paradox, Viking, Pyramid, Keri, Noralsy, NexWatch…) using the client's `lf t55xx config` presets / known config values from the RRG docs. "Aplicar configuración" writes block 0 (destructive-confirmation).
- **Read**: `lf t55xx dump` (pages 0 and 1, with password if needed) and `lf t55xx read -b`, shown in a block table (block, hex, binary, role: config / data / password (block 7) / page-1 traceability and analog front-end blocks), with a "¿Qué contiene?" decode that recognises the emulated credential from the config + data blocks (reuse the EM/HID/… decoders) and shows it, e.g. "Este T5577 emula un EM4100 con ID …".
- **Write** (destructive-confirmation): single block write (`lf t55xx write -b -d [-p] [--pg1]`), restore from a dump (`lf t55xx restore`), set/change/remove password with a red warning: a forgotten password locks the card. Show the new password and require "He guardado la contraseña". Writing block 0 with a wrong config or with password enabled shows an extra warning.
- **Wipe** (`lf t55xx wipe`, optional `-p`) with confirmation and an automatic detect afterwards to confirm the factory state.
- **Recovery helper** for "bricked"/unknown T5577s: guided sequence of detect with downlink modes, `chk` with dictionaries, `lf t55xx bruteforce` (password brute, only on the user's own card: bounded range, ETA, stop button) and then wipe. Show progress and what each step means.
- **Trace / info**: `lf t55xx info` and `lf t55xx trace` (page 1 traceability data: manufacturer, lot, wafer) decoded.
- **Library/export**: T55xx dumps as `.bin`/`.json` (Iceman `lf t55xx dump` schema), plus a summary; import back, with "Restaurar a tarjeta".
- Clone flows from the EM4100, HID Prox and Flipper imports use this section's detect/verify logic, so the clone result is always verified through the T5577 decode.
- Verify every command/flag against commands.json. Unit tests for the block-0 encode/decode (round trip on all presets against values the client reports), downlink mode handling and parsers with real `lf t55xx detect`/`dump` output. i18n both languages, all themes.
- Hardware test: `lf t55xx detect`/`dump`/`info`/`trace` (read-only) only if a T5577 happens to be present. No writes, wipes, chk or bruteforce.

### R-18 · paquete(s): B

Another requirement: a dedicated **Indala** section (Motorola/HID Indala, PSK1 125 kHz), same pattern as HID Prox / EM4100.

- **Read**: `lf indala reader` (continuous `-@` if available, stoppable), with `lf search` cross-check. Show:
  - raw data for 64-bit and 224-bit cards, and which one it is;
  - the decoded fields the client reports (e.g. Indala 26-bit FC/CN, "heden" number, checksum, UID/raw);
  - any Wiegand interpretation via `wiegand decode`.
  Flag the unknown/proprietary 224-bit layouts honestly as raw-only when the client can't decode them.
- **Demod help**: Indala is PSK and reads can be flaky on the Easy's antenna. If the reader fails, offer a guided retry: reposition, `lf indala demod` on a fresh `lf read`/`data samples`, and the client's demod options (inverted, clock/offset) where commands.json lists them. Show a small signal-quality hint from the output.
- **Encoder**: enter Indala 26-bit FC/CN (validated) or a 4-digit "heden" if the build supports it (`lf indala clone --fc --cn` / `--heden`), or raw 64/224-bit hex. Show the resulting raw and save it to the library.
- **Clone** (destructive-confirmation) to T5577 with `lf indala clone` (64-bit and `--long`/224-bit variants per commands.json, and `--q5`/`--em` if available). It uses the T5577 section's detect first and verifies by reading back.
- **Simulate**: `lf indala sim` (raw / FC-CN / heden as supported), wired into Simular.
- **Reader testing**: `lf indala brute` if this build has it, as the collapsed "Probar lector (pentest autorizado)" tool with the same safeguards. If the build lacks it, don't add one.
- **Batch mode** with CSV export, and **library/export** as Flipper `.rfid` (Indala26 key type: map the Flipper data bytes correctly), Proxmark JSON and CSV. Import Flipper Indala26 files.
- Verify every command/flag against commands.json. Unit tests for the Indala 26 FC/CN ↔ raw encoding (compared to client results) and parsers with real `lf indala reader` output for 64 and 224-bit cards. i18n both languages, all themes.
- Hardware test: `lf indala reader` (read-only) only if an Indala card happens to be present. No clone/brute.

### R-19 · paquete(s): B

Another requirement: **AWID**, and generalise. The user keeps asking for LF types one by one, so build a single **LF credential framework** and apply it to EVERY LF protocol this build supports, instead of separate bespoke code per type.

**Framework** (per protocol, driven by a data/trait definition plus commands.json):
- **Read** (`lf <proto> reader`, continuous `-@` if supported, `lf search` cross-check), decoded fields, Wiegand interpretation where applicable.
- **Encoder** with validated fields.
- **Clone** to T5577 (and `--q5`/`--em` variants if listed) through the T5577 detect/verify path, with destructive confirmation.
- **Simulate** via Simular.
- **Reader-test brute** only if `lf <proto> brute` exists, with the standard safeguards.
- **Batch mode** with CSV export.
- **Library** plus Flipper `.rfid` import/export when Flipper has that key type, JSON and CSV.
- **Demod retry help** for flaky PSK/FSK reads.
- The HID Prox, EM4100 and Indala sections already requested become instances of this framework, keeping their extra features (printed-number formats, heden, 224-bit, writable EM chips…).

**AWID specifics**: `lf awid reader` decoding of the 26/34/37/50-bit formats with FC/CN (and the card number printed on AWID cards), `lf awid clone --fmt --fc --cn`, `lf awid sim`, `lf awid brute` if present. Flipper `AWID` key type mapping. Tests for FC/CN ↔ raw on each format against client results.

**Then cover every other LF protocol in commands.json** (enumerate `lf *` subtrees with a reader/demod command). Expected list, which you must confirm from the file: io (ioProx), fdxb (ISO 11784/5 animal tags: country code, national ID, animal/non-animal flags, extended data; plus a country-name lookup), paradox, viking, pyramid, keri (internal/MS formats), gallagher, nexwatch (Nexkey/Quadrakey), pac (Stanley), securakey, gproxii, noralsy, jablotron, presco, guardall/gprox, visa2000, motorola, cotag, destron, idteck, nedap, zx8211, hitag (Hitag1/2/S as their own panel: `lf hitag info/reader/dump`, with key/password handling and honest limits), em 4x50/4x70 (already in EM), ti, and any others present.
- Each one gets the framework features that its commands support. Never invent a command: if a protocol only has `reader`/`demod`, it's read-only, and the UI says so.

**Navigation**: one "LF" area with a protocol picker (search, icons/badges for read/clone/sim/brute support) plus an "Auto-detectar" button running `lf search` that jumps to the right protocol panel. HID, EM4100, Indala, AWID, T5577 and FDX-B are pinned as favourites.

**Tests**: a coverage test that every LF protocol in commands.json with a reader/demod command has a framework entry. Parser tests per protocol using real output samples (from the RRG repo / docs). i18n both languages, all themes.

**Hardware**: read-only `lf <proto> reader`/`lf search` only, on whatever card is present.

### R-20 · paquete(s): A, B, C

The user approved: apply the same "cover everything" approach to **all HF (13.56 MHz)**, with an **HF card framework** parallel to the LF one.

**Framework** (per protocol/card family, driven by a definition plus commands.json):
- **Identify/info** with a parsed card view.
- **Read/dump** into a typed viewer (blocks/pages/files as appropriate).
- **Key/password handling**: check against dictionaries and save found keys, with a separate key store per family.
- **Decoders** for known data structures.
- **Writes** with destructive confirmation; irreversible actions require typed confirmation.
- **Simulate/emulate** via Simular, only when a sim command exists.
- **Dumps library** with import/export (Iceman JSON/bin/eml plus Flipper where Flipper supports the type).
- **Batch mode** (UID logging with CSV).
- **Sniff**: `hf <proto> sniff` where available, with the trace viewer below.
- **Honest limits panel** saying what the Easy cannot do for this card.
- MIFARE Classic, iClass, NTAG/Ultralight and DESFire (already specified) become instances of this framework and keep all their extra features.

**Cover every HF subtree in commands.json** (enumerate it; confirm the list from the file, don't assume). Expected:
- **14443-A generic** (`hf 14a`: reader/info/apdu/raw/sim/sniff, with an APDU console and ISO7816 status-word decoder);
- **14443-B** (`hf 14b`: info/reader/dump for SRI512/SRIX4K/ST25TB, apdu);
- **ISO15693** (`hf 15`: info/rdbl/dump/wrbl/restore/sim/csetuid for magic, NXP ICODE SLIX/SLIX2 privacy/password handling);
- **MIFARE Plus** (`hf mfp`: info, SL detection, chk/dump in SL1/SL3 where supported);
- **FeliCa** (`hf felica`: reader/info/dump of service codes where supported, Lite-S);
- **Legic** (`hf legic`: reader/info/dump/restore/sim, eload/esave);
- **ST25TA** (`hf st25ta`: info/ndefread/protect);
- **Topaz/Jewel** (`hf topaz`);
- **CryptoRF** (`hf cryptorf`), **ICLASS SE/SEOS info** (`hf seos` info only, with the honest limit), **LTO** (`hf lto`), **Texkom** (`hf texkom`), **Thinfilm** (`hf thinfilm`), **Fudan** (`hf fudan`), **Gallagher** (`hf gallagher`, DESFire-based), **CIPURSE** (`hf cipurse`), **NTAG424 DNA** (`hf ntag424`: info, SUN/SDM message verification), **Vas** (`hf vas`), **Ksx6924**/T-money (`hf ksx6924`), **EMV** (`emv`: reader/scan/search/exec with a decoded TLV tree; mask the PAN by default with a "mostrar" toggle, and never store full PAN or track data in the library unless the user explicitly saves it), **smart** only if relevant (Easy has no smartcard slot, so mark it unavailable), **nfc** (`nfc` decode/type1/2/4a/barcode), **mf magic detection** (`hf mf info`, gen1a/gen2/gen3/gen4 GTU/GDM with their dedicated commands as a "Tarjetas mágicas" panel: detect generation, read/write config, set UID, with strong warnings on config writes that can brick gen4 cards), **xerox**, **aliro**, **iso14443-4 / 7816 apdu** helpers, and whatever else is present.
- Each gets the framework features its commands support. If a family only has info, it's info-only and the UI says so.

**Navigation**: one "HF" area with a family picker (search, badges for read/write/sim/sniff support) plus an **"Auto-detectar"** button running `hf search` that jumps to the matching panel. MIFARE Classic, NTAG/Ultralight, iClass, DESFire, ISO15693 and Magic cards pinned as favourites.

**Trace viewer** (shared HF/LF): `trace list -t <proto>` parsed into a table (time, src reader/tag, hex, CRC ok, annotation), with filtering, `trace save/load` (.trace) via the library, and "Sniff → ver traza" flow.

**Tests**: a coverage test that every HF subtree in commands.json with an info/reader command has a framework entry. Parser tests per family with real output samples from the RRG repo/docs. i18n both languages, all themes.

**Hardware**: read-only info/reader/search commands only, on whatever card is present. No writes, no magic config writes, no long sniff loops (one short sniff started/stopped from the GUI is fine).

### R-21 · paquete(s): A, C

Detail for the ISO15693 instance of the HF framework (`hf 15`); the user explicitly asked for it, so make it complete:

- **Identify**: `hf 15 info`, `hf 15 reader`, `hf 15 scan`/`findafi` if present. Card view with:
  - UID with the manufacturer decoded from byte 6 (NXP, TI, ST, Infineon, EM…) and the chip model (ICODE SLI/SLIX/SLIX-S/SLIX-L/SLIX2/DNA, Tag-it HF-I, ST LRI/M24LR/ST25DV, EM4233…);
  - DSFID, AFI (decoded family name), block size and count, IC reference;
  - lock status per block;
  - EAS state, and NXP originality signature check where supported.
- **Read/dump**: `hf 15 rdbl`/`rdmulti`/`dump` into a block viewer with locked blocks marked. NDEF Type 5 decode via the shared NDEF parser (`hf 15 ndefread` or `nfc type5` if present).
- **NXP ICODE SLIX features**:
  - privacy mode detect/disable with password (`hf 15 slixdisable`/`slixprivacydisable` names per commands.json);
  - EAS enable/disable/protect;
  - AFI/DSFID write and lock;
  - read/write/destroy/privacy/EAS password types, with known default passwords tried (e.g. the common 0x0F0F0F0F privacy one), but only from the dictionary;
  - "destroy" and "lock" behind typed IRREVERSIBLE confirmation.
- **Writes** (destructive confirmation): `hf 15 wrbl`, `restore`, `writeafi`/`writedsfid`, lock blocks (typed confirmation).
- **Magic UID cards**: `hf 15 csetuid` (gen1/gen2 variants per commands.json) with a warning.
- **Emulate**: `hf 15 eload` + `hf 15 sim`, wired into Simular.
- **Sniff + trace**: `hf 15 sniff` → `trace list -t 15`.
- **Library**: export/import as `.bin`/`.json` (Iceman `hf 15 dump` schema) and Flipper `.nfc` for SLIX types (Flipper supports ISO15693-3 / SLIX in Version 4 files; follow their spec doc). Round-trip tests.
- Parser tests with real `hf 15 info`/`dump` samples. i18n, all themes. Hardware: read-only `hf 15 info`/`reader`/`dump` only, if such a tag is present.

### R-22 · paquete(s): A, C

Detail for the FeliCa instance of the HF framework (`hf felica`); the user explicitly asked for it:

- **Identify**: `hf felica reader`/`info`. Card view with:
  - IDm (manufacturer code + card ID), PMm (IC code decoded to chip: RC-S915, RC-SA00/01 FeliCa Standard, Lite, Lite-S RC-S966, Link, Plug…), with maximum response time parameters decoded from PMm;
  - system codes (`hf felica rqsyscode`) with known names: 0x0003 transit (Suica/ICOCA/PASMO…), 0xFE00 common area (Edy/nanaco/WAON), 0x12FC NDEF, 0x88B4 Lite-S, etc.
- **Services**: `hf felica rqservice` (or the build's service enumeration / dump command) gives a tree of system → area → service codes, with attribute decoding (random/cyclic/purse, read-only vs read-write, auth required vs no-auth).
- **Read**:
  - `hf felica rdbl`/`rdunencrypted` on unauthenticated services, in a block viewer (16-byte blocks);
  - `hf felica dump` if present;
  - FeliCa Lite/Lite-S: `hf felica litedump`, decoding the Lite-S memory map (S_PAD, REG, RC, MAC, ID, D_ID, SER_C, SYS_C, CKV, CK, MC, WCNT, MAC_A, STATE, CRC_CHECK) with names.
- **Decoders**: transit card history (Suica-family service 0x090F, 20 records: date, terminal type, process type, entry/exit station codes, balance) decoded into a readable table. Show raw station codes (no bundled station database), and note the decode is best-effort for Japanese IC transit cards. Edy/nanaco/WAON balances only where readable without auth.
- **NDEF** on FeliCa (Type 3 tag, system 0x12FC): decode via the shared NDEF parser.
- **Writes** (destructive confirmation): `hf felica wrbl` / `wrunencrypted` on writable no-auth services and Lite-S writable areas. Lite-S MC (memory configuration) block writes can permanently lock the card, so they need typed IRREVERSIBLE confirmation.
- **Honest limits**: services that require authentication (e.g. most purse/value areas) can't be read without keys, and the Easy can't do FeliCa Standard mutual authentication without keys. Say so per service with a lock icon.
- **Emulate/sniff**: `hf felica sim` / `litesim` if present, wired into Simular. `hf felica sniff` → `trace list -t felica`.
- **Library**: dumps as `.json`/`.bin` (Iceman schema where one exists, otherwise the app's documented JSON) plus an HTML/TXT report. Flipper `.nfc` FeliCa import (Flipper stores IDm/PMm and data in recent firmware; follow their spec) and export when the format supports it.
- Verify every command against commands.json; the felica command set has changed between versions. Parser tests with real `hf felica reader`/`info`/`litedump` output. i18n, all themes.
- Hardware: read-only `hf felica reader`/`info` only, if a FeliCa card is present.

### R-23 · paquete(s): A

Detail for the LEGIC instance of the HF framework (`hf legic`); the user explicitly asked for it:

- **Identify**: `hf legic reader`/`info`. Card view with:
  - MCD/MSN (UID), card type (MIM22/MIM256/MIM1024, i.e. LEGIC prime) and size;
  - DCF (decremental field) decoded: master token / segmented / unsegmented, token type (IAM/SAM/GAM/XAM);
  - stamp, WRP/WRC/RD flags.
  If the tag is LEGIC advant (ISO14443/15693-based), say the Easy's `hf legic` only handles prime and point to the 14a/15 panels for whatever is readable there.
- **Segments**: parse the segment headers into a list (segment number, length, valid/deleted, WRP write-protect length, WRC, RD flag, stamp, CRC status) with each segment's data in a hex viewer. Mark the protected parts.
- **Read/dump**: `hf legic dump` / `rdbl` into the viewer, with CRC8/CRC16 validation per segment (`hf legic crc` helper if present).
- **Emulator memory**: `hf legic eload`/`esave`/`eview` and `hf legic sim` (MIM22/256/1024 types per commands.json), wired into Simular.
- **Writes** (destructive confirmation):
  - `hf legic wrbl`, `restore` (with the client's handling of the obfuscation/CRC; follow its options);
  - `hf legic wipe` with a typed IRREVERSIBLE confirmation;
  - changing DCF/segment headers with an extra warning, since a broken header can make the card unusable on the user's reader.
- **Honest limits**: LEGIC prime security is the proprietary obfuscation the client already implements. Don't claim more than the client can do. LEGIC advant secure data (SAM/keys) isn't accessible.
- **Sniff + trace**: `hf legic sniff` if present → `trace list -t legic`.
- **Library**: `.bin`/`.json`/`.eml` (Iceman legic dump formats), with round-trip tests. No Flipper format (Flipper doesn't support LEGIC), so say so in the export picker.
- Verify every command against commands.json. Parser tests with real `hf legic info`/`dump` output. i18n, all themes.
- Hardware: read-only `hf legic reader`/`info`/`dump` only, if a LEGIC card is present.

### R-24 · paquete(s): A

Detail for the MIFARE Plus instance of the HF framework (`hf mfp`); the user explicitly asked for it:

- **Identify**: `hf mfp info`. Card view with:
  - UID (4/7 byte), ATQA/SAK/ATS, version (GetVersion) mapped to the product (Plus S, X, SE, EV1, EV2; 2K/4K);
  - **security level** detection (SL0 unpersonalised, SL1 MIFARE Classic-compatible, SL2, SL3 AES), shown prominently because it decides what's possible;
  - originality signature check.
- **SL1** (Classic-compatible mode): the card behaves like MIFARE Classic, so route to the MIFARE Classic tools (autopwn, dump, editor) with a banner. EV1+ in SL1 often uses hardened Crypto1, and the client's `hf mf autopwn` picks the right attack (hardnested/static nested), so show which one it chose. Mention that SL1 cards may also expose the AES sector keys for the SL3 switch, which need SL3 tools.
- **SL3** (AES):
  - `hf mfp chk` with the bundled AES key dictionary (`mfp_default_keys.dic`) plus the user's AES key store, by sector/key A/B, with progress;
  - `hf mfp dump`/`rdbl`/`rdsc` with found keys, into a sector viewer (16-byte blocks, AES keys per sector);
  - MAD (`hf mfp mad`) and NDEF (`hf mfp ndefread`) decoding.
  - Plain read access, MAC'd/encrypted communication options per commands.json.
- **SL0** (unpersonalised): show it's in factory state. Personalisation (`hf mfp initpersonalization`/`wrp`/`commitp` and writing the AES keys/config) only behind typed IRREVERSIBLE confirmation, with an explanation that committing personalisation and switching security levels is permanent (SL1→SL3 cannot be undone).
- **Writes** in SL3 (`hf mfp wrbl`, `chkey`/change key, `chconf`) with destructive confirmation; changing keys requires "He guardado la clave".
- **Honest limits**: AES SL3 has no practical attack on the Easy. Without keys only public info, the free sectors and the signature are readable. Say so per sector with a lock icon.
- **Emulate**: no full MIFARE Plus SL3 emulation on the Easy. For SL1, offer MIFARE Classic emulation of the dump (`hf mf eload` + `hf mf sim`); otherwise UID-only `hf 14a sim`, clearly labelled.
- **Library**: dumps as `.json`/`.bin`/`.eml` (SL1 in MIFARE Classic formats including Flipper `.nfc` as Classic; SL3 in the app's documented JSON with AES keys), plus HTML/TXT report. Round-trip tests.
- Verify every command against commands.json. Parser tests with real `hf mfp info` output (SL1 and SL3 examples). i18n, all themes.
- Hardware: read-only `hf mfp info` only (and `chk` NOT run on hardware), if such a card is present.

### R-25 · paquete(s): A

Detail for the EMV (contactless bank/payment cards) instance of the HF framework (`emv` command tree); the user explicitly asked for it. It's a **read-only inspection tool for the user's own cards**, with privacy built in.

**Read** (`emv reader`/`emv scan`/`emv search`/`emv exec`/`emv pse` per commands.json):
- PPSE/PSE → list of AIDs with names from the client's `aid_list.json` (Visa, Mastercard, Maestro, Amex, Discover, JCB, UnionPay, girocard, etc.) and priority.
- SELECT → GPO → READ RECORD flow, shown as steps.
- **TLV tree viewer**: every tag decoded with its name and meaning (from the client's EMV tag dictionary output, or a bundled tag table taken from public EMV specs). Interpret the common ones:
  - AIP and AFL;
  - CVM list as readable rules;
  - application usage control, card/issuer country (ISO 3166 lookup) and currency (ISO 4217);
  - expiry date, application label, preferred name;
  - kernel/scheme;
  - offline auth method supported (SDA/DDA/CDA, from AIP);
  - transaction log format/entries if the card exposes them (Log Entry 9F4D / 9F4F), with amount/date/currency/country when present.
- Card summary panel: scheme, application label, issuer country, currency, expiry (MM/YY), contactless kernel, auth methods, and "PAN" shown as `•••• •••• •••• 1234`.

**Privacy safeguards (mandatory)**:
- PAN masked everywhere by default (summary, TLV tree tags 5A/57/9F6B/56 track data, raw APDU hex in the console and trace views). A "Mostrar" toggle reveals it for the current session only. It is never persisted.
- Cardholder name (5F20) also masked by default.
- Track 2 equivalent (57/9F6B) never shown unmasked except via the same toggle, and never saved.
- **Saving to the library is opt-in**: the saved EMV record stores only the masked summary and non-sensitive tags by default. Saving the full raw data needs an explicit dialog that explains the risk, and is excluded from batch export.
- No CSV/batch mode for EMV.
- Console and trace output in the app redact PAN/track patterns when the masking is on, including copy-to-clipboard.
- App logs never contain unmasked PAN/track data.

**Not included**: no relay, no transaction generation for payments, no cloning/emulation of payment cards, no CVV/PIN features. `emv` subcommands that do roleplay/sim (if the build has any) are hidden from the curated EMV panel. They still exist in the generic Comandos explorer (which maps everything) but get a warning badge there.

**Honest limits** note: contactless EMV data is mostly public by design. Cryptograms are per-transaction and can't be reused. The Easy reads what any NFC phone app can.

Verify every command against commands.json. Parser tests with real `emv` output samples from the RRG repo (with test/fake PANs only, never real card numbers in fixtures). Masking unit tests covering all display paths. i18n, all themes. Hardware: read-only `emv search`/`reader` only if a card is present, with output kept masked in your logs and report; don't save any real card data in fixtures or screenshots.

### R-26 · paquete(s): A

Detail for **iCLASS SE / SR** inside the iClass section (`hf iclass`); the user explicitly asked for it. Be precise about what a Proxmark3 Easy (no smartcard slot, so no HID SAM) can and can't do.

**Detection**: from `hf iclass info`, distinguish:
- iCLASS Legacy (standard or elite);
- iCLASS SR (legacy credential plus SIO in AA1);
- iCLASS SE (SIO-only, secure key);
- SEOS (different tech: a 14443-4 DESFire-like card; route to the `hf seos` panel).
Use the card config block, app-limit/fuses and, after `hf iclass chk`, which keys work. Show the result prominently, with a short explanation of what each family means.

**What works on the Easy**:
- CSN, config block, e-purse, AIA and app layout: always readable.
- `hf iclass chk` with the bundled dictionaries (standard + elite) and the user's keys:
  - SR cards whose AA1 is under the standard key (or a known elite key) can be dumped: the legacy PACS blocks 6–9 decode as usual (decrypt with the user's transport key file, `wiegand decode`);
  - the **SIO** blocks are shown and recognised as SIO (detect the ASN.1 SIO start/length in the dump) and saved in the dump.
- SE cards whose keys happen to be standard/known (rare but possible on misconfigured sites): same as above.
- `hf iclass loclass` elite key recovery from a reader (already specified) also applies to SE readers configured with an elite key.
- Simulating a dumped SR/SE credential (`hf iclass eload` + `sim -t 3`) and writing it to a compatible blank (destructive confirmation), with the warning that SE readers validating the SIO signature may still reject a copy.

**What doesn't work on the Easy, shown as a clear "Requiere RDV4 + SAM de HID" panel**:
- decoding/validating the SIO payload (the credential inside the SIO is encrypted/signed and needs the HID SAM: the client's `hf iclass sam` command needs the RDV4 smartcard slot);
- reading SE cards with HID's secure (non-standard, non-elite) keys;
- "downgrade" to legacy PACS via the SAM.
List the `hf iclass sam` command as unavailable on this hardware with that reason. It still appears in the generic Comandos explorer, marked "no disponible en Proxmark3 Easy". Never claim the Easy can read an SE credential without keys/SAM.

**Library**: SR/SE dumps store CSN, config, keys used, PACS blocks, the raw SIO blocks and a "SIO no descifrado" flag. Export/import `.bin`/`.json`/`.eml`/Flipper `.picopass`; keep the SIO intact in round trips.

Parser tests with real `hf iclass info` output for legacy, SR and SE cards (from the RRG repo/docs), plus SIO detection tests on sample dumps. i18n, all themes. Hardware: read-only `hf iclass info`/`reader` only, if such a card is present.

### R-27 · paquete(s): A

Detail for the **SEOS** (HID Seos, 14443-4) instance of the HF framework (`hf seos`); the user explicitly asked for it. The seos command set grew a lot in recent Iceman versions, so enumerate exactly what THIS build has in commands.json (e.g. `info`, `pacs`, `adf`, `gdf`, `managekeys`, `sam`, `sim`, `list`, `sniff`) and wire only those.

**Identify** (`hf seos info` plus 14a info): UID (often random per session, so say so), ATS, SEOS applet AID selection result, version/diversifier info the client prints, and the ADF/OID list if exposed without keys. Detect "Seos on DESFire / mobile access (HID Mobile Access phone)" when recognisable from the output, and explain the difference.

**Keys** (`hf seos managekeys` if present): a SEOS key store in the app data dir per site (privacy encryption key, privacy MAC key, auth key; key index; cipher AES/2TDEA per the client's options). Keys are entered by the user; the app never ships, downloads or guesses SEOS keys. Show the client's own key-slot model in friendly form.

**Read with keys** (`hf seos pacs` / `adf` / `gdf` per the build): when the user has the site keys, read the ADF (e.g. the HID access control OID) and the PACS data, decode the PACS with `wiegand decode` into format/FC/CN, and offer "Clonar a LF/iClass" shortcuts where the format allows it (with the usual destructive confirmation and the warning that the original reader may still require SEOS).

**Without keys** (the normal case): a clear limits panel saying that SEOS is mutual-authenticated AES (or 3DES) with HID secure keys, so the Easy can only identify the card. Reading the credential needs the site keys, or an HID SAM (`hf seos sam`, which needs the RDV4 smartcard slot). Mark `sam` "no disponible en Proxmark3 Easy" with the reason.

**Simulate/sniff**: `hf seos sim` if the build has it (it only makes sense with known keys/data; label it so), and `hf seos sniff` / `trace list -t seos` if present. Otherwise UID/ATS-only `hf 14a sim`, labelled as such.

**Library**: SEOS records store UID/ATS/info, the key-store reference (never the raw keys inside an exported dump unless the user opts in), the ADF/PACS data when read, and decoded Wiegand. Export JSON/HTML/TXT. There's no Flipper SEOS format, so mark it unavailable in the picker.

Parser tests with real `hf seos info` output (and `pacs` samples from the RRG docs if available). i18n, all themes. Hardware: read-only `hf seos info` only, if a SEOS card is present.

### R-28 · paquete(s): B

Detail for the **Hitag** family (125 kHz, NXP Hitag 1 / Hitag 2 / Hitag S / Hitag µ) as its own LF panel; the user explicitly asked for it. Iceman splits these across `lf hitag` (Hitag 2/1), `lf hitag hts` (Hitag S) and `lf hitag htu` (Hitag µ) in recent versions, so enumerate exactly what THIS build has in commands.json and wire only those.

**Identify**: `lf hitag reader` / `info`, `lf hitag hts reader`, `lf hitag htu reader` per the build, tried in sequence by an "Auto-detectar Hitag" button (also triggered from LF auto-detect). Card view with:
- UID;
- type (Hitag 1, Hitag 2, Hitag S 256/2048, Hitag µ);
- mode: password vs crypto for Hitag 2, plain/auth for Hitag S;
- the config page decoded (page 3 for Hitag 2: modulation, memory type, lock bits, mode; Hitag S config byte layout), plus lock/OTP status.

**Read/dump**:
- Hitag 2 in password mode: default password tried (`4D494B52` "MIKR" and the build's known ones) then dump;
- crypto mode: with a key (48-bit) from the key store;
- Hitag S: plain or authenticated with key/password;
- Hitag µ: read with password if set.
Page viewer (4-byte pages) with roles (UID, key/password pages, config, user data) and locked pages marked.

**Key recovery** (on the user's own tags):
- Hitag 2 crypto: the client's attacks (`lf hitag crack2` / `lf hitag lookup` / nonce-based attack from a sniffed reader-tag exchange, per this build) as a guided flow: collect nonces by sniffing (`lf hitag sniff`) or simulating to a reader, run the attack with progress and ETA, save the found key.
- Hitag S: the attacks the client offers (e.g. challenge collection with `lf hitag hts` sim/sniff), only if present.
Explain each step; no invented commands.

**Writes** (destructive confirmation):
- `lf hitag wrbl` / `hts wrbl` / `htu wrbl`;
- restore a dump;
- changing password/key or config pages with a red warning: wrong config/lock bits can permanently lock the tag, so require typed IRREVERSIBLE confirmation for lock-bit/OTP changes.

**Emulate**: `lf hitag eload` + `lf hitag sim` (Hitag 2 / Hitag S per the build), wired into Simular, including the nonce-collection mode used by the crack flow. **Sniff**: `lf hitag sniff` → `trace list -t hitag2/hitags`.

**Clone**: Hitag 2 to a writable Hitag 2 or a T5577 in Hitag emulation mode where the client supports it, verified by read-back. If the build can't clone a given type, say so.

**Library**: `.bin`/`.json`/`.eml` per the Iceman hitag dump formats, plus the key store entry. No Flipper Hitag format (Flipper only reads Hitag1 UIDs), so mark it in the picker; import Flipper `.rfid` Hitag1 entries as UID-only.

Parser tests with real `lf hitag` reader/dump output samples for each type, plus round-trip tests. i18n, all themes. Hardware: read-only reader/info/dump only (default password only, no attack loops), if a Hitag tag is present.

### R-29 · paquete(s): B

Detail for **FDX-B / ISO 11784/11785** animal ID tags (134.2 kHz) as a featured LF panel (`lf fdxb`); the user explicitly asked for it.

**Read**: `lf fdxb reader` (continuous `-@` if available, stoppable) and `lf search` cross-check. Show:
- the **15-digit number** formatted as on vet certificates/pet passports (`CCC NNNNNNNNNNNN`, e.g. `724 098100123456`);
- the country code with the country name and flag (ISO 3166 numeric lookup, bundled table, including 900–998 manufacturer codes mapped to the manufacturer where publicly known, and 999 = test tag);
- the national ID;
- animal-application bit (animal vs non-animal), data-block-present flag, extended data (if present: temperature for bio-thermo tags, decoded in °C if the client reports it), retagging counter, user info, CRC status.
Also flag the related HDX (half-duplex) tags: if `lf search` reports an HDX/FDX-A tag, say what it is and what the Easy can do with it.

**Antenna note**: FDX-B is 134.2 kHz. The tune earlier showed the second Easy's LF peak at 117 kHz with only ~14 V at 134 kHz, so show a hint on this panel: "lectura a 134 kHz: la antena de esta Proxmark rinde X V a 134 kHz", reading the last `hw tune` result from the Dispositivo section if available. Recommend putting the tag flat on the antenna centre and keeping it still.

**Encoder**: country (searchable picker, or a manufacturer code) plus national ID (12 digits, validated ≤ 274877906943), animal flag, optional extended data, with a live preview of the formatted 15-digit number.

**Clone** (destructive confirmation) to T5577 (`lf fdxb clone --country --national [--animal] [--extended]`, and `--q5`/`--em` if available), through the T5577 detect/verify path, plus a note that most pet microchips are implanted glass tags that can't be rewritten. Cloning writes a T5577 card/fob, not the implant.

**Simulate**: `lf fdxb sim` with the same fields, wired into Simular (useful to test a pet door or feeder reader).

**Batch mode** for farms/shelters: scan many animals in a row into a table (time, 15-digit number, country, animal flag) with a CSV export and an optional "nombre/nota" column editable per row.

**Library/export**: Flipper `.rfid` (`FDX-B` key type: map Flipper's data bytes exactly per their LfRfid format doc), Proxmark JSON, CSV. Import Flipper FDX-B files.

Unit tests: number formatting/parsing, country lookup, encode ↔ client results, CRC, Flipper FDX-B round trip, and parsers with real `lf fdxb reader` output samples. i18n (country names in both languages), all themes. Hardware: read-only `lf fdxb reader` only, if a tag is present.

### R-30 · paquete(s): B

Detail for **ioProx** (Kantech XSF / ioProx, FSK2a 125 kHz, `lf io`) as a featured LF panel; the user explicitly asked for it. Same framework pattern as HID/AWID:

- **Read**: `lf io reader` (continuous `-@` if available) plus `lf search` cross-check. Show:
  - raw 64-bit data;
  - version, facility code (FC), card number (CN), checksum status;
  - the Kantech-style printed format `XSF(VV)FF:CCCCC` as printed on Kantech fobs, e.g. `XSF(01)65:01337`, so users can match their fob.
- **Encoder**: version (default 01), FC (0–255) and CN (0–65535) validated, live preview of the raw value and the XSF string.
- **Clone** (destructive confirmation) to T5577 (`lf io clone --vn --fc --cn`, and `--q5`/`--em` if available), through the T5577 detect/verify path.
- **Simulate**: `lf io sim` with the same fields, wired into Simular.
- **Reader testing**: only if `lf io brute` exists in this build, with the standard safeguards; otherwise none.
- **Batch mode** with CSV (time, XSF string, FC, CN, raw).
- **Library/export**: Flipper `.rfid` (`IoProxXSF` key type: map its 4 data bytes exactly per the Flipper LfRfid format doc), Proxmark JSON, CSV. Import Flipper IoProxXSF files.
- Unit tests: FC/CN/version ↔ raw encoding and checksum against client results, XSF string formatting/parsing, Flipper round trip, parsers with real `lf io reader` output. i18n, all themes. Hardware: read-only `lf io reader` only, if a tag is present.

### R-31 · paquete(s): B

Detail for **Paradox** (FSK 125 kHz, `lf paradox`) as a featured LF panel; the user explicitly asked for it. Same framework pattern:

- **Read**: `lf paradox reader` (continuous `-@` if available) plus `lf search` cross-check. Show raw data, FC and CN as the client decodes them, checksum/CRC status, and the 26-bit Wiegand interpretation if the client gives one.
- **Encoder**: FC/CN validated (ranges per the client's help), or raw hex. Live preview of the raw value.
- **Clone** (destructive confirmation) to T5577 (`lf paradox clone` with `--fc --cn` or `--raw` per commands.json, plus `--q5`/`--em` if available), through the T5577 detect/verify path.
- **Simulate**: `lf paradox sim` with the same fields, wired into Simular.
- **Reader testing**: only if `lf paradox brute` exists in this build, with the standard safeguards.
- **Batch mode** with CSV (time, FC, CN, raw).
- **Library/export**: Flipper `.rfid` (`Paradox` key type, mapped exactly per the Flipper LfRfid format doc), Proxmark JSON, CSV. Import Flipper Paradox files.
- Unit tests: FC/CN ↔ raw encoding and checksum against client results, Flipper round trip, parsers with real `lf paradox reader` output. i18n, all themes. Hardware: read-only `lf paradox reader` only, if a tag is present.

### R-32 · paquete(s): B

The user asked for **Viking** (`lf viking`) next. Give it a featured panel with the same pattern: reader (+ `-@`, `lf search` cross-check) showing the 32-bit card ID and checksum; an encoder (8 hex ID); clone to T5577 (`lf viking clone --cn`, plus `--q5`/`--em` if available) via detect/verify; sim; brute only if present; batch CSV; Flipper `.rfid` (`Viking` key type) / JSON / CSV import and export; tests against client results.

The user keeps asking one LF protocol at a time. To stop that, **promote EVERY LF protocol in this build to a "featured" panel of the same quality**, not just the basic framework entry. That means for each one:
- its specific decoded fields, including any printed-number format the manufacturer uses where publicly documented;
- an encoder with validated ranges;
- clone/sim/brute per what commands.json offers;
- batch CSV;
- the Flipper key-type mapping where Flipper supports it;
- encode ↔ client and Flipper round-trip unit tests.

That covers Pyramid, Keri, Gallagher, NexWatch, PAC/Stanley, Securakey, GProxII, Noralsy, Jablotron, Presco, Guardall, Visa2000, Motorola, Cotag, Destron, Idteck, Nedap, ZX8211, TI and any others present. Put the per-protocol definitions in data/trait impls so it stays maintainable. Report per-protocol coverage in the final report.

### R-33 · paquete(s): B

Keri specifics for its featured LF panel (`lf keri`), since the user asked explicitly:
- Keri uses two formats: **Internal** (CN only) and **MS** (Keri MS: FC + CN). Read with `lf keri reader` and show both interpretations the client gives, highlighting the detected one.
- Encoder with a format selector (`-t i` / `-t m` or whatever commands.json says), FC/CN validation per format, and a raw preview.
- Clone (`lf keri clone` with type/FC/CN, `--q5`/`--em` if available) through the T5577 detect/verify path; sim (`lf keri sim`).
- Flipper `.rfid` `Keri` key type mapping; batch CSV; tests for both formats against client results.

### R-34 · paquete(s): A, B

Gallagher specifics, since the user asked explicitly. Gallagher exists on both bands, so link the two panels to each other.

**LF** (`lf gallagher`, 125 kHz), featured panel:
- `lf gallagher reader` showing **region code, facility code, card number and issue level** (the four Gallagher credential fields), plus raw and checksum status.
- Encoder with those four fields validated per the client's help.
- Clone to T5577 (`lf gallagher clone --rc --fc --cn --il` or raw per commands.json) via detect/verify; sim; batch CSV; Flipper `.rfid` `Gallagher` key type mapping; tests against client results.

**HF** (`hf gallagher`, MIFARE DESFire-based Gallagher credentials):
- Wire exactly the subcommands this build has (e.g. `reader`, `clone`, `delete`, `diversifykey`, `decode`).
- Reader output shows the same four fields (region, facility, card number, issue level) read from the Gallagher DESFire application, plus the card application directory (CAD) info if the client prints it.
- If the build needs a **site key** for the HF credential, take it from the user (stored in the DESFire key store, never bundled or downloaded). If the client has its own default/known key handling, use that and say which key was used. Without the right key, show the DESFire limits panel.
- Clone/delete (`hf gallagher clone`/`delete`) are destructive DESFire writes, so they need the destructive confirmation and the "He guardado la clave" check when keys change.
- `decode` / `diversifykey` as helper tools.
- Link: when an LF and an HF Gallagher credential have the same four fields, show it.

i18n, all themes. Hardware: read-only `lf gallagher reader` / `hf gallagher reader` only, if a card is present.

### R-35 · paquete(s): B

NexWatch specifics for its featured LF panel (`lf nexwatch`, PSK 125 kHz), since the user asked explicitly:
- `lf nexwatch reader` shows the variant (**Nexkey, Quadrakey, Russian/Honeywell** as the client names them), **ID/card number, mode, magic number, checksum and parity** status, plus raw. PSK reads can be flaky on the Easy, so include the demod retry help.
- Encoder: variant selector (`--nc`/`--qc`/`--hc` or whatever commands.json lists), ID and mode validated, raw preview.
- Clone to T5577 (`lf nexwatch clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf nexwatch sim`); batch CSV; Flipper `.rfid` `Nexwatch` key type mapping; tests for each variant against client results.

### R-36 · paquete(s): B

PAC/Stanley specifics for its featured LF panel (`lf pac`, NRZ 125 kHz), since the user asked explicitly:
- `lf pac reader` shows the **8-character card ID** (PAC/Stanley use an ASCII ID) as the client decodes it, plus raw and parity/checksum status.
- Encoder: 8-char card ID input validated per the client's help (`--cn`), or raw (`--raw`). Preview of the raw value.
- Clone to T5577 (`lf pac clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf pac sim`); batch CSV; Flipper `.rfid` `PAC/Stanley` key type mapping; tests against client results.

### R-37 · paquete(s): B

Securakey specifics for its featured LF panel (`lf securakey`, ASK 125 kHz), since the user asked explicitly:
- `lf securakey reader` shows the **bit length (26/32-bit variants), facility code and card number** as the client decodes them, plus raw and checksum/parity status, with the Wiegand interpretation where it applies.
- Encoder: raw hex input (the client's `clone` takes `--raw`; check commands.json for FC/CN options) with a validated length and preview. If the build only clones from raw, compute the raw from FC/CN only when the encoding is documented in the client source (`cmdlfsecurakey.c`); otherwise accept raw only and say so.
- Clone to T5577 (`lf securakey clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf securakey sim`); batch CSV; Flipper `.rfid` `Securakey` key type mapping; tests against client results.

### R-38 · paquete(s): B

Noralsy specifics for its featured LF panel (`lf noralsy`, ASK 125 kHz), since the user asked explicitly:
- `lf noralsy reader` shows the **card ID and year** fields as the client decodes them (Noralsy encodes a card number plus a year), plus raw and checksum status.
- Encoder: card number and year validated per the client's help (`--cn`, `-y`/`--year` per commands.json), raw preview.
- Clone to T5577 (`lf noralsy clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf noralsy sim`); batch CSV; Flipper `.rfid` `Noralsy` key type mapping if Flipper supports it (check their LfRfid format doc), otherwise JSON/CSV only and say so; tests against client results.

### R-39 · paquete(s): B

Jablotron specifics for its featured LF panel (`lf jablotron`, 125 kHz), since the user asked explicitly:
- `lf jablotron reader` shows the **card ID (as printed on Jablotron fobs, e.g. the decimal/hex card number the client prints)**, the "printed" format if the client gives one, plus raw and checksum status.
- Encoder: card ID validated per the client's help (`--cn`), raw preview.
- Clone to T5577 (`lf jablotron clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf jablotron sim`); batch CSV; Flipper `.rfid` `Jablotron` key type mapping (check their LfRfid format doc); tests against client results.

### R-40 · paquete(s): B

Presco specifics for its featured LF panel (`lf presco`, 125 kHz), since the user asked explicitly:
- `lf presco reader` shows the **site code, user code and the full card number** (Presco uses a "site code + user code" scheme, and the client also accepts a full decimal/hex card number), plus raw and checksum status.
- Encoder: either site code + user code, or the full card number (`--sc --uc` / `-d` per commands.json), validated, with a raw preview and live conversion between both representations.
- Clone to T5577 (`lf presco clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf presco sim`); batch CSV; Flipper `.rfid` mapping only if Flipper supports Presco (check their doc), otherwise JSON/CSV and say so; tests against client results.

### R-41 · paquete(s): B

Visa2000 specifics for its featured LF panel (`lf visa2000`, ASK 125 kHz), since the user asked explicitly. Note: Visa2000 is an access-control tag brand, NOT a Visa payment card, so say so in the panel's description to avoid confusion with the EMV section.
- `lf visa2000 reader` shows the **card number** plus raw, and the checksum/parity status the client reports.
- Encoder: card number validated per the client's help (`--cn`), raw preview.
- Clone to T5577 (`lf visa2000 clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf visa2000 sim`); batch CSV; Flipper `.rfid` mapping only if Flipper supports it (check their doc), otherwise JSON/CSV and say so; tests against client results.

### R-42 · paquete(s): B

Motorola specifics for its featured LF panel (`lf motorola`, PSK 125 kHz Motorola/Indala-family Flexpass), since the user asked explicitly:
- `lf motorola reader` shows the **facility code and card number** as the client decodes them, plus raw and checksum status. It's PSK like Indala, so include the demod retry help. Cross-link to the Indala panel, since the formats are related.
- Encoder: raw hex (`lf motorola clone -r`/`--raw` per commands.json), plus FC/CN → raw only if the client documents that encoding (`cmdlfmotorola.c`); otherwise raw only, and say so.
- Clone to T5577 (`lf motorola clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf motorola sim`); batch CSV; Flipper `.rfid` mapping only if Flipper supports it (check their doc), otherwise JSON/CSV and say so; tests against client results.

### R-43 · paquete(s): B

Cotag specifics for its featured LF panel (`lf cotag`), since the user asked explicitly. Cotag differs from the other LF types, so get its limits right:
- `lf cotag reader` (and `demod`/`read` per commands.json, including the client's read modes such as raw/HIGH-LOW signal options) shows the **card number / facility data** the client decodes, plus raw. Cotag works at ~132 kHz with a special reader field, so add an antenna hint using the last `hw tune` (like FDX-B) and placement advice.
- **Limits**: as far as the Iceman client goes, Cotag is typically read-only. There's usually no `clone` (a T5577 can't emulate Cotag's protocol) and maybe no `sim`. Check commands.json: if clone/sim don't exist, show the panel as "Solo lectura" with that reason, and don't offer the T5577 path.
- Batch CSV and library JSON/CSV; Flipper doesn't support Cotag, so say so in the export picker.
- Parser tests with real `lf cotag reader` output. i18n, all themes. Hardware: read-only reader only, if a tag is present.

### R-44 · paquete(s): B

Idteck specifics for its featured LF panel (`lf idteck`, PSK 125 kHz), since the user asked explicitly:
- `lf idteck reader`/`demod` shows the **card ID** (and whatever fields the client decodes), plus raw and checksum status. It's PSK, so include the demod retry help.
- Check commands.json for clone/sim. Recent Iceman has `lf idteck clone`/`sim` with raw/`--cn`; if they exist, wire an encoder (raw or card number per the help) + T5577 clone via detect/verify + sim. If not, mark the panel read-only with the reason.
- Batch CSV; Flipper `.rfid` `Idteck` key type mapping if Flipper supports it (check their doc), otherwise JSON/CSV and say so; tests against client results.

### R-45 · paquete(s): B

Nedap specifics for its featured LF panel (`lf nedap`, 125 kHz), since the user asked explicitly:
- `lf nedap reader` shows the **subtype, customer code, card ID** (and the long/short format, 64 vs 128-bit, as the client reports), plus raw and checksum/CRC status.
- Encoder: subtype (`--st`), customer code (`--cc`), ID (`--id`) and long format flag (`-l`) validated per commands.json, raw preview.
- Clone to T5577 (`lf nedap clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf nedap sim`); batch CSV; Flipper `.rfid` mapping only if Flipper supports Nedap (check their doc), otherwise JSON/CSV and say so; tests for both 64 and 128-bit formats against client results.

### R-46 · paquete(s): B

Guardall specifics, since the user asked explicitly. Guardall's 125 kHz credential is **G-Prox II**, handled by `lf gproxii` in Iceman, so make the Guardall panel the G-Prox II panel, titled "Guardall G-Prox II" so users find it by either name; search/Ctrl+K must match "Guardall".
- `lf gproxii reader` shows the **format (26/36-bit), facility code and card number**, the XOR key/obfuscation byte the client reports, plus raw and parity status.
- Encoder: format, FC, CN (and XOR key if the client's clone takes it: `--xor`), validated per commands.json, raw preview.
- Clone to T5577 (`lf gproxii clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf gproxii sim`); batch CSV; Flipper `.rfid` `GProxII` key type mapping (check their doc); tests for both formats against client results.
- If commands.json also has a separate guardall-specific command, include it in the same panel.

### R-47 · paquete(s): B

Destron specifics for its featured LF panel (`lf destron`, FDX-A / Destron Fearing animal tags, FSK 125 kHz), since the user asked explicitly:
- `lf destron reader` shows the **ID** (FDX-A style 10 hex / Destron number) the client decodes, plus raw and parity/checksum status. Cross-link to the FDX-B panel and explain the difference (FDX-A is the older pre-ISO animal chip format; FDX-B is ISO 11784/5).
- Clone/sim: check commands.json (`lf destron clone`/`sim` exist in recent Iceman with a UID/raw option). If present, wire an encoder plus T5577 clone via detect/verify plus sim. Otherwise mark it read-only with the reason. As in FDX-B, note that implanted glass chips can't be rewritten.
- Batch CSV (animal scanning use case, with an editable name/note column like FDX-B); Flipper mapping only if Flipper supports it (check their doc), otherwise JSON/CSV and say so; tests against client results.

### R-48 · paquete(s): B

ZX8211 specifics, since the user asked explicitly. `lf zx` (ZX8211, a Chinese 125 kHz ID chip) exists only in recent Iceman builds, so first check commands.json for this build:
- If present: `lf zx reader`/`demod` shows the card ID and any decoded fields, plus raw/checksum. Wire clone/sim only if those subcommands exist (T5577 via detect/verify), with an encoder for the ID and tests against client results.
- If absent in this build: don't invent commands. Show the panel as "No disponible en esta build" with the reason, and mention that the firmware update check will tell the user when a proxmarkbuilds build adds it. `lf search` may still identify it as a generic EM-like/unknown tag, so show what lf search reports.
- Batch CSV and JSON library. Flipper doesn't support ZX8211, so say so in the picker.

### R-49 · paquete(s): B

TI specifics for its featured LF panel (`lf ti`, Texas Instruments TIRIS / TI-RFID 134.2 kHz half-duplex, HDX), since the user asked explicitly:
- `lf ti reader`/`demod` (check commands.json) shows the tag type the client reports (read-only RO vs read/write R/W, multipage MPT if decoded), the **64-bit ID**, CRC status and raw.
- Antenna hint: 134.2 kHz like FDX-B, so show the `hw tune` 134 kHz voltage and recommend the better-tuned unit. HDX tags need the reader field to charge the tag then listen, and reads on the Easy can be weak, so give placement/retry help.
- Write: only if commands.json has `lf ti write` (R/W tags), behind destructive confirmation with read-back verification. No T5577 clone (T5577 can't emulate HDX) and probably no sim. Mark these unavailable with the reason if absent.
- Cross-link to the FDX-B panel (HDX animal tags vs FDX-B), batch CSV and JSON library. Flipper doesn't support TI HDX, so say so.
- Parser tests with real `lf ti` output. i18n, all themes. Hardware: read-only only.

### R-50 · paquete(s): B

Hitag µ (Hitag Micro) specifics inside the Hitag panel, since the user asked explicitly. Use `lf hitag htu` only if this build has it in commands.json; otherwise show "No disponible en esta build" plus the update-check hint.
- `lf hitag htu reader`/`info` shows the **48-bit UID**, the variant and memory size (Hitag µ, Advanced, Advanced+, Ultra), the configuration page decoded (password protection enabled for read/write, lock bits, data rate), and the manufacturer/IC info the client prints.
- Read/dump (`htu rdbl`/`dump`) with the password if protection is on (password field + key store), into the page viewer with locked pages marked.
- Writes (`htu wrbl`, restore) with destructive confirmation; password/config/lock changes with the red warning and typed IRREVERSIBLE confirmation for lock bits.
- Sim/sniff only if `htu sim`/`sniff` exist. Library `.bin`/`.json` per the client's htu dump format with round-trip tests. Flipper doesn't support Hitag µ, so say so.
- Parser tests with real htu output. Hardware: read-only reader/info only, if a tag is present.

### R-51 · paquete(s): B

Hitag S specifics inside the Hitag panel, since the user asked explicitly (`lf hitag hts` in this build, or the older `lf hitag` S options; check commands.json):
- `hts reader`/`info` shows the **32-bit UID**, memory size (Hitag S 32/256/2048), the config page decoded (memory type, authentication mode plain vs authenticated, TTF mode, data rate, LKP/LCON lock bits, password/key settings) and the manufacturer info.
- Read/dump (`hts rdbl`/`dump`) in plain mode or authenticated with an NrAr/challenge-response or a 48-bit key/password from the key store, per the client's options. Page viewer with roles (UID, config, password/key pages, user data) and locked pages marked.
- Writes (`hts wrbl`, restore) with destructive confirmation; config/key/lock changes with the red warning and typed IRREVERSIBLE confirmation for lock bits.
- Emulation: `hts sim` (with `eload`) for TTF/standard modes per the build, wired into Simular; it's also used for challenge collection if the client supports an attack flow for Hitag S. Only implement attack steps that exist in this build.
- Clone to T5577 in Hitag S emulation mode only if the client supports it; otherwise say so. Library `.bin`/`.json`/`.eml` per the client's hts dump formats with round-trip tests. Flipper doesn't store Hitag S, so say so.
- Parser tests with real hts output. Hardware: read-only reader/info/plain dump only, if a tag is present.

### R-52 · paquete(s): B

Hitag 1 specifics inside the Hitag panel, since the user asked explicitly. Iceman's Hitag 1 support is limited and spread across `lf hitag` options (check commands.json for `--ht1`-style flags or Hitag1-specific subcommands in this build):
- Read: UID (32-bit), and memory pages if the client can read them (plain or with key per its options), in the page viewer. If the build can only get the UID, say "solo UID" clearly.
- Write/sim/clone only if the client supports them for Hitag 1, with the usual confirmation and verification; otherwise mark them unavailable with the reason.
- Import Flipper `.rfid` Hitag1 entries (Flipper stores only the UID/data it reads, per their LfRfid doc) and export back. Batch CSV of UIDs.
- Parser tests with real output. Hardware: read-only only.

### R-53 · paquete(s): B

Pyramid specifics for its featured LF panel (`lf pyramid`, Farpointe Data / Pyramid FSK 125 kHz), since the user asked explicitly:
- `lf pyramid reader` shows the **format (26-bit and other lengths the client decodes), facility code and card number**, plus raw, checksum/CRC and parity status, and the Wiegand interpretation.
- Encoder: FC/CN validated per the client's help (`--fc --cn`) or raw, raw preview.
- Clone to T5577 (`lf pyramid clone`, `--q5`/`--em` if available) via detect/verify; sim (`lf pyramid sim`); brute only if present; batch CSV; Flipper `.rfid` `Pyramid` key type mapping (check their doc); tests against client results.

### R-54 · paquete(s): A, C

Detail for the **ISO14443-B** instance of the HF framework (`hf 14b`), since the user asked explicitly:
- **Identify**: `hf 14b reader`/`info` shows the card type the client detects (standard 14443-B with PUPI/ATQB decoded: application data, protocol info such as max frame size, bit rate, FWI; or ST SRx/ST25TB/SRI512/SRIX4K/SRT512 with the UID, chip code and manufacturer; or ASK CTS / Calypso-style cards where the client reports them).
- **ST SRx / ST25TB memory tags**: `hf 14b dump`/`rdbl` into a block viewer (4-byte blocks), with the system/OTP area, counter blocks (decremental counters 5/6 decoded as values) and the lock/OTP bits marked. Writes (`hf 14b wrbl`, restore) with destructive confirmation; OTP/lock/counter writes with typed IRREVERSIBLE confirmation, since counters can only decrease.
- **ISO14443-4 B (smart cards: ID cards, transit/Calypso, etc.)**: APDU console (`hf 14b apdu`) with the ISO7816 status-word decoder and a TLV viewer, plus helpers to SELECT by AID. Show honest limits: secure applications (e.g. eID/passports with BAC/PACE) need keys/MRZ, and only list what the client supports. If the build has passport/eMRTD (`hf emrtd`), link to it with its own privacy masking (document number, DOB, photo hidden by default and never saved without opt-in, same rules as EMV).
- **Raw**: `hf 14b raw` as an advanced tool with a CRC toggle.
- **Sim/sniff**: `hf 14b sim` (PUPI) if present, wired into Simular; `hf 14b sniff` → `trace list -t 14b`.
- **Library**: SRx dumps as `.bin`/`.json`/`.eml` (Iceman 14b dump format) with round-trip tests. Flipper doesn't support 14443-B memory dumps, so say so.
- Parser tests with real `hf 14b info`/`dump` output. i18n, all themes. Hardware: read-only info/reader/dump only, if a card is present.

### R-55 · paquete(s): A

MIFARE Ultralight C specifics inside the NTAG/Ultralight section, since the user asked explicitly:
- Detect UL-C in `hf mfu info` and show its layout: 48 pages; OTP page 3; lock bytes; 16-bit counter page 0x29; **AUTH0 (page 0x2A)** = first protected page; **AUTH1 (0x2B)** = write-only vs read+write protection; 3DES key pages 0x2C–0x2F, which are **write-only and never readable**, so show them as "no legible por diseño".
- **Authentication**: 3DES (2-key, 16 bytes):
  - try the factory default key automatically (`BREAKMEIFYOUCAN!`, i.e. `49454D4B41455242214E4143554F5946` as the client stores it; take the exact value and byte order from the client's default keys file/help) plus the user's UL-C key store;
  - support the client's `hf mfu cauth` / `-k` options and key-byte-order quirks;
  - show whether auth succeeded and which pages it unlocked.
- **Read/dump** with the key: page viewer with roles coloured (UID/BCC, lock, OTP, user, counter, AUTH0/AUTH1, key pages hidden).
- **Writes** (destructive confirmation):
  - set or change the 3DES key (`hf mfu setkey` or `wrbl` to 0x2C–0x2F per the build): red warning, show the new key, require "He guardado la clave", and offer a key generator;
  - set AUTH0/AUTH1 with an explanation of what becomes protected;
  - lock bits with typed IRREVERSIBLE confirmation.
- **Magic UL-C** cards: setuid/restore where the client supports them.
- **Emulation**: `hf mfu eload` + `hf mfu sim -t 13` (or the UL-C type number per commands.json), with the key included so readers can authenticate.
- **Library**: UL-C dumps store the key separately (key pages aren't in a read dump); Flipper `.nfc` (Mifare Ultralight C type, which Flipper supports) export/import; round-trip tests.
- Parser tests with real `hf mfu info` UL-C output. Hardware: read-only info/dump (default-key auth only), if a UL-C is present.

### R-56 · paquete(s): A

Detail for **NTAG 424 DNA (and 424 DNA TagTamper)** as its own HF panel (`hf ntag424`; check commands.json for the exact subcommands, e.g. `info`, `view`, `auth`, `read`, `write`, `getfs`, `changefs`, `changekey`, `sdm`), since the user asked explicitly:

- **Identify**: `hf ntag424 info` shows UID (or random ID if enabled), version/hardware info, originality signature check (`hf ntag424 view`/sig per build), and TagTamper status if it's a TT variant.
- **File settings**: `getfs` for the 3 standard files (CC 0xE103/file 01, NDEF 0xE104/file 02, proprietary 0xE105/file 03). Decode communication mode (plain/MAC/full), access rights (read/write/RW/change keys 0–4, 0xE = free, 0xF = never) and the **SDM/SUN configuration** (SDM enabled, UID mirror, read counter mirror, counter limit, encrypted PICC data, SDM MAC input/offset, encrypted file data) into a readable table.
- **NDEF/SUN**:
  - read the NDEF file (usually free) and decode it with the shared NDEF parser;
  - when the URL contains SUN parameters (`picc_data`/`enc`, `cmac`, `ctr`, `uid` per the config), highlight them;
  - **"Verificar SUN"**: if the user provides the SDM meta-read key and file-read/MAC keys (AES-128) from their key store, decrypt PICCData (UID + counter) and verify the CMAC locally in Rust (follow NXP AN12196; unit-test with its published test vectors). Show valid/invalid and the counter value. Without keys, show only that the URL is SUN-protected.
- **Authentication** (AES-128 EV2): `hf ntag424 auth` with key number 0–4 and a key from the NTAG424 key store. Try the factory default key (all zeros) automatically, flagged as "clave de fábrica: la etiqueta no está personalizada" if it works.
- **Read/write files** (`read`/`write` with comm mode per the file settings) in a hex viewer; writes with destructive confirmation.
- **Configure SUN wizard** (destructive confirmation): build the NDEF URL template with placeholders, compute the offsets automatically, write the NDEF file, and apply `changefs` with the SDM settings. Then do a test read and verify the SUN.
- **changekey**: red warning plus "He guardado la clave", key generator, key version. Changing key 0 (master) gets typed confirmation.
- **Honest limits**: AES-128 with no attack. Without keys only info, signature, free files and the SUN URL are visible. No emulation of a genuine 424 DNA, since its keys/CMAC can't be faked; UID-only `hf 14a sim` at most, clearly labelled.
- **Library**: info, file settings, NDEF content and key-store reference (keys excluded from exports unless opted in), JSON/HTML/TXT. Flipper import as UID/info-only if it has such files.
- Unit tests: getfs decoding, SDM offset computation, AN12196 SUN/CMAC vectors, parsers with real `hf ntag424 info` output. Hardware: read-only info/getfs/NDEF read only (and default-key auth test only), if a tag is present.

### R-57 · paquete(s): A

MIFARE Classic EV1 specifics inside the MIFARE Classic section, since the user asked explicitly:
- **Detection**: identify EV1 vs original Classic vs clones/magic from `hf mf info` (and the client's PRNG detection: EV1 has a hardened, non-weak PRNG; also the originality signature that EV1 exposes in sector 17/block 69 on 1K EV1, read with the client's signature command / `hf mf info`). Show "MIFARE Classic EV1 1K/4K", PRNG "endurecido", signature valid/invalid (genuine NXP vs clone).
- **Key recovery**: since the PRNG is hardened, the darkside/nested attacks don't work. The flow must use **hardnested** (`hf mf hardnested` or autopwn, which picks it), and **static nested** / static encrypted nonce attacks for cards with static nonces (e.g. some Fudan/"FM11RF08S" lookalikes; the client has `hf mf isen` and the FM11RF08S backdoor script/commands in recent builds, so check commands.json and luascripts/pyscripts). In the autopwn progress view, show which attack is running and why, with an ETA (hardnested can take minutes on a PC). Hardnested needs at least one known key, so explain that and offer the dictionary check first.
- **EV1 extras**: decode the signature sector (17 on 1K EV1), which isn't a normal data sector and is read-only, and show it separately. Note that the hidden sectors 16/17 on EV1 1K are visible to the client.
- **FM11RF08S / static-nonce clones**: if detected, show the result and offer the client's backdoor-key flow only if it exists in this build (e.g. `hf mf autopwn` handles it, or the `fm11rf08s` script), with a note that it uses a manufacturer backdoor key that applies to these clones.
- Everything else (dump, editor, export, restore, sim) is shared with MIFARE Classic. Parser tests with real `hf mf info` EV1 output. Hardware: read-only info only; autopwn only if a card is present, once.

### R-58 · paquete(s): A

MIFARE Classic 4K specifics inside the MIFARE Classic section, since the user asked explicitly. Make sure everything handles the 4K layout correctly, not just 1K:
- **Layout**: 40 sectors. Sectors 0–31 have 4 blocks (16 bytes each), sectors 32–39 have **16 blocks** each, for 256 blocks total. Sector trailers are at block 3 of small sectors and block 15 of large ones. Every block↔sector conversion (editor, dumps, access-bit decoding, exports) must use the right mapping; add unit tests for the boundary (blocks 127/128, sector 31/32) and the last trailer (block 255).
- **Size flags**: pass `--4k` to `hf mf autopwn`/`dump`/`restore`/`chk`/`fchk`/`eload`/`sim`/`cload` etc. (and `--2k`/`--mini` for those variants), auto-selected from the detected SAK/ATQA (SAK 0x18 = 4K, 0x08 = 1K, 0x09 = Mini, 0x19 = 2K, with the 7-byte UID variants), with a manual override.
- **Editor**: the sector grid must handle the 16-block sectors visually (collapsible sectors, virtualised scrolling so 256 blocks stay smooth), with the same role colours.
- **MAD v2** for 4K (`hf mf mad`, the MAD in sector 16 in addition to sector 0): decode both and show the AIDs with names.
- **Autopwn**: 4K takes longer (80 keys), so show per-sector progress across all 40 sectors.
- **Exports**: `.bin` (4096 bytes), `.eml` (256 lines), `.json`, Flipper `.nfc` (Mifare Classic type 4K, 256 blocks), MCT (40 sectors); round-trip tests with a 4K fixture. Magic 4K (gen1a 4K / gen4 4K) restore paths too.
- Simulation: `hf mf eload --4k` + `hf mf sim --4k`.
Hardware: read-only only.

### R-59 · paquete(s): A

MIFARE Mini (and 2K, for completeness) specifics inside the MIFARE Classic section, since the user asked explicitly:
- **Mini**: 5 sectors × 4 blocks = 20 blocks (320 bytes), SAK 0x09. **2K**: 32 sectors × 4 blocks = 128 blocks, SAK 0x19.
- Auto-select `--mini` / `--2k` for autopwn/dump/restore/chk/fchk/eload/sim/cload from SAK, with a manual override.
- Editor, access-bit decoding, MAD (Mini has no MAD v2), exports (`.bin` 320/2048 bytes, `.eml` 20/128 lines, `.json`, Flipper `.nfc` "Mifare Classic type: MINI" and 2K if Flipper supports them per their doc, otherwise say so; MCT with 5/32 sectors), and sim must all handle these sizes.
- Round-trip and block↔sector unit tests for Mini and 2K fixtures. Hardware: read-only only.

### R-60 · paquete(s): A

DESFire EV2 specifics inside the DESFire section, since the user asked explicitly. Use only what this build's `hf mfdes` supports, per commands.json:
- Detect EV2 from the version info (HW major 0x12) and show the EV2-specific settings the client can read:
  - **EV2 secure messaging** (`--schann ev2`), used automatically for EV2 apps when auth needs it;
  - **multiple key sets / key set rolling** per app (and active key set version);
  - **transaction MAC (TMAC) files** and their settings;
  - **delegated applications** (DAM) if the client shows them;
  - **ISO file IDs / ISO DF names** per app;
  - **proximity check** support;
  - the originality signature (ECC, `hf mfdes getsig` or info).
- Decode file settings for the EV2 additions: additional access rights, SDM (Secure Dynamic Messaging) on standard files where present, and TMAC file content (TMAC counter + value).
- Auth defaults per app as before, with EV2 channel selection. Key changes for key sets behind the "He guardado la clave" check.
- Same honest limits: AES/EV2 secure messaging with no attack; without keys, only public info and free files.
- Parser tests with real EV2 `hf mfdes info`/`getfilesettings` output. Hardware: read-only only.

### R-61 · paquete(s): A

DESFire EV3 specifics inside the DESFire section, since the user asked explicitly (only what this build's `hf mfdes` supports):
- Detect EV3 from the version info (HW major 0x33) and show the EV3 additions on top of EV2:
  - **SDM / SUN on standard data files** (Secure Dynamic Messaging, like NTAG 424: mirrored UID/counter/CMAC in a file read). Decode the SDM file settings and reuse the NTAG424 "Verificar SUN" logic (AN12196-style CMAC/decrypt) when the user provides the keys;
  - **transaction MAC with commit reader ID** (TMAC with reader ID binding);
  - **EV3 secure messaging** with the same `--schann ev2` channel (EV3 uses the EV2 protocol);
  - **originality signature**;
  - **cyclic/large file limits** and the EV3 card sizes (2/4/8 KB).
- Same auth/key-store/confirmation rules as EV1/EV2, and the same honest limits (AES, no attack; without keys only public info and free files).
- Parser tests with real EV3 output (or documented samples). Hardware: read-only only.

### R-62 · paquete(s): A

DESFire Light specifics inside the DESFire section, since the user asked explicitly (only what this build's `hf mfdes` supports; Iceman has DESFire Light handling via `--isoid` file access and the `lsfiles`/`getfilesettings` commands):
- Detect Light from the version info (HW type 0x08) and show its **fixed structure**: one application only (ISO DF name `D2760000850101`), with a fixed set of 6 files (standard data, value, cyclic record, TMAC, plus the NDEF-like files) at fixed file IDs/ISO IDs. Creating/deleting apps or files isn't possible on Light, so hide those actions.
- Decode each file's settings, including SDM on the standard file and the TMAC file, reusing the EV2/EV3 decoders and the SUN verification when keys are given.
- Auth: AES only, keys 0–4 of the single app, with the EV2 secure channel; default all-zero key tried automatically.
- Value file: decode value, limits and limited-credit settings; credit/debit/limited-credit operations behind destructive confirmation with a commit step.
- Same key-store/confirmation rules and honest limits.
- Parser tests with real/documented Light output. Hardware: read-only only.

### R-63 · paquete(s): A

MIFARE Plus EV2 specifics inside the MIFARE Plus section, since the user asked explicitly (only what this build's `hf mfp` supports):
- Detect Plus EV1 vs **EV2** from GetVersion and show it with the security level. EV2 additions to show when the client exposes them:
  - **SL1→SL3 mixed mode (SL1SL3Mix)**, where some sectors are Crypto1 and others AES: the sector view marks each sector's mode and routes Crypto1 sectors to the Classic tools and AES sectors to the AES tools;
  - **transaction MAC** and **commit reader ID**;
  - **Virtual Card Architecture / VC selection** info if present;
  - originality signature.
- In SL1 the EV2 Crypto1 sectors use a hardened PRNG: autopwn picks hardnested (as for Classic EV1), and the UI shows that.
- AES sectors: same `hf mfp chk`/dump/key store/confirmation/limits as before. The irreversible security-level switch keeps its typed confirmation.
- Parser tests with real/documented EV2 output. Hardware: read-only only.

### R-64 · paquete(s): A

MIFARE Plus EV1 specifics inside the MIFARE Plus section, since the user asked explicitly:
- Detect **Plus EV1** from GetVersion (distinct from Plus S/X/SE and EV2) and show it with the security level (SL0/SL1/SL3) and the originality signature.
- SL1 on EV1 uses a hardened Crypto1 PRNG, so autopwn picks hardnested (as for Classic EV1), and the UI explains why.
- EV1 in SL1 supports **SL3-style AES authentication on SL1** (AES auth while in SL1) and the SL1→SL3 switch. Show those AES keys/sectors as AES and keep the irreversible switch behind typed confirmation.
- Everything else (AES chk/dump/key store/limits) is shared. Parser tests with real/documented EV1 output. Hardware: read-only only.

### R-65 · paquete(s): A

MIFARE Plus S (and X/SE for completeness) specifics inside the MIFARE Plus section, since the user asked explicitly:
- Detect **Plus S** from GetVersion/ATS (and X, SE), and show the variant's capabilities in a small comparison: S = SL0/SL1/SL3 only (no SL2, no proximity check, no value blocks in SL3); X = adds SL2, proximity check and value blocks; SE = cost-reduced, SL1/SL3, 1K only.
- **SL1 on Plus S**: original (non-hardened) Crypto1 on early versions, so autopwn may use nested/darkside. Show which attack was chosen. If the PRNG test says hardened, use hardnested.
- **SL3**: AES chk/dump/key store/confirmation/limits as before. Hide value-block/proximity features that the S doesn't support.
- Irreversible SL switch with typed confirmation. Parser tests with real/documented S output. Hardware: read-only only.

### R-66 · paquete(s): A

MIFARE Plus X specifics, since the user asked explicitly (only what this build's `hf mfp` supports):
- **SL2**: Crypto1 data access plus an AES authentication step first. Show SL2 cards correctly. If the client can't operate in SL2, say "SL2: solo información en esta build" rather than failing.
- **SL3 value blocks**: decode value blocks (value, inverted value, address byte) in the sector viewer. Increment/decrement/transfer/restore operations only if the client exposes them, behind destructive confirmation.
- **Proximity check** support shown in the info card (anti-relay feature), as info only.
- Same AES/key/confirmation/limits rules. Hardware: read-only only.

### R-67 · paquete(s): A

ICODE SLIX2 specifics inside the ISO15693 section, since the user asked explicitly (only what this build's `hf 15` supports):
- Detect **SLIX2** from the UID/IC reference (NXP, type byte) and GET_NXP_SYSTEM_INFO if the client exposes it, and show it distinctly from SLIX/SLIX-S/SLIX-L, with its memory (80 blocks × 4 bytes = 2528 bits user memory) and features.
- SLIX2-specific features to show/handle:
  - **originality signature** (READ_SIGNATURE, ECC) verification;
  - **16-bit counter** (block 79 counter with increment-only and optional password-protected counter);
  - **password protection** of the memory with protection pointer (protected page split: low/high areas, read/write protection per area, via PROTECT_PAGE);
  - the 32-bit passwords (read, write, privacy, destroy, EAS/AFI);
  - **privacy mode**, **destroy**, **EAS/AFI protection**;
  - **persistent quiet**.
- Writes: protection pointer/page protection, password changes, counter config. Lock and destroy need typed IRREVERSIBLE confirmation; password changes need the red warning plus "He guardado la contraseña".
- Flipper `.nfc` SLIX2 export/import (Flipper supports SLIX2 in Version 4 files; follow their doc), round-trip tests.
- Parser tests with real/documented SLIX2 output. Hardware: read-only only.

### R-68 · paquete(s): A

ICODE DNA specifics inside the ISO15693 section, since the user asked explicitly (only what this build's `hf 15` supports):
- Detect **ICODE DNA** (NXP, from UID/IC reference and system info) and show it with its memory and features.
- ICODE DNA uses **AES-128 mutual authentication** (ISO 29167-10) with up to 4 keys and key privileges, plus:
  - originality signature;
  - 16-bit counter;
  - memory protection by area (page protection with AES key privileges);
  - privacy mode;
  - destroy;
  - EAS/AFI;
  - **TAM (Tag Authentication Message)** for anti-counterfeiting.
- If the client supports ICODE DNA AES auth (check commands.json for `hf 15` AES/`--key` options or a dedicated command), wire auth with an ICODE DNA key store (default all-zero key tried) and read the protected areas. If not supported, show the info and public blocks with an honest "AES requerida: no soportado por esta build" note for the protected parts.
- TAM verification: if the client offers it, show the result. Otherwise implement local verification only if the user provides the key and it's documented (NXP AN for ICODE DNA TAM1). Don't guess.
- Writes and key changes: the usual destructive confirmation, red warning plus "He guardado la clave", and typed IRREVERSIBLE confirmation for lock/destroy.
- Library export JSON/`.bin`; Flipper import as ISO15693 info/blocks only if Flipper supports DNA (probably not, so say so).
- Parser tests with real/documented output. Hardware: read-only only.

### R-69 · paquete(s): A

ICODE SLIX family specifics inside the ISO15693 section, since the user asked explicitly. Distinguish and show capabilities per variant (from UID/IC reference and system info):
- **SLIX** (SL2S2002): 28 blocks × 4 bytes (896 bits). EAS and AFI with password protection, privacy mode with password (common default 0x0F0F0F0F tried from the dictionary), no destroy.
- **SLIX-S** (SL2S2102): 40 blocks; read/write password protection of memory, privacy, destroy, EAS/AFI passwords.
- **SLIX-L** (SL2S5002): 8 blocks; privacy and destroy with passwords, EAS.
Hide actions a variant doesn't support. Keep the existing rules: privacy disable from the dictionary only, typed IRREVERSIBLE confirmation for lock/destroy, red warning plus "He guardado la contraseña" for password changes. Flipper `.nfc` SLIX/SLIX-S/SLIX-L export/import per their v4 spec, with round-trip tests. Parser tests per variant. Hardware: read-only only.

### R-70 · paquete(s): A

Topaz / Jewel (NFC Forum Type 1 Tag, Innovision/Broadcom) specifics as its HF panel (`hf topaz`; check commands.json for `reader`, `info`, `dump`, `rdbl`, `wrbl`, `view`, `sniff`, `raw`):
- **Identify**: `hf topaz reader`/`info` shows UID (7 bytes), HR0/HR1 header ROM bytes decoded to the model (**Topaz 512 / Jewel 96 / Topaz 96**), and memory size (static memory 120 bytes vs dynamic memory 512 bytes).
- **Read/dump**: a block viewer (8-byte blocks) with roles: UID, reserved, data, lock bytes (static and dynamic lock control TLVs), OTP area, CC (capability container at block 1: NDEF magic E1, version, size, access). Decode lock bits per block.
- **NDEF**: parse the Type 1 TLVs (Lock Control, Memory Control, NDEF Message, Terminator) and decode the NDEF with the shared parser.
- **Writes** (`hf topaz wrbl`, with erase or no-erase write mode per the client's options), behind destructive confirmation. Lock bytes/OTP get typed IRREVERSIBLE confirmation. Include the NDEF writer for Type 1 if the client supports it, with a capacity meter for 96 vs 512.
- **Sniff + trace**: `hf topaz sniff` → `trace list -t topaz` if present. No sim in the client, so mark it unavailable.
- **Library**: `.bin`/`.json` per the client's topaz dump format, round-trip tests. Flipper doesn't support Type 1, so say so.
- Parser tests with real/documented output. Hardware: read-only only.

### R-71 · paquete(s): A

ST25TA (STMicroelectronics NFC Forum Type 4 tag, ISO14443-A) specifics as its HF panel (`hf st25ta`; check commands.json for `info`, `ndefread`, `protect`, `pwd`, `sim`, `list`):
- **Identify**: `hf st25ta info` shows UID, model (ST25TA02K/16K/64K, -P/-D variants with GPO/counter), memory size, the **CC file** (version, MLe/MLc, NDEF file ID, max size, read/write access), and the **System file** (UID, memory size, product code, I2C/GPO config, event counter if present, read/write lock status).
- **NDEF**: `hf st25ta ndefread` (with the read password if protected), decoded with the shared NDEF parser.
- **Protection**: show whether NDEF read/write is password-protected (128-bit passwords) or permanently locked. `hf st25ta protect` (enable/disable read/write protection) and `pwd` (change password) behind destructive confirmation; password change with the red warning plus "He guardado la contraseña"; permanent lock with typed IRREVERSIBLE confirmation.
- **NDEF writer** for Type 4 if the client supports writing to ST25TA (or via `hf 14a apdu` UPDATE BINARY with the correct select sequence; only if documented), with a capacity meter.
- **Sim**: `hf st25ta sim` (with an NDEF from the library) if present, wired into Simular.
- **Library**: CC/System/NDEF in JSON plus `.ndef`. Flipper import/export only if Flipper supports ST25TA (check doc), otherwise say so.
- Parser tests with real/documented output. Hardware: read-only only.

### R-72 · paquete(s): A

CIPURSE (OSPT Alliance open transit standard, ISO14443-4, AES-128) specifics as its HF panel (`hf cipurse`; check commands.json for `info`, `select`, `auth`, `read`, `write`, `aread`, `awrite`, `formatall`, `create`, `delete`, `updkey`, `updakey`, `default`, `test`):
- **Identify**: `hf cipurse info` shows UID/ATS, the CIPURSE version/profile (S/L/T), the PxSE/applications found with AIDs and names where known (e.g. transit operators), and the MF/ADF/EF structure the client lists.
- **Files explorer**: tree of ADFs → EFs with file IDs/SFIDs, file types (binary, linear/cyclic record, value) and **security attributes** (`aread`: access rules per key/operation) decoded in plain terms.
- **Authentication**: AES-128, key ID 1–n. Use the client's `default` settings (key ID/key/AID/FID defaults), try the public **CIPURSE test/default key** (`73737373...` as the client defines it; take the exact value from the client's help/source) automatically, plus a CIPURSE key store. Show which files become readable after auth.
- **Read** EF contents (`hf cipurse read` plain or with secure messaging per the client's channel options) into a hex/TLV viewer.
- **Writes** (`write`/`awrite`/`create`/`delete`/`updkey`/`updakey`) behind destructive confirmation; key updates with the red warning plus "He guardado la clave". `formatall` gets typed IRREVERSIBLE confirmation.
- **Honest limits**: AES-128 secure messaging with no attack; without keys only public info and free files.
- Library JSON/HTML/TXT (keys excluded unless opted in). No Flipper format, so say so. No sim on the Easy; say so.
- Parser tests with real/documented `hf cipurse info` output. Hardware: read-only only (info, plus a default-key auth test only).

### R-73 · paquete(s): A

Fudan (Shanghai Fudan Microelectronics) specifics, since the user asked explicitly. Fudan makes several chips that show up in different places, so cover all of them:
- **`hf fudan` panel** (check commands.json: `reader`, `dump`, `rdbl`, `wrbl`, `view`): the FM11RF005SH / FM11RF005M style 14443-A memory tags. Reader shows UID and type; dump into a block viewer; writes behind destructive confirmation; library `.bin`/`.json` round trip.
- **Fudan MIFARE Classic compatibles** (FM11RF08, FM11RF08S, FM1208…): detected in the MIFARE Classic section via `hf mf info` and the PRNG/static-nonce checks. Link from the Fudan panel. The **FM11RF08S backdoor** flow (already specified in the Classic EV1 message) applies here: show it as the recommended path when an FM11RF08S is detected, only if the build supports it.
- **FM1208 / FM1216 CPU cards** (Fudan's 14443-4 "CPU cards" used in China for access/transit): identify via `hf 14a info` (ATS historical bytes) and handle with the 14a APDU console, with the ISO7816 SW decoder. Read-only info; no invented proprietary commands.
- **Fudan ISO15693** chips (FM13HF02 etc.): just make sure the manufacturer lookup in the ISO15693 panel names Fudan correctly.
- In the HF auto-detect, when the manufacturer/ATS says Fudan, route to the right one of these panels.
- Parser tests with real/documented output. Hardware: read-only only.

### R-74 · paquete(s): A

Thinfilm (Kovio/Thinfilm NFC Barcode, read-only printed NFC tags) specifics as its HF panel (`hf thinfilm`; check commands.json for `info`, `list`, `sim`):
- **Identify/read**: `hf thinfilm info` shows the **NFC Barcode** content: manufacturer ID, data format byte, payload (decoded per the NFC Barcode spec: URL with the URI prefix table, EPC, plain data) and CRC status. Also accept `nfc barcode` decoding if present.
- These tags are **read-only by design** (printed electronics) and broadcast their data without commands (tag-talks-first), so explain that in the panel. No write actions.
- **Sim**: `hf thinfilm sim` with a payload (e.g. compose a URL into the NFC Barcode format with the correct CRC), wired into Simular, useful for testing readers.
- **Sniff/trace**: `hf thinfilm list` / `trace list -t thinfilm`.
- Library JSON + CSV of payloads. Flipper doesn't support it, so say so.
- Unit tests for the NFC Barcode payload/URI/CRC encode/decode, plus parsers with real/documented output. Hardware: read-only only; a brief sim from the GUI is fine.

### R-75 · paquete(s): A

Texkom specifics as its HF panel (`hf texkom`; check commands.json for `reader`, `sim`), since the user asked explicitly:
- Texkom are proprietary 13.56 MHz keys used mainly in Russian/CIS intercom (domofon) systems (TK13 / TK15 variants).
- **Read**: `hf texkom reader` (with its options such as `-@` continuous or raw/`--raw` output if listed) shows the variant (TK13/TK15), the **ID/card number**, the CRC status and raw data.
- **Sim**: `hf texkom sim` (TK13/TK15 with the ID, per the client's options), wired into Simular, e.g. to test an intercom reader you own.
- No write/clone commands exist for them in the client, so say read/sim only. Mention that Texkom-compatible writable blanks exist but the Proxmark client can't write them.
- Batch CSV and JSON library. Flipper doesn't support Texkom, so say so.
- Parser tests with real/documented `hf texkom reader` output. Hardware: read-only only; a brief sim is fine.

### R-76 · paquete(s): A

LTO specifics as its HF panel (`hf lto`; check commands.json for `info`, `dump`, `rdbl`, `wrbl`, `restore`, `list`), since the user asked explicitly:
- **LTO-CM** is the 13.56 MHz Cartridge Memory chip inside LTO data tape cartridges (4 KB on LTO-1…LTO-5 style, 8 KB on later generations, per the client's support).
- **Identify**: `hf lto info` shows the CM serial/UID and type/size.
- **Dump**: `hf lto dump` into a block viewer (32-byte blocks). Decode the publicly documented **LTO-CM pages** where possible: manufacturer info page (cartridge manufacturer, serial number, manufacture date, tape length, media type/generation LTO-1…LTO-9), the cartridge status/usage info (load count, data written/read totals, last used drive serial) and the tape alert flags, as best-effort with clear "interpretación aproximada" labels. Show raw for anything not decoded.
- **Writes** (`wrbl`/`restore`) behind destructive confirmation with an extra warning: corrupting the CM can make the cartridge unreadable in a tape drive, so back up (dump) first and require "He hecho copia" before any write.
- **Sniff/trace** if present. No sim.
- Library `.bin`/`.json` per the client's lto dump format with round-trip tests. Flipper doesn't support LTO, so say so.
- Parser tests with real/documented output. Hardware: read-only only.

### R-77 · paquete(s): C

Calypso (European transit standard: Paris Navigo, Lisboa Viva, Brussels MOBIB, Grenoble, many Spanish/Portuguese/Belgian/Italian networks, etc.) specifics as its HF panel, since the user asked explicitly. Calypso is ISO14443-B (old cards: Innovatron B-prime) carrying ISO7816 applications, so:
- **Detection/transport**: check commands.json for a dedicated calypso command. If there isn't one, use `hf 14b` (or `hf 14a` for dual-interface cards) plus APDUs. Innovatron/B-prime (`hf 14b` with the client's CTS/B-prime option, if present) for old cards. If the build can't talk B-prime, say so for those cards.
- **Read (public data, no keys)**:
  - SELECT the Calypso application (AID `1TIC.ICA` = `315449432E494341`, and the per-network AIDs the client or public docs list);
  - read the ICC/ID file (serial, card type, manufacturer) and the environment, contracts, counters, event log (last trips) and special events files by SFI with READ RECORD.
  On most Calypso cards these are readable without authentication; the protected ones (Secure Session with SAM keys) aren't.
- **Decode**: implement the publicly documented **Intercode** (EN 1545 / Intercode II) structures for environment (network ID → country/operator names from a bundled table, application issuer, validity end date), contracts (tariff code, validity dates, sale date) and events (date/time, location/station ID raw, transport type, result), as best-effort with an "interpretación aproximada" label and raw bits always available. Show station IDs raw; no bundled station database.
- **Privacy**: travel history is personal data. Show it, but treat the event log like EMV-lite: masked in batch/CSV (no CSV), stored in the library only if the user saves explicitly, and the holder name/birth date (if present in the holder file) masked by default with a "Mostrar" toggle.
- **Honest limits**: writes/top-ups/validation require the operator's SAM keys (Secure Session), so they're impossible with the Easy and offered nowhere. Read-only panel. No sim (can't fake a Calypso card without keys).
- Library JSON/HTML report (masked). No Flipper format, so say so.
- Parser tests with documented/sample Calypso records (synthetic data only, no real person's trips in fixtures). Hardware: read-only only.

### R-78 · paquete(s): C

Oyster (Transport for London) recognition, since the user asked explicitly. Oyster isn't Calypso:
- **Current Oyster cards are MIFARE DESFire EV1.** Recognise them in the DESFire panel by their application AID(s) (add Oyster/TfL to the known-AID table if it's in the client's `aid_desfire.json` or other public sources; don't invent AIDs) and label the card "Oyster (TfL)". The data is behind TfL's AES/3DES keys, so show the DESFire limits panel: only public info (UID, version, signature, app list if listing is free) is readable, with no balance and no journeys. Say so plainly.
- **Old Oyster cards (before ~2010) were MIFARE Classic 1K.** Detected as Classic. The keys can be recovered with autopwn like any Classic, but the data layout is proprietary and undocumented. Show the dump in the editor without any invented balance/journey decoding, and label it "Oyster antigua (MIFARE Classic): formato de datos no documentado".
- Mention that Oyster balance/journey history is only available officially from the TfL account, not from the card with the Easy.
- No writes/sim offered beyond what the generic DESFire/Classic panels allow (with their confirmations).

### R-79 · paquete(s): C

Clipper (San Francisco Bay Area transit) support, since the user asked explicitly:
- Clipper is **MIFARE DESFire** with a Clipper application (AID `0x9011F2`). Unlike Oyster, several of its files are **free-read**. Open-source readers (Metrodroid/FareBot and the Flipper Zero firmware's `clipper` NFC parser plugin) decode the card serial, **balance** and **trip history** without keys.
- Implement the Clipper decoder in the DESFire panel by **reading and following those public implementations' documented layouts**: the Flipper firmware `applications/main/nfc/plugins/supported_cards/clipper.c` and Metrodroid's Clipper transit module. Fetch and read the sources, cite them in code comments and the README credits (mind the licences: Flipper firmware is GPL-3.0, Metrodroid is GPL-3.0, both compatible with our GPL-3.0). Don't guess offsets.
- Show: card serial number, balance (USD), card type/expiry if present, last trips (date/time, agency/operator name mapped from the agency IDs those sources document, fare, transaction type), labelled with the source of the decoding.
- Privacy: trips are personal data, so same rules as Calypso (no CSV; library save only on explicit request).
- Read-only: no writes, top-ups or sim (Clipper's writable files are key-protected).
- Unit tests with synthetic fixtures built from the documented layout (no real person's card data). Hardware: read-only only.
- Generalise: also check which other transit cards those open-source projects decode from free-read data (e.g. ORCA, Opal, Myki, HSL, Suica-family via FeliCa, etc.) and list them in the final report as candidates. Don't implement them unless the user asks.

### R-80 · paquete(s): C

ORCA (Seattle / Puget Sound transit) support, since the user asked explicitly. Same approach as Clipper:
- ORCA is **MIFARE DESFire** with free-read files that open-source readers decode without keys (card serial, balance/e-purse, recent trips with agency/mode/fare). Implement the decoder by **reading and following Metrodroid's ORCA transit module** (and FareBot's, and the Flipper firmware if it has an ORCA parser). Cite them in code comments and the README credits (GPL-3.0 compatible). Don't guess AIDs, file numbers or offsets.
- Note that newer "next-gen ORCA" cards (2022+) may use a different structure. Decode only what the public sources support for each generation, and label the rest "no documentado".
- Show serial, balance (USD), passes if present, and recent trips (date/time, agency name from the documented ID table, mode bus/rail/ferry, fare, tap type).
- Privacy rules as Clipper (no CSV, save only on request). Read-only, no sim.
- Unit tests with synthetic fixtures built from the documented layout. Hardware: read-only only.

### R-81 · paquete(s): C

Opal (Sydney / New South Wales transit) support, since the user asked explicitly. Same approach as Clipper/ORCA:
- Opal is **MIFARE DESFire** with a free-read file that open-source readers decode without keys: card serial, **balance**, and the **last transaction** (time, mode, tap on/off, journey counters / weekly trip count). Opal exposes far less history than Clipper.
- Implement it by **reading and following the Flipper firmware's `opal.c` NFC parser plugin** and **Metrodroid's Opal module** (cite them in code comments and README credits, GPL-3.0 compatible). Don't guess the AID, file or bit layout.
- Show serial (formatted as printed on the card), balance (AUD), last tap (date/time in Sydney time, mode train/bus/ferry/light rail, tap on/off), weekly journey count, and the card's status flags as documented.
- Privacy as Clipper (no CSV, save only on request). Read-only, no sim.
- Unit tests with synthetic fixtures built from the documented layout. Hardware: read-only only.

### R-82 · paquete(s): B

Reinforcing a requirement from the user: the Proxmark port must be detected **fully automatically**. The user should never type a COM port.
- Detect by USB VID/PID (9AC4:4B8F Iceman, 2D2D:504D old firmware, plus the bootloader IDs), not by port name, on Windows (COMx) and Linux (/dev/ttyACM*, also /dev/serial/by-id). Auto-connect on startup and on hot-plug (poll or OS device notifications), and reconnect transparently if the port number changes (e.g. COM5 → COM6 after flashing, or a different USB socket).
- Show the detected port and device in the status bar ("Proxmark3 conectada en COM6") as info only.
- If more than one Proxmark is connected, show a picker with friendly names: USB serial if present, otherwise port + chip revision from `hw version` (Rev A/Rev B), and remember the last choice. With one device, connect without asking.
- If nothing is found: an empty state with "Conecta la Proxmark por USB…" that updates by itself, plus troubleshooting hints (cable/driver on Windows, dialout/udev/ModemManager on Linux via the setup wizard).
- A manual port override in settings for edge cases, off by default.
- Unit tests for the VID/PID matcher, the multi-device selection and port-change reconnection (mocked enumerator).

### R-83 · paquete(s): todos (regla de disco)

User request: keep disk usage under control while you work and clean up anything you generate that's no longer needed (C: has ~124 GB free; target\ is already 2.7 GB).
- Use ONE target dir for Windows builds, the project's `target\`. Don't create extra target dirs (no per-experiment CARGO_TARGET_DIR copies). If you build both debug and release, delete `target\debug` once you've moved to release-only verification, or run `cargo clean -p` for stale crates when switching big dependency versions.
- Delete each temporary artifact as soon as it's served its purpose:
  - downloaded `.7z` archives after extraction;
  - extracted test builds you no longer use;
  - the RRG source clone and its compile output used to test the Linux client compile path (inside WSL, after the real compile test);
  - the WSL `target/`;
  - e2e screenshots after you've reviewed them (keep only the final set chosen for the README, in `docs/screenshots/`, compressed PNG/WebP);
  - captured client logs, temp dumps and fixtures not committed to the repo;
  - stray `proxmark3.exe` session logs created under the client dir by your tests (`client\.proxmark3\logs\*`).
- In WSL, also clear apt's package cache (`sudo apt-get clean`) after installing the build deps, and don't leave rustup toolchains you installed only for a one-off check.
- Never delete anything you didn't create (the user's existing files, the `rrg_other` client folder, the cargo registry cache shared with other projects). List what you're about to delete before deleting, never bulk-prune.
- In the final report, include a "Limpieza" section: what was deleted and the final sizes of `pm3gui\` (with `target\` removed as per the original done criteria), `dist\` and anything left in WSL.

### R-84 · paquete(s): C

Myki (Melbourne / Victoria transit) support, since the user asked explicitly. Same approach as Clipper/ORCA/Opal, but with less data:
- Myki is **MIFARE DESFire**. The public open-source decoders (Flipper firmware `myki.c` NFC parser plugin, Metrodroid's Myki module) only read the **card number** (the 16-digit number printed on the card, with its check digit) from a free-read file. Balance and trips are key-protected/encrypted and not decoded by those projects.
- Implement exactly that, following those sources (cite them, GPL-3.0 compatible; no guessed AIDs/offsets): show the formatted Myki card number with check-digit validation, and a clear note "Saldo y viajes cifrados: no legibles sin las claves del operador".
- Read-only, no sim. Unit tests with a synthetic fixture and check-digit tests. Hardware: read-only only.

### R-85 · paquete(s): C

HSL (Helsinki Region Transport travel card) support, since the user asked explicitly. Same approach as Clipper/ORCA/Opal:
- HSL cards are **MIFARE DESFire** with free-read files. **Metrodroid's HSL module** decodes them without keys (card serial, value/balance, season/period pass with zone and validity, last trips/validations); FareBot has an older HSL decoder too. Implement it by reading and following those sources (cite them, GPL-3.0 compatible). Don't guess AIDs, files or bit layouts.
- Handle the **HSL card generations** the sources distinguish (the older "v1" layout and the newer "v2"/2014+ layout, plus Waltti cards for other Finnish cities if Metrodroid shares the decoder). Decode only what's documented per generation and label the rest "no documentado".
- Show serial, balance (EUR), season pass (zones such as AB/BC/ABC/ABCD, start/end dates), and last validations (date/time in Helsinki time, vehicle/mode if present, zone).
- Privacy as Clipper (no CSV, save only on request). Read-only, no sim.
- Unit tests with synthetic fixtures built from the documented layout. Hardware: read-only only.

### R-86 · paquete(s): C

Suica improvements in the FeliCa section, since the user asked explicitly:
- Name the card family when identifiable: **Suica, PASMO, ICOCA, TOICA, manaca, Kitaca, SUGOCA, nimoca, Hayakaken, PiTaPa** (interoperable "10 transit IC cards", system code 0x0003). Use what's documented in Metrodroid's Suica module / the Flipper FeliCa parser (cite them). If the issuer can't be distinguished from the card data, say "tarjeta IC de transporte japonesa (compatible Suica)".
- **Balance**: from the latest history record (service 0x090F), shown in JPY, and from the balance/attribute service if free-read per those sources.
- **History**: up to 20 records with date, terminal type (gate, bus, vending machine, shop/POS…), process type (fare, charge/top-up, purchase, bus fare…), entry/exit station codes, balance after. Decode the codes per the documented tables.
- **Station names**: Metrodroid ships a Suica station database built from public data. If its licence allows redistribution (check it), bundle it as an optional data file and show station names (Japanese + romaji). Otherwise show the raw line/station codes, as already specified. Same for bus operator codes.
- Privacy as other transit cards (no CSV, save only on request). Read-only, no sim.
- Unit tests with synthetic history records. Hardware: read-only only.

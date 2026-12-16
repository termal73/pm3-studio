# PM3 Studio

Interfaz gráfica nativa (Rust + egui) para **Proxmark3 Easy** con firmware Iceman/RRG (`PM3GENERIC`). Funciona en Windows y Linux con el mismo código. Interfaz en español e inglés.

English version: [README.en.md](README.en.md).

## Capturas

![Dispositivo, tema oscuro](docs/screenshots/dispositivo-oscuro.png)
![Dispositivo, tema claro](docs/screenshots/dispositivo-claro.png)
![Dispositivo, tema Cyberpunk](docs/screenshots/dispositivo-cyberpunk.png)
![LF 125 kHz](docs/screenshots/lf.png)
![Panel LF de HID Prox](docs/screenshots/lf-hid.png)
![HF 13,56 MHz](docs/screenshots/hf.png)
![Editor de MIFARE Classic, tema Cyberpunk](docs/screenshots/editor-mifare.png)
![Tarjeta de transporte (Calypso)](docs/screenshots/transporte.png)
![Volcados](docs/screenshots/volcados.png)
![Traza](docs/screenshots/traza.png)
![Consola](docs/screenshots/consola.png)
![Firmware, tema claro](docs/screenshots/firmware.png)
![Ajustes](docs/screenshots/ajustes.png)
![Paleta Ctrl+K](docs/screenshots/paleta.png)
![MIFARE Classic editor (English)](docs/screenshots/mifare-editor-en.png)

## Qué hace

| Sección | Contenido |
|---|---|
| Dispositivo | Detección automática del puerto por VID/PID USB (`9AC4:4B8F` Iceman, `2D2D:504D` firmware antiguo, `502D:502D`), reconexión al enchufar/desenchufar o si cambia el puerto (COM5 → COM6 tras flashear). Tarjeta de versiones (`hw version`: cliente, bootrom, OS, chip, uso de flash) y de antena (`hw tune`: voltios LF 125/134 kHz y HF, frecuencia óptima y veredicto: ≥30 V buena, 20–30 V aceptable, <20 V floja; óptima lejos de 125 kHz = desintonizada). El aviso "PM3GENERIC firmware on a RDV4" se muestra como nota informativa. En Linux, panel "Solucionar" (grupo dialout/uucp, regla udev, ModemManager, puerto ocupado) con la orden exacta. |
| LF 125 kHz | `lf search` con resultado interpretado. Un panel por cada protocolo LF del cliente (generado desde `commands.json`): leer, clonar, simular y fuerza bruta cuando la orden existe, con formularios tipados. Paneles fijados: HID, EM410x, Indala, AWID, FDX-B y T55xx (detect, dump con roles de bloque, wipe). Toda escritura pide confirmación. |
| HF 13,56 MHz | `hf search` (UID, ATQA, SAK, PRNG, tarjeta mágica). Un panel por familia HF del cliente con lecturas, simulación y avisos de límites honestos (DESFire, MIFARE Plus, iClass/SEOS, EMV, FeliCa, LEGIC). **MIFARE Classic** completo: `hf mf autopwn` con progreso en vivo por clave y cancelación, editor de sectores/bloques en hex con colores (UID, claves A/B, bits de acceso, bloques modificados o desconocidos), condiciones de acceso decodificadas, bloques de valor, abrir/guardar `.bin/.eml/.json/.nfc/.mct`, escritura a tarjeta normal (`hf mf restore`), mágica gen1a (`hf mf cload`, detectada con `hf mf cgetblk`) o gen2 (`restore --force` con confirmación escrita, o `csetblk` del bloque editado). Mini/1K/2K/4K. |
| Volcados | Biblioteca en `%LOCALAPPDATA%\pm3-studio\dumps` (Linux: `~/.local/share/pm3-studio/dumps`): búsqueda, etiquetas, borrar, abrir en el editor, emular (`eload` + `sim`). Exportación individual o por lotes a binario, EML, JSON Iceman, Flipper `.nfc`, MCT, diccionario de claves, claves binarias, informe TXT y HTML. Importación con detección automática por contenido (también arrastrando ficheros o carpetas a la ventana). |
| Simular | Todas las órdenes `lf … sim`, `hf … sim`, `brute` del cliente con formulario, panel en vivo con cronómetro, botón Detener, detección de parada por el botón del dispositivo y claves recuperadas (mfkey) guardables en un diccionario propio. |
| Órdenes | Explorador de las 896 órdenes de `commands.json` del build: árbol por categoría, búsqueda, favoritas y recientes, formulario tipado por opción (casillas, listas, hex con longitud, números, ficheros), vista previa de la línea, ejemplos con "Rellenar con este ejemplo", ejecución con confirmación si escribe, "Llevar a la consola". Paleta global con **Ctrl K**. Scripts Lua/cmd del cliente con su cabecera interpretada (Python no está disponible en el build de Windows y se indica). |
| Consola | Órdenes libres con salida ANSI mapeada a los colores del tema, historial (flechas) persistente y autocompletado con Tab. |
| Firmware | Build instalado frente al último de proxmarkbuilds.org (comprobación automática cada 6 h, aviso en la barra lateral, "Ver cambios" en GitHub, recordar luego/omitir). Descarga del `.7z` en Rust puro (`sevenz-rust2`), extracción en `builds\<nombre>`, cambio de cliente y **asistente de flasheo** en dos pasos (bootrom → espera del puerto con re-detección por VID/PID y guía "desconecta, mantén el botón, conecta" → fullimage → verificación con `hw version`), rechazo de placas de 256 KB, registro en vivo y modo simulación. |
| Ajustes | Cliente (autodetección o ruta manual), modo de conexión, modo simulación (nunca escribe), tema, idioma, efectos Cyberpunk, carpeta de datos. |
| Instalación (Linux) | Asistente de 6 pasos: sistema, dependencias (pkexec), código RRG del commit del build, compilación, permisos USB (udev + grupo), prueba del dispositivo. También por línea de órdenes: `pm3-studio --linux-setup [--mock] [--steps source,build] [--sha <commit>] [--firmware]`. |

Temas: Claro, Oscuro, Cyberpunk (esquinas cortadas, resplandor opcional, líneas de barrido opcionales) y Sistema (sigue al sistema en vivo). Respeta "reducir animaciones" del sistema. Barra de título propia con botones al estilo Windows 11 (cerrar en rojo al pasar), arrastre, doble clic para maximizar y bordes redimensionables.

## Ejecutar

Windows: `dist\pm3-studio.exe`. No necesita instalación. Por defecto usa el cliente de `C:\Users\<usuario>\Tools\proxmark3\rrg_other\client\proxmark3.exe` si existe, el último build descargado, o el que elijas en Ajustes. La aplicación prepara el entorno que el cliente necesita (`HOME`, `QT_PLUGIN_PATH`, `PATH` con `libs`, `MSYSTEM=MINGW64`) para que no salga el error de Qt.

Linux (x86_64, glibc ≥ 2.35, por ejemplo Ubuntu 22.04): `dist/pm3-studio-linux-x86_64` (X11 o Wayland; los diálogos de fichero usan GTK 3). Si no hay cliente instalado, abre el asistente de instalación. `--mock` simula solo los pasos con privilegios (dependencias, permisos, dispositivo); código y compilación son reales salvo con `--sha mock…`. Compilar en Linux necesita `build-essential pkg-config libgtk-3-dev libxkbcommon-dev`.

Compilar: `cargo build --release` (Rust 1.88 o posterior, edición 2024).

## Dónde se guardan las cosas

| Qué | Windows | Linux |
|---|---|---|
| Ajustes | `%LOCALAPPDATA%\pm3-studio\config.json` | `~/.local/share/pm3-studio/config.json` |
| Builds descargados | `%LOCALAPPDATA%\pm3-studio\builds\rrg_other-AAAAMMDD-<sha>\` | `~/.local/share/pm3-studio/builds/` |
| Volcados y biblioteca | `%LOCALAPPDATA%\pm3-studio\dumps\`, `library.json` | igual en `~/.local/share/pm3-studio/` |
| Caché de actualizaciones | `update_cache.json` | igual |

`PM3STUDIO_DATA_DIR` cambia esa carpeta (instalación portátil o pruebas). `PM3STUDIO_MOCK=1` arranca con el dispositivo simulado. Las variables antiguas `PM3GUI_*` se siguen aceptando.

Si vienes de una versión anterior (pm3gui), la primera vez que arranca mueve la carpeta `pm3gui` a `pm3-studio` y corrige las rutas guardadas en los ajustes.

## Decisiones de diseño

**Sesión persistente por stdin en lugar de un proceso por orden.** Medido con el dispositivo real en COM6: arrancar `proxmark3.exe COM6 -c "hw version"` cuesta 913–928 ms cada vez (abre el puerto, carga preferencias, se presenta al firmware); con un único proceso y las órdenes por stdin, `hw version` responde en unos 140 ms tras un arranque inicial de ~0,6 s. El cliente acepta órdenes por stdin de forma fiable. Para saber cuándo termina una orden se envía detrás `rem PM3STUDIO_<n>`: el cliente lo repite como `remark: PM3STUDIO_<n>` al terminar la anterior, sin depender del prompt. La sesión se arranca con `--incognito` (sin ficheros de log ni historial) y `prefs set color --ansi`. Cancelar una orden larga (autopwn, simulación) mata el proceso y la sesión se relanza sola. Se puede cambiar a "un proceso por orden" (`-c`) o a "demostración" (respuestas grabadas) en Ajustes.

**Nada bloquea la interfaz.** Sesión, descargas, extracción, flasheo y asistente de Linux corren en hilos y envían mensajes a la interfaz; todo lo largo tiene progreso y se puede cancelar.

**Datos, no código, para cubrir el cliente.** Los paneles LF/HF, el explorador y Simular se generan desde el `commands.json` del build en uso (o el incluido si el build no lo trae), así una actualización del cliente añade órdenes sin tocar la aplicación. Cobertura medida en las pruebas: 896 órdenes, 3975 opciones, todas con control propio (casilla, lista, hex/número validado o texto).

**Escrituras siempre confirmadas.** Clonar, escribir, borrar, restaurar y flashear muestran la orden exacta antes de ejecutarla; las irreversibles (bloque 0 en gen2) piden escribir una palabra. El modo simulación enseña las órdenes sin enviarlas.

**Diseño.** Un único color de acento por tema, tipografía del sistema (Segoe UI / Ubuntu/Noto) con JetBrains Mono para hex, IDs y órdenes, iconos Phosphor, contraste WCAG AA comprobado en pruebas para texto, texto secundario y botones en los tres temas.

**Revisión visual sin tocar el escritorio.** `PM3STUDIO_E2E=1` recorre todas las secciones en los tres temas y los dos idiomas, y guarda capturas con `ViewportCommand::Screenshot` de la propia ventana (`PM3STUDIO_E2E_DIR`, `PM3STUDIO_E2E_ONLY=<sección>`). Usa el modo demostración salvo con `PM3STUDIO_E2E_REAL=1`, que habla con el dispositivo real solo con órdenes de lectura.

<!-- [A] -->
## Familias HF

Cada familia HF tiene su panel con la ficha de la tarjeta decodificada, el mapa de memoria con roles (UID, configuración, claves, bloqueos, OTP, firma), las acciones agrupadas por intención (leer, escribir, claves, irreversibles, simular, sniff) con la confirmación que toque, e importación/exportación en los formatos del cliente y de Flipper cuando existen.

- **MIFARE Classic** (Mini/1K/2K/4K), **NTAG/Ultralight**, **NTAG 424 DNA** (verificación SUN local según AN12196 y asistente para configurar SDM), **DESFire** EV1/EV2/EV3/Light (producto por GetVersion, explorador de aplicaciones y ficheros con derechos en claro, nombres de AID del cliente), **MIFARE Plus** (nivel de seguridad y variante), **iCLASS** (Legacy/SR/SE, SIO), **ISO 15693** (fabricante, SLIX/SLIX2, AFI), **FeliCa** (sistemas, servicios, Lite-S), **LEGIC prime** (segmentos), **ISO 14443-B** y SRIX/ST25TB, **Topaz**, **CIPURSE**, **Fudan**, **Thinfilm** (compositor de NFC Barcode para simular), **LTO-CM**, **Gallagher** y **SEOS** (solo información).
- **Tarjetas mágicas**: generación detectada y órdenes de cada una con avisos fuertes.
- **EMV**: PAN, pista 2 y titular enmascarados en la ficha, la consola y los informes; "Mostrar" dura solo la sesión. Sin exportación por lotes ni simulación.
- **Consola APDU 14a** con decodificador de SW ISO 7816 y BER-TLV.
- Lo que la Easy o el cliente no pueden hacer se dice en el panel (DESFire/Plus SL3/CIPURSE sin claves, SEOS sin SAM, sin ranura de smartcard).

**Créditos.** Formatos y decodificadores basados en el cliente de RfidResearchGroup/proxmark3 (Iceman, GPL-3.0), los formatos de Flipper Zero (flipperdevices, GPL-3.0), las notas de aplicación de NXP (AN12196 SUN, AN10787 MAD) y el catálogo de AID DESFire del cliente.
<!-- /[A] -->

## Pruebas

`cargo test`: analizadores de `hw version`, `hw tune`, `lf search`, `hf search` con salidas reales capturadas, MIFARE (bits de acceso, mapas de sectores 1K/4K, valores), exportación/importación de ida y vuelta, registros reales de flasheo, actualizaciones, ajustes, temas (contraste), i18n (paridad de claves, plurales, claves usadas definidas, sin cadenas sin traducir) y cobertura del catálogo de órdenes.

## Límites

- Python no funciona en el build de Windows de proxmarkbuilds.

<!-- [B] -->
## LF, Flipper, modo lote, claves y puerto

- **Paneles LF por protocolo** (HID, EM4100, Indala, AWID, FDX-B, ioProx, Paradox, Viking, Keri, Gallagher, NexWatch, PAC, Securakey, Noralsy, Jablotron, Presco, Visa2000, Motorola, Cotag, IDTECK, Nedap, G-Prox II, Destron, Pyramid, TI, Trovan): campos decodificados y números impresos, codificador validado, clonado a T5577/Q5/EM4305 en tres pasos (detectar, escribir, comprobar leyendo), emulación, prueba de lectores con salvaguardas, lote y `.rfid` de Flipper. Cada panel tiene también "Todas las órdenes" del protocolo con su protección.
- **Chips con memoria**: T5577 completo (estado, bloques con exportar/importar `.bin`/`.json` y restaurar a tarjeta, bloque 0 por campos, contraseña, recuperación, borrado), EM4x05/4x50/4x70, Hitag 2/S/µ (contraseña por defecto 4D494B52), PCF7931. ZX8211 aparece como no disponible en esta build.
- **Escrituras protegidas**: confirmación para escribir, "He guardado la contraseña/clave" al cambiarlas, escritura de "IRREVERSIBLE" para OTP y bloqueos, y lectura de comprobación al terminar.
- **Flipper Zero**: importar `.rfid`, `.nfc` y `.picopass` por carpeta, ficheros o arrastrando, con resultado por fichero (importado, parcial o no compatible y por qué) y acciones (escribir, emular, exportar).
- **Modo lote**: lecturas seguidas a una tabla exportable a CSV.
- **Claves guardadas** (Ajustes): almacén por familia en `keys/`; la aplicación nunca trae, descarga ni adivina claves.
- **Simular**: formularios rápidos para EM4100, HID, FDX-B e ISO 14443-A (ATQA/SAK según el firmware).
- **Puerto**: detección por VID/PID (también bootloader), "Proxmark3 conectada en COM6", selector con nombres legibles solo si hay varias, la elección se recuerda por número de serie, sigue al mismo equipo si cambia el puerto, `/dev/serial/by-id` en Linux y forzado manual en Ajustes (desactivado por defecto).

### Créditos

- Formatos de Flipper Zero según `documentation/file_formats/NfcFileFormats.md` y `LfRfidFileFormat.md` de flipperdevices/flipperzero-firmware (GPL-3.0), commit 430e9978c6e744e58a19f50d28df90b85cf31612.
- Formato `.picopass` según `picopass_device.c` de bettse/picopass (GPL-3.0), commit 793e4e6d15a4a9675aa683ca638872c4c01ef8a7.
- Codificación de protocolos LF, formatos Wiegand, T55xx, Hitag y descriptores USB según el cliente y firmware de RfidResearchGroup/proxmark3 (GPL-3.0), commit da509461b734a61994f8e430e3151e9084bf9718.
<!-- /[B] -->
<!-- [C] -->
## Transporte, NDEF, traza y formularios (paquete C)

- **Transporte** (HF, familia "Transporte"), solo lectura:
  - Clipper, ORCA, Opal, Myki, HSL/Waltti (DESFire);
  - Calypso/Intercode (Navigo y otras redes francesas, MOBIB, Lisboa Viva);
  - familia Suica (Suica, PASMO, ICOCA y el resto de IC de Japón, FeliCa);
  - Oyster (solo reconocimiento).
  - Lo cifrado se marca como no legible sin las claves del operador.
  - Titular enmascarado por defecto.
  - Sin exportar a CSV. El informe (JSON/HTML enmascarado) solo se guarda si lo pides.
- **NDEF**:
  - lector y compositor de mensajes (URI, texto, Smart Poster, Wi-Fi, vCard, AAR, MIME);
  - escritura en Topaz (tipo 1), NTAG/Ultralight (tipo 2), tipo 4 (DESFire, NTAG 424), ISO 15693 (tipo 5), MIFARE Classic y MIFARE Plus, con lectura de comprobación.
- **Traza**:
  - tabla de `trace list` con filtros por protocolo, dirección y texto;
  - guardar y cargar `.trace`.
- **Órdenes y scripts**:
  - overrides revisables en `assets/overrides/commands.json` y `scripts.json`;
  - formularios tipados para los scripts Lua;
  - precarga de valores desde la última tarjeta leída.
- Tarjetas candidatas para futuras versiones: `docs/transit-candidatos.md`.

### Créditos

- Firmware de Flipper Zero, commit `430e9978c6e744e58a19f50d28df90b85cf31612` (GPL-3.0). Plugins de `applications/main/nfc/plugins/supported_cards/`: `clipper.c`, `opal.c`, `myki.c` y `ndef.c`.
- Metrodroid, commit `b910c1806fd86aa545223baf1d21fc5afe68eee2` (GPL-3.0-or-later). Módulos de `transit/`: `clipper`, `orca`, `opal`, `hsl` (con `data/waltti/regions.csv`), `suica`, `calypso`, `intercode`, `mobib`, `lisboaviva` y `en1545`.
- Especificaciones del NFC Forum: NDEF 1.0, URI RTD, Text RTD, Smart Poster RTD y las de las etiquetas Type 1, 2, 4 y 5.
- Cliente Proxmark3 RRG/Iceman da509461b: catálogo de órdenes, formato de `hf calypso dump`, `aid_desfire.json` y scripts.
- La base de estaciones de Suica no se incluye: su procedencia y su licencia no están claras. Se muestran los códigos de línea y estación en bruto.
<!-- /[C] -->

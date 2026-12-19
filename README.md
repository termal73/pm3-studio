<p align="center">
  <img src="docs/logo.svg" width="120" height="120" alt="Logo de PM3 Studio">
</p>

<h1 align="center">PM3 Studio</h1>

<p align="center">Interfaz gráfica nativa para la <b>Proxmark3 Easy</b> con el cliente Iceman/RRG, en Windows y Linux.</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/termal73/pm3-studio" alt="Licencia"></a>
  <a href="https://github.com/termal73/pm3-studio/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/termal73/pm3-studio/ci.yml?branch=main&label=CI" alt="CI"></a>
  <a href="https://github.com/termal73/pm3-studio/releases"><img src="https://img.shields.io/github/v/release/termal73/pm3-studio?include_prereleases" alt="Versión"></a>
  <a href="#instalación"><img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-blue" alt="Plataformas: Windows y Linux"></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/rust-stable-orange?logo=rust" alt="Rust estable"></a>
</p>

<p align="center"><b>Español</b> · <a href="README.en.md">English</a></p>

<p align="center">
  <img src="docs/screenshots/dispositivo-oscuro.png" alt="PM3 Studio, sección Dispositivo con el tema oscuro" width="900">
</p>

<p align="center">
  <a href="#funciones">Funciones</a> ·
  <a href="#tarjetas-y-protocolos">Tarjetas</a> ·
  <a href="#instalación">Instalación</a> ·
  <a href="#primeros-pasos">Primeros pasos</a> ·
  <a href="#capturas">Capturas</a> ·
  <a href="#solución-de-problemas">Problemas</a> ·
  <a href="#preguntas-frecuentes">FAQ</a>
</p>

## Funciones

- **Dispositivo**: detección del puerto por VID/PID USB y reconexión al enchufar, desenchufar o cambiar de puerto (COM5 → COM6 tras flashear). Tarjeta de versiones (`hw version`) y de antena (`hw tune`) con veredicto. En Linux, panel "Solucionar" con la orden exacta (grupo, regla udev, ModemManager, puerto ocupado).
- **LF 125/134 kHz**: `lf search` interpretado y un panel por protocolo con campos decodificados, codificador validado, clonado en tres pasos (detectar, escribir, comprobar leyendo) a T5577/Q5/EM4305, emulación y lote. T5577, EM4x05/4x50/4x70, Hitag y PCF7931 con paneles propios (lecturas, contraseñas, escrituras protegidas).
- **HF 13,56 MHz**: `hf search` y un panel por familia con ficha decodificada, mapa de memoria con roles y acciones agrupadas por intención. MIFARE Classic con `autopwn` en vivo, "Clonar a otra tarjeta" justo después (detecta la mágica de destino y propone el método) y editor de sectores en hex; NTAG 424 DNA con verificación SUN local; explorador DESFire; tarjetas mágicas; consola APDU; NDEF (leer, componer, escribir).
- **Transporte**: lectura de Calypso/Intercode, Clipper, ORCA, Opal, myki, HSL/Waltti y la familia Suica, con lo cifrado marcado y el titular enmascarado.
- **Volcados**: biblioteca con vista de lista (cómoda o compacta), tabla con columnas ordenables y ocultables, y cuadrícula con el mapa de sectores de cada tarjeta; carpetas, etiquetas, favoritos, búsqueda que tolera espacios y dos puntos en el UID, orden y agrupación (fecha, tipo, carpeta, etiqueta, UID) que se recuerdan, vista previa sin abrir el editor (Espacio para verla en grande), renombrar (F2), duplicar, mover arrastrando a una carpeta, borrar a la papelera del sistema con Deshacer, selección múltiple con exportación por lotes, importación de carpetas que no duplica lo que ya tienes, y "Ver duplicados". Comparar dos volcados (bytes que cambian lado a lado, con un resumen: UID, claves y permisos por sector, monederos; exportable a TXT y CSV). Estadísticas por tipo de tarjeta y por mes, y Actividad: calendario, mapa del último año y línea de tiempo de lo que guardas, importas, renombras o borras (solo nombres y horas, nunca claves). Emulación (`eload` + `sim`) y exportación a binario, EML, JSON Iceman, Flipper `.nfc`, MCT, diccionario de claves e informes TXT, Markdown, HTML y PDF de cualquier volcado (claves ocultas salvo que marques «Incluir claves»), además de Imprimir.
- **Tablero y árbol de volcados**: vista Kanban con columnas por estado de trabajo (Por analizar, Faltan claves, Listo para clonar, Clonado; se deduce al guardar según falten claves), por etiqueta o por carpeta, donde arrastrar una tarjeta cambia su estado, etiqueta o carpeta; y vista de árbol Carpeta → tipo → UID → volcados con cuentas, plegable y navegable con el teclado. El estado se sincroniza con el NAS y sale en las exportaciones del listado.
- **Mapa de volcados** (desactivado por defecto; «Modo mapa (usa OpenStreetMap)» en Ajustes): cada volcado puede tener un lugar escrito a mano («Oficina», «Garaje»), una dirección y coordenadas (a mano, con un clic en el mapa o con «Buscar en el mapa» en Nominatim, solo al pulsarlo). Marcadores agrupados por lugar con cuentas que seleccionan sus volcados, lista de lugares sin coordenadas y búsqueda y filtros aplicados. Las ubicaciones se quedan en el índice local: no van en los enlaces compartidos ni se sincronizan con el NAS, y en las exportaciones del listado solo sale el nombre del lugar. Teselas de OpenStreetMap con caché en disco y atribución; sin el modo mapa activado no hay ninguna petición de red.
  Exportación de datos de la selección: listado y tabla de bloques en CSV (listo para Excel, protegido contra fórmulas), listados JSON, XML y YAML, libro Excel (hoja de listado y una por volcado) y base de datos SQLite; o todo en un único ZIP que conserva las carpetas, con informes opcionales y contraseña opcional (`.zip.age`).
- **Copias de seguridad** de la biblioteca: un `.zip` con volcados, carpetas, etiquetas y (si lo marcas) claves, cifrado opcional con `age`, restauración que combina o reemplaza tras comprobar cada fichero (la biblioteca anterior se aparta y esas carpetas se limpian solas: se conservan las 5 últimas y las de menos de 30 días, configurable), y copias automáticas a una carpeta o NAS.
- **Compartir por enlace**: un enlace `pm3studio://` (y un QR) con el volcado cifrado, con la clave dentro, aparte o con contraseña; sin servidor y sin incluir las claves salvo que lo marques.
- **Enlace de descarga de Synology**: sube uno o varios volcados (en `.zip` si son varios) por WebDAV a una carpeta del NAS y crea un enlace de File Station (con contraseña y caducidad opcionales, y QR) con la API de DSM; contraseña de DSM solo en el almacén del sistema, HTTPS por defecto y verificación en dos pasos admitida.
- **Sincronización con un NAS** en dos sentidos (volcados, etiquetas y actividad): funciona con cualquier NAS por SMB o WebDAV, p. ej. Synology; vista previa antes de la primera vez, conflictos guardados aparte y borrados a la papelera. Cifrado opcional en el NAS con `age` (frase de paso solo en el almacén de credenciales del sistema).
- **Inicio**: "Pon una tarjeta en la Proxmark" y un solo botón Identificar que busca en 125 kHz y en 13,56 MHz; para cada tarjeta encontrada, los pasos siguientes (Leer, Clonar, Emular, Guardar) llevan al panel adecuado. Accesos rápidos a tus volcados favoritos.
- **Aprender**: tutorial práctico en seis lecciones en el que haces tú cada paso en la interfaz real (también en modo demostración, sin Proxmark), explicación "¿Qué es esto?" en cada sección y glosario con búsqueda.
- **Flipper Zero a la vez que el Proxmark3** (sin probar todavía con un Flipper real): se reconoce por su USB (0483:5740) y va en su propio hilo; explora `/ext/nfc`, `/ext/lfrfid` y `/ext/picopass` por la CLI del Flipper e importa a la biblioteca. Solo lectura por defecto; si lo activas en Ajustes, "Enviar a Flipper" guarda un volcado en su carpeta y pregunta antes de reemplazar. Nunca toca el firmware ni los ajustes del Flipper.
- **Formularios que se rellenan solos**: las órdenes que cargan un volcado (`cload`, `restore`, `eload`, `gload`…) llevan ya el último volcado leído o abierto, su fichero de claves y el tamaño, con aviso si el UID no coincide.
- **Flipper Zero**: importación de `.rfid`, `.nfc` y `.picopass` con resultado por fichero.
- **Órdenes y consola**: explorador de las órdenes de `commands.json` con formularios tipados, paleta **Ctrl K**, scripts Lua, consola con colores ANSI, historial y autocompletado. Visor de traza con filtros.
- **Firmware**: compara el build instalado con el último de proxmarkbuilds.org, lo descarga y extrae (`.7z` en Rust puro) y guía el flasheo en dos pasos (bootrom → fullimage) con verificación final.
- **Seguridad de uso**: toda escritura muestra la orden exacta y pide confirmación; las irreversibles piden escribir una palabra. Modo simulación que nunca escribe. EMV enmascarado. La aplicación no trae ni adivina claves.
- **Interfaz**: español e inglés, temas Claro, Oscuro, Cyberpunk y Sistema, contraste WCAG AA comprobado en pruebas, barra de título propia.

## Tarjetas y protocolos

Leyenda: ✓ soportado · ~ parcial o experimental · — no.
"Clonar" en LF es escribir el identificador en una T5577, Q5 o EM4305. Lo que la build del cliente no tenga se oculta o se marca como no disponible.

### LF (125/134 kHz)

| Tarjeta / protocolo | Leer | Escribir | Clonar | Simular |
|---|:-:|:-:|:-:|:-:|
| HID Prox (formatos Wiegand), AWID, ioProx, Indala, EM410x, FDX-B, Paradox, Viking, Pyramid, Keri, Gallagher, NexWatch, PAC/Stanley, Securakey, Noralsy, Jablotron, Presco, G-Prox II, Visa2000, Motorola, Destron (FDX-A), IDTECK, Nedap | ✓ | — | ✓ | ✓ |
| Trovan | ✓ | — | ✓ | — |
| Cotag | ✓ | — | — | — |
| TI / TIRIS (134 kHz) | ✓ | ~ | — | — |
| T5577 / Q5 | ✓ | ✓ | — | — |
| EM4x05 / EM4x69 | ✓ | ✓ | — | — |
| EM4x50 | ✓ | ✓ | — | ✓ |
| EM4x70 | ~ | ~ | — | — |
| Hitag 2 / Hitag S / Hitag µ | ✓ | ✓ | — | ✓ |
| PCF7931 | — | ✓ | — | — |

### HF (13,56 MHz)

| Tarjeta / familia | Leer | Escribir | Clonar | Simular |
|---|:-:|:-:|:-:|:-:|
| MIFARE Classic Mini/1K/2K/4K | ✓ | ✓ | ✓ | ✓ |
| Tarjetas mágicas (gen1a, gen2/CUID, gen3, gen4 GTU, GDM) | ✓ | ✓ | ✓ | — |
| NTAG / Ultralight | ✓ | ✓ | ~ | ✓ |
| NTAG 424 DNA | ~ | ~ | — | — |
| MIFARE DESFire EV1/EV2/EV3/Light | ~ | ~ | — | — |
| MIFARE Plus | ~ | ~ | — | — |
| iCLASS / Picopass (Legacy, SE, SR) | ~ | ~ | ~ | ✓ |
| ISO 15693 / ICODE (SLIX, SLIX2) | ✓ | ✓ | ~ | ✓ |
| ISO 14443-A (genérico, APDU) | ✓ | — | — | ✓ |
| ISO 14443-B, SRIX / ST25TB | ✓ | ✓ | ~ | ~ |
| FeliCa / FeliCa Lite-S | ~ | ~ | — | ~ |
| LEGIC prime | ✓ | ✓ | ~ | ✓ |
| Topaz / Jewel | ✓ | ✓ | — | ✓ |
| ST25TA | ~ | ~ | — | ✓ |
| Fudan | ✓ | ✓ | — | — |
| LTO-CM | ✓ | ✓ | ~ | — |
| Thinfilm / NFC Barcode | ✓ | — | — | ✓ |
| CIPURSE | ~ | ~ | — | — |
| HID SEOS | ~ | — | — | — |
| Gallagher (HF) | ~ | — | — | — |
| EMV | ~ | — | — | — |
| eMRTD (pasaportes) | ~ | — | — | — |

Notas: DESFire, MIFARE Plus SL3, NTAG 424, CIPURSE, iCLASS SE/SR y SEOS necesitan las claves, que pones tú; sin ellas solo se lee la información pública. FeliCa: solo servicios sin cifrar. EMV: lectura informativa enmascarada; sin clonado, pagos, relay ni CVV/PIN. eMRTD necesita los datos BAC del documento. LEGIC advant no lo soporta el cliente.

### Transporte (solo lectura)

| Tarjeta | Leer | Escribir | Clonar | Simular |
|---|:-:|:-:|:-:|:-:|
| Clipper, ORCA, Opal, myki, HSL/Waltti (DESFire) | ✓ | — | — | — |
| Calypso/Intercode (Navigo y otras redes francesas, MOBIB, Lisboa Viva) | ✓ | — | — | — |
| Familia Suica (Suica, PASMO, ICOCA y resto de IC de Japón, FeliCa) | ✓ | — | — | — |
| Oyster | ~ | — | — | — |

Lo cifrado se marca como no legible sin las claves del operador. Oyster: solo reconocimiento. Suica muestra los códigos de línea y estación en bruto (la base de estaciones no se incluye por licencia).

## Instalación

### Descargas

| Sistema | Fichero | Requisitos |
|---|---|---|
| Windows 10/11 x64 | [`pm3-studio.exe`](https://github.com/termal73/pm3-studio/releases/latest/download/pm3-studio.exe) | Ninguno; no necesita instalación |
| Linux x86_64 | [`pm3-studio-linux-x86_64`](https://github.com/termal73/pm3-studio/releases/latest/download/pm3-studio-linux-x86_64) | glibc ≥ 2.35 (Ubuntu 22.04 o posterior), X11 o Wayland |

Cada versión publica `SHA256SUMS`. Compruébalo con `sha256sum -c SHA256SUMS` (Linux) o `Get-FileHash pm3-studio.exe` (PowerShell).

### Linux: asistente de instalación

```sh
chmod +x pm3-studio-linux-x86_64
./pm3-studio-linux-x86_64
```

Si no encuentra el cliente `proxmark3`, abre un asistente de seis pasos: sistema, dependencias, código RRG del commit del build, compilación, permisos USB y prueba del dispositivo. Lo que necesita privilegios (paquetes con apt, dnf o pacman, regla udev, grupo `dialout` o `uucp`, desactivar ModemManager) se agrupa en una sola llamada a `pkexec`, y antes se muestra la orden. También funciona por línea de órdenes:

```sh
./pm3-studio-linux-x86_64 --linux-setup [--mock] [--steps source,build] [--sha <commit>] [--firmware]
```

Tras añadirte al grupo, cierra la sesión y vuelve a entrar.

### Compilar desde el código

Necesitas Rust estable (1.88 o posterior, edición 2024).

```sh
git clone https://github.com/termal73/pm3-studio.git
cd pm3-studio
cargo build --release
```

En Debian/Ubuntu instala antes las dependencias que usa la CI:

```sh
sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libwayland-dev
```

El binario queda en `target/release/pm3-studio` (`pm3-studio.exe` en Windows).

## Primeros pasos

1. Conecta la Proxmark3 Easy por USB y abre PM3 Studio. La sección **Dispositivo** detecta el puerto sola.
2. **Cliente**: en Windows, ve a **Firmware** y descarga el último build de proxmarkbuilds.org (o elige un cliente existente en **Ajustes**). En Linux, sigue el asistente de instalación.
3. Si la tarjeta de versiones dice que cliente y firmware no coinciden, abre **Firmware** y sigue el asistente de flasheo (bootrom y luego fullimage). Te dirá cuándo desconectar, mantener el botón y volver a conectar.
4. Comprueba la antena con `hw tune` en **Dispositivo** (≥30 V buena, 20–30 V aceptable, <20 V floja).
5. Pon una tarjeta y pulsa buscar en **LF** o **HF**. Se abre el panel de su familia con lo que se puede hacer con ella.
6. ¿Quieres probar sin hardware? Arranca con `PM3STUDIO_MOCK=1` o activa el modo simulación en **Ajustes**.

## Capturas

<table>
  <tr>
    <td><img src="docs/screenshots/dispositivo-claro.png" alt="Tema claro"></td>
    <td><img src="docs/screenshots/dispositivo-oscuro.png" alt="Tema oscuro"></td>
    <td><img src="docs/screenshots/dispositivo-cyberpunk.png" alt="Tema Cyberpunk"></td>
  </tr>
  <tr>
    <td align="center">Claro</td>
    <td align="center">Oscuro</td>
    <td align="center">Cyberpunk</td>
  </tr>
</table>

| LF 125 kHz | Panel LF de HID Prox |
|---|---|
| ![LF](docs/screenshots/lf.png) | ![HID Prox](docs/screenshots/lf-hid.png) |
| **HF 13,56 MHz** | **Editor de MIFARE Classic** |
| ![HF](docs/screenshots/hf.png) | ![Editor MIFARE](docs/screenshots/editor-mifare.png) |
| **Transporte (Calypso)** | **Volcados** |
| ![Transporte](docs/screenshots/transporte.png) | ![Volcados](docs/screenshots/volcados.png) |
| **Traza** | **Consola** |
| ![Traza](docs/screenshots/traza.png) | ![Consola](docs/screenshots/consola.png) |
| **Firmware** | **Ajustes** |
| ![Firmware](docs/screenshots/firmware.png) | ![Ajustes](docs/screenshots/ajustes.png) |
| **Paleta Ctrl K** | **Editor MIFARE en inglés** |
| ![Paleta](docs/screenshots/paleta.png) | ![MIFARE editor](docs/screenshots/mifare-editor-en.png) |
| **Tutorial práctico** | **Glosario** |
| ![Tutorial](docs/screenshots/tutorial.png) | ![Glosario](docs/screenshots/glosario.png) |

## Solución de problemas

| Síntoma | Sistema | Solución |
|---|---|---|
| No aparece el puerto o da "Permission denied" en `/dev/ttyACM0` | Linux | Panel **Solucionar** en Dispositivo o paso "Permisos" del asistente (regla udev + grupo `dialout`/`uucp`); después cierra sesión y vuelve a entrar. |
| El puerto aparece y desaparece o está ocupado al enchufar | Linux | ModemManager lo está sondeando: desactívalo desde el asistente o el panel Solucionar. |
| Los diálogos de abrir/guardar no se abren | Linux | Instala `xdg-desktop-portal` y un backend (`xdg-desktop-portal-gtk` o `-kde`). |
| "proxmark3 client not found" / no encuentra el cliente | Windows y Linux | Elige la carpeta del cliente en **Ajustes** o descarga un build en **Firmware** (Windows); en Linux, ejecuta el asistente. |
| "Cliente y firmware no coinciden" | Windows y Linux | Flashea el firmware del mismo build que el cliente desde **Firmware**. |
| El puerto cambia tras flashear (COM5 → COM6) | Windows | Se re-detecta solo por VID/PID; si no, fuerza el puerto en **Ajustes**. |
| El flasheo se rechaza con "256 KB" | Windows y Linux | La placa tiene 256 KB de flash y el firmware actual no cabe; necesitas una Easy de 512 KB. |
| Lecturas LF/HF inestables | Windows y Linux | Mira el veredicto de `hw tune`; por debajo de 20 V la antena está floja o desintonizada. |
| Error de Qt al lanzar el cliente a mano | Windows | Usa el cliente desde PM3 Studio: prepara `HOME`, `QT_PLUGIN_PATH`, `PATH` y `MSYSTEM` por ti. |
| Los scripts Python no funcionan | Windows | Python no está disponible en el build de Windows de proxmarkbuilds; usa scripts Lua. |
| SmartScreen avisa al abrir el `.exe` | Windows | El binario no está firmado. Comprueba `SHA256SUMS` y elige "Ejecutar de todas formas". |

## Preguntas frecuentes

**¿Funciona con la Proxmark3 RDV4?**
Está pensada para la Easy con el firmware `PM3GENERIC`. Con una RDV4 la sesión funciona y el aviso "PM3GENERIC firmware on a RDV4" se muestra como nota, pero las funciones propias de la RDV4 no están cubiertas.

**¿Qué límites tiene la Easy frente a la RDV4?**
- Flash de 256 KB o 512 KB según la placa; el firmware Iceman actual necesita 512 KB y PM3 Studio rechaza flashear placas de 256 KB.
- Sin Bluetooth, sin batería y sin ranura de smartcard por contacto (las órdenes `smart` y los SAM no sirven).
- Antenas fijas: a 134 kHz rinde peor que a 125 kHz.
- Los modos standalone dependen del firmware que flashees; PM3 Studio no los configura.

**¿Rompe la seguridad de DESFire, MIFARE Plus o SEOS?**
No. Esas tarjetas usan AES/3DES sin ataques prácticos: sin las claves solo se lee la información pública, y la aplicación lo dice en el panel.

**¿Dónde se guardan mis datos?**
En `%LOCALAPPDATA%\pm3-studio` (Windows) o `~/.local/share/pm3-studio` (Linux): ajustes, builds descargados, volcados y claves. `PM3STUDIO_DATA_DIR` cambia la carpeta (instalación portátil).

**¿Habla con Internet?**
Solo para consultar y descargar builds de proxmarkbuilds.org, descargar de GitHub el código RRG y la regla udev en el asistente de Linux, y abrir los cambios en GitHub. La sesión del cliente se arranca con `--incognito` (sin log ni historial del cliente).

**Límites honestos**
- Python no funciona en el build de Windows de proxmarkbuilds.
- ZX8211 no está disponible en la build actual del cliente.
- Las tarjetas de transporte son de solo lectura y sin exportación a CSV.

## Objetivos y no objetivos

**Objetivos**: hacer accesible la Proxmark3 Easy con una interfaz nativa, rápida y en tu idioma; mostrar resultados interpretados en lugar de texto crudo; proteger contra escrituras accidentales; seguir al cliente oficial generando paneles desde su `commands.json`.

**No objetivos**: sustituir al cliente de línea de órdenes (la consola y el explorador de órdenes siguen ahí para todo lo demás), mantener un firmware propio, distribuir claves o diccionarios de claves de terceros, o ser una herramienta de ataque a sistemas ajenos.

## Contribuir

Lee [CONTRIBUTING.md](CONTRIBUTING.md) y el [código de conducta](CODE_OF_CONDUCT.md). Las vulnerabilidades se reportan en privado según [SECURITY.md](SECURITY.md). Para pedir una tarjeta nueva usa la plantilla "Nueva tarjeta o protocolo".

## Créditos

- [RfidResearchGroup/proxmark3](https://github.com/RfidResearchGroup/proxmark3) (Iceman/RRG, GPL-3.0): cliente, firmware, catálogo de órdenes y referencia de codificación LF, Wiegand, T55xx, Hitag y descriptores USB.
- [proxmarkbuilds.org](https://www.proxmarkbuilds.org/): builds precompilados del cliente y del firmware.
- [Flipper Zero firmware](https://github.com/flipperdevices/flipperzero-firmware) (GPL-3.0): formatos `.nfc` y `.rfid` y plugins de tarjetas de transporte. Formato `.picopass` según [bettse/picopass](https://github.com/bettse/picopass) (GPL-3.0).
- [Metrodroid](https://github.com/metrodroid/metrodroid) (GPL-3.0-or-later): decodificadores de transporte (Clipper, ORCA, Opal, HSL/Waltti, Suica, Calypso, Intercode, MOBIB, Lisboa Viva, EN1545).
- [egui / eframe](https://github.com/emilk/egui) (MIT/Apache-2.0): la interfaz.
- Fuentes incluidas: [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) (SIL Open Font License 1.1) y los iconos [Phosphor](https://github.com/phosphor-icons/homepage) (MIT). Sus licencias están en `assets/fonts/`.
- Especificaciones del NFC Forum (NDEF, RTD, Type 1/2/4/5) y notas de aplicación de NXP (AN12196, AN10787).

## Aviso legal

PM3 Studio es un proyecto independiente. No está afiliado, patrocinado ni respaldado por Proxmark, RRG/RfidResearchGroup ni Flipper Devices. Las marcas pertenecen a sus respectivos propietarios.

## Uso responsable

Usa PM3 Studio solo con tarjetas y sistemas que sean tuyos o que tengas autorización expresa para probar, y cumple la legislación de tu país. Clonar o emular credenciales ajenas puede ser delito.

## Licencia

[GPL-3.0-or-later](LICENSE).

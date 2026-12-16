# Tarjetas de transporte candidatas

Tarjetas que el cliente da509461b puede leer **sin claves del operador** y que tienen un
descodificador público, pero que PM3 Studio todavía no interpreta. Es una lista de trabajo
para futuras versiones (paquete C, R-83). Nada de esta lista está implementado.

Ya implementadas: Calypso/Intercode (Navigo, MOBIB, Lisboa Viva y otras redes Intercode),
Oyster (solo reconocimiento), Clipper, ORCA, Opal, Myki, HSL/Waltti y la familia Suica.

Fuentes revisadas:

- Metrodroid, commit `b910c1806fd86aa545223baf1d21fc5afe68eee2`, GPL-3.0-or-later,
  `src/commonMain/kotlin/au/id/micolous/metrodroid/transit/`.
- Firmware de Flipper Zero, commit `430e9978c6e744e58a19f50d28df90b85cf31612`, GPL-3.0,
  `applications/main/nfc/plugins/supported_cards/`.

PM3 Studio es GPL-3.0-or-later, así que portar estos descodificadores es compatible si se cita
el fichero y el commit, como en los ya hechos.

Criterios:

- Solo cuentan tarjetas cuyos datos se leen sin autenticación.
- Las MIFARE Classic que necesitan claves (`keysRequired = true` en Metrodroid) quedan fuera,
  aunque las claves circulen.
- Las marcadas `preview = true` en Metrodroid tienen un formato poco verificado: se
  indican como tales.
- Todas seguirían las reglas de privacidad de R-82 (titular enmascarado, sin CSV, sin lotes).

## DESFire (lectura libre de ficheros)

Todas se leen con `hf mfdes lsapp` y `hf mfdes dump --aid <aid>`, igual que Clipper, ORCA, Opal, Myki y HSL.

| Tarjeta | Región | AID | Ficheros | Fuente | Notas |
|---|---|---|---|---|---|
| Tampere (Nysse) | Finlandia | `0x121EF` | 0x01, 0x02, 0x03, 0x04, 0x07 | Metrodroid `tampere/TampereTransitData.kt` | Saldo, abonos y viajes. |
| Adelaide Metrocard | Australia | `0xB006F2` | 0 y ficheros En1545 | Metrodroid `adelaide/AdelaideMetrocardTransitData.kt` | `preview`. Reutiliza En1545, igual que Intercode. |
| Hafilat | Abu Dabi | `0x107F2` | 0 y ficheros En1545 | Metrodroid `hafilat/HafilatTransitData.kt` | `preview`. En1545. |
| Leap Card | Irlanda | `0xAF1122` | 1, 2, 4, 6, 9, 0x1F | Metrodroid `tfi_leap/LeapTransitData.kt` | `preview`. Algunos ficheros piden autenticación (`LeapUnlocker.kt`): solo serían legibles el número y los datos libres. |
| Intercard | Alemania | `0x5F8415` | 1 | Metrodroid `intercard/IntercardTransitData.kt` | Monedero de campus o cantina, no de transporte. Solo saldo. |
| Magna Carta | Malta | `0xF080F3` | 2 | Metrodroid `magnacarta/MagnaCartaTransitData.kt` | Solo saldo. |
| ITSO | Reino Unido | `0xA00216` (bytes `16 02 A0`) | 0x0F | Flipper `itso.c` | Solo número de tarjeta y fecha de caducidad. |

## FeliCa (servicios sin cifrar)

Se leen con `hf felica rqservice` y `hf felica rdbl`, igual que Suica.

| Tarjeta | Región | Código de sistema | Servicios | Fuente | Notas |
|---|---|---|---|---|---|
| Octopus | Hong Kong | `0x8008` | `0x0117` (saldo) | Metrodroid `octopus/OctopusTransitData.kt` | Solo saldo, sin historial. La fecha de la tarjeta decide el desplazamiento del saldo. |
| Shenzhen Tong (FeliCa) | China | `0x8005` | `0x0118` (saldo) | Metrodroid `octopus/OctopusTransitData.kt` | Solo saldo. |
| Edy | Japón | `0x04C0` (vacío) / común | `0x110B` (ID), `0x1317` (saldo), `0x170F` (historial) | Metrodroid `edy/EdyTransitData.kt` | Monedero electrónico. Saldo e historial. |
| KMT (Kartu Multi Trip) | Yakarta | `0x90B7` | `0x300B` (ID), `0x1017` (saldo), `0x200F` (historial) | Metrodroid `kmt/KMTTransitData.kt` | Saldo e historial. |

## ISO 7816 / APDU

| Tarjeta | Región | Lectura en el cliente | Fuente | Notas |
|---|---|---|---|---|
| T-Money | Corea del Sur | `hf ksx6924 info`, `hf ksx6924 balance` (orden propia del cliente) | Metrodroid `tmoney/TMoneyTransitData.kt` | `preview`. El cliente ya muestra el saldo. PM3 Studio podría añadir el historial con `hf 14a apdu`. |
| Beijing, Shanghai, T-Union, Wuhan Tong, Shenzhen Tong (PBOC) | China | `hf 14a apdu` (SELECT por AID o nombre: `PBOC`, `PAY.SZT`, `AP1.WHCTC`, `A000000632010105`) | Metrodroid `china/*.kt` | Saldo e historial en registros libres. Haría falta una secuencia de APDU propia. |
| Snapper | Nueva Zelanda | `hf 14a apdu` (KS X 6924, SFI 3 y 4) | Metrodroid `snapper/SnapperTransitData.kt` | `preview`. Misma familia que T-Money. |
| EZ-Link / NETS FlashPay (CEPAS) | Singapur | `hf 14b apdu` con las órdenes CEPAS | Metrodroid `ezlink/EZLinkTransitData.kt`, `CEPASPurse.kt`, `CEPASHistory.kt` | Saldo e historial libres. El cliente no tiene orden CEPAS dedicada. |
| Opus | Quebec | `hf calypso dump` | Metrodroid `opus/OpusTransitData.kt` | `preview`. Calypso con Intercode propio. Cabría en el descodificador Calypso actual con una tabla de red. |
| Rav-Kav | Israel | `hf calypso dump` | Metrodroid `ravkav/RavKavTransitData.kt` | `preview`. Calypso En1545 con estructura propia. |
| Venezia Unica, Pisa | Italia | `hf calypso dump` | Metrodroid `venezia/VeneziaTransitData.kt`, `pisa/PisaTransitData.kt` | `preview`. Calypso En1545. |
| Pass Pass, Pastel, Envibus, OùRA | Francia | `hf calypso dump` | Metrodroid `intercode/IntercodeTransitData.kt` | Ya se reconocen como Intercode. Faltan sus tablas de estaciones y redes. |

## MIFARE Ultralight (páginas libres)

Se leen con `hf mfu dump`.

| Tarjeta | Región | Fuente | Notas |
|---|---|---|---|
| Ventra (billete sencillo) | Chicago | Metrodroid `ventra/VentraUltralightTransitData.kt` (Nextfare UL) | Billetes de un solo uso: viajes y caducidad. |
| Compass (billete sencillo) | Vancouver | Metrodroid `yvr_compass/CompassUltralightTransitData.kt` (Nextfare UL) | Igual que Ventra. |
| Venezia / Pisa Ultralight | Italia | Metrodroid `venezia/VeneziaUltralightTransitData.kt`, `pisa/PisaUltralightTransitData.kt` | `preview`. |
| TRT | Tailandia | Flipper `trt.c` | Solo la última venta: fecha e importe. |

## Descartadas

Necesitan claves de MIFARE Classic del operador (`keysRequired = true`), por lo que no
se pueden leer sin ellas:

- Bilhete Único, Bonobus, EasyCard, Gautrain, LAX TAP, Manly Fast Ferry, Go-To (Minneapolis),
  OV-chipkaart, Podorozhnik, Touch 'n Go, Warsaw, Yaroslavl, Kiev, Troika, SmartRider/MyWay,
  Charlie Card, SEQ Go, Otago, Kazan, Umarsh, Zolotaya Korona y RKF/SLaccess (Metrodroid);
- Troika, Plantain, Bip!, Two Cities, Umarsh, Washcity y Social Moscow (Flipper).

Leerlas exigiría que el usuario tenga las claves, y la app las trata como transporte de
solo lectura, sin ataques de claves dirigidos a operadores.

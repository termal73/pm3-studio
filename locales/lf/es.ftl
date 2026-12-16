# Área lf (paquete de trabajo propio). Claves con prefijo "lf-".

## Almacén de claves (kst-)
kst-title = Claves guardadas
kst-sub = Claves que has introducido o importado tú, separadas por familia de tarjeta. La aplicación nunca incluye, descarga ni adivina claves.
kst-count = { $n ->
    [one] 1 clave
   *[other] { $n } claves
}
kst-empty = Aún no hay claves de { $family }.
kst-reveal = Mostrar las claves completas
kst-col-label = Etiqueta
kst-col-key = Clave
kst-col-kind = Tipo
kst-col-site = Instalación
kst-key-no = Número de clave
kst-notes = Notas
kst-add = Añadir una clave
kst-save = Guardar clave
kst-saved = Clave guardada
kst-copy = Copiar la clave
kst-import = Importar diccionario…
kst-import-tip = Ficheros .dic o diccionarios de Flipper (mf_classic_dict.nfc, mf_classic_dict_user.nfc, mf_ultralight_c_dict.nfc): una clave por línea
kst-filter = Diccionarios de claves
kst-imported = Importadas { $n } claves nuevas ({ $skipped } líneas no válidas para esta familia)
kst-export = Exportar .dic…
kst-export-ack = Entiendo que el fichero exportado contiene las claves en claro
kst-privacy = Se guardan en la carpeta de datos (keys/). No se incluyen en la biblioteca ni en las exportaciones de volcados salvo que lo actives.
kst-delete-confirm = ¿Borrar esta clave del almacén?
kst-picker = Almacén ({ $n })
kst-picker-empty = Sin claves guardadas
kst-other-hint = Otra familia (nombre)
kst-other-use = Usar
kst-err-hex = La clave debe ser hexadecimal con un número par de dígitos
kst-err-len = Longitud de { $n } bytes no válida para esta familia

## Modo lote (batch-)
batch-rows = { $n ->
    [one] 1 lectura
   *[other] { $n } lecturas
}
batch-running = Leyendo… acerca la siguiente tarjeta
batch-export = Exportar CSV…
batch-clear = Vaciar
batch-skip-repeats = Ignorar lecturas repetidas seguidas
batch-empty = Aún no hay lecturas. Pulsa "Modo lote" y ve acercando tarjetas a la antena.
batch-time = Hora (UTC)
batch-note = Nombre / nota
batch-note-hint = opcional

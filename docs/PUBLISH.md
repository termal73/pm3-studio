# Publicar PM3 Studio en GitHub

Pasos en orden para publicar el repositorio público **pm3-studio** y la primera versión (v0.1.0). Se ejecutan desde la raíz del repositorio. Los bloques marcados como PowerShell son para Windows; el resto funcionan en Git Bash o Linux.

En todo el repositorio el propietario de GitHub aparece como `OWNER`. En los comandos de abajo, sustituye `<usuario>` por tu usuario u organización de GitHub.

## 0. Comprobaciones previas

```sh
git status --short          # debe estar limpio
cargo clippy --all-targets -- -D warnings
cargo test
```

## 1. Iniciar sesión con gh

`gh` no está en el PATH: usa la ruta completa o añade la carpeta al PATH de la sesión.

```powershell
& "$env:USERPROFILE\Tools\gh\bin\gh.exe" auth login --web --scopes repo,workflow
# Opcional, para escribir solo "gh" en esta sesión:
$env:PATH = "$env:USERPROFILE\Tools\gh\bin;$env:PATH"
gh auth status
```

En cmd.exe la ruta es `%USERPROFILE%\Tools\gh\bin\gh.exe`. El scope `workflow` hace falta para subir los ficheros de `.github/workflows/`.

## 2. Sustituir OWNER por tu usuario

Solo se reemplaza el patrón `OWNER/pm3-studio`: en `src/ui/lf/t55.rs` hay una constante de Rust llamada `OWNER` que no se debe tocar.

Git Bash / Linux:

```sh
git grep -l 'OWNER/pm3-studio' -- ':!docs/PUBLISH.md' | xargs sed -i 's#OWNER/pm3-studio#<usuario>/pm3-studio#g'
git grep -n 'OWNER/pm3-studio' -- ':!docs/PUBLISH.md'   # no debe devolver nada
```

PowerShell:

```powershell
$u = "<usuario>"
git grep -l 'OWNER/pm3-studio' -- ':!docs/PUBLISH.md' | ForEach-Object {
  $t = [IO.File]::ReadAllText($_) -replace 'OWNER/pm3-studio', "$u/pm3-studio"
  [IO.File]::WriteAllText((Resolve-Path $_), $t, (New-Object Text.UTF8Encoding $false))
}
git grep -n 'OWNER/pm3-studio' -- ':!docs/PUBLISH.md'
```

Después:

```sh
cargo build
git add -A
git commit -m "Docs: propietario de GitHub en enlaces e insignias"
```

## 3. Renombrar la rama a main (recomendado)

La rama actual es `master`. La CI se dispara con `main` y con `master`, pero la insignia de CI del README apunta a `main`, así que conviene renombrarla antes de crear el repositorio:

```sh
git branch -m master main
```

## 4. Crear el repositorio y subir el código

```sh
gh repo create pm3-studio --public --source . --remote origin --push \
  --description "Native Windows/Linux GUI for the Proxmark3 Easy (Iceman/RRG client): LF/HF cards, MIFARE editor, transit decoders, Flipper import, firmware flashing. Rust + egui."
```

Comprueba que la rama por defecto es `main`:

```sh
gh repo view --json defaultBranchRef --jq .defaultBranchRef.name
```

## 5. Temas (topics) y datos del repositorio

```sh
gh repo edit --add-topic proxmark3 --add-topic rfid --add-topic nfc --add-topic mifare \
  --add-topic egui --add-topic rust --add-topic flipper-zero --add-topic security-tools
gh repo edit --enable-discussions=false --enable-wiki=false
```

## 6. Activar el reporte privado de vulnerabilidades

`SECURITY.md` y el código de conducta remiten a la pestaña Security ("Report a vulnerability"), así que hay que activarlo:

```sh
gh api -X PUT repos/<usuario>/pm3-studio/private-vulnerability-reporting
gh api repos/<usuario>/pm3-studio/private-vulnerability-reporting   # {"enabled":true}
```

También se puede hacer en Settings → Code security → Private vulnerability reporting → Enable.

## 7. Esperar a que la CI pase

```sh
gh run list --workflow ci.yml --limit 3
gh run watch            # elige la ejecución de main
```

No etiquetes hasta que la CI esté en verde en Windows y en Ubuntu 22.04.

## 8. Publicar la versión v0.1.0

Hay dos formas. **Usa la A** y no hagas también la B: si haces las dos se crea o se pisa la misma versión dos veces.

### A. Recomendado: dejar que lo haga release.yml

Al subir una etiqueta `v*`, `.github/workflows/release.yml` compila en Windows y Ubuntu 22.04, pasa las pruebas, renombra los binarios a `pm3-studio.exe` y `pm3-studio-linux-x86_64`, genera `SHA256SUMS` y crea la versión en GitHub con `softprops/action-gh-release@v2`.

```sh
git tag -a v0.1.0 -m "PM3 Studio v0.1.0"
git push origin v0.1.0
gh run watch                       # ejecución "Release"
gh release view v0.1.0
```

Opcional, para poner como notas la sección 0.1.0 del CHANGELOG en lugar de las generadas:

```sh
awk '/^## \[0.1.0\]/{f=1;next} /^## \[/{f=0} f' CHANGELOG.md > dist/notes-v0.1.0.md
gh release edit v0.1.0 --notes-file dist/notes-v0.1.0.md
```

### B. Alternativa manual (solo si no usas Actions)

Solo si desactivas antes el workflow de versiones (`gh workflow disable release.yml`), porque al subir la etiqueta se dispararía igualmente. Compila los dos binarios, déjalos en `dist/` y:

```sh
cd dist && sha256sum pm3-studio.exe pm3-studio-linux-x86_64 > SHA256SUMS && cd ..
awk '/^## \[0.1.0\]/{f=1;next} /^## \[/{f=0} f' CHANGELOG.md > dist/notes-v0.1.0.md
git tag -a v0.1.0 -m "PM3 Studio v0.1.0"
git push origin v0.1.0
gh release create v0.1.0 dist/pm3-studio.exe dist/pm3-studio-linux-x86_64 dist/SHA256SUMS \
  --title "PM3 Studio v0.1.0" --notes-file dist/notes-v0.1.0.md
```

## 9. Comprobación final

- La portada muestra el logo, las insignias (licencia, CI, versión) y la captura.
- Los enlaces de descarga del README (`releases/latest/download/...`) bajan los dos binarios.
- `SHA256SUMS` coincide con los ficheros descargados.
- Security → "Report a vulnerability" está disponible.
- Issues → "New issue" ofrece las plantillas Bug, Feature y Nueva tarjeta.

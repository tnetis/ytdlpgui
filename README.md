# ytdlp-gui

Interfaz gráfica minimalista en Rust con **eframe + egui** para descargar video y audio con `yt-dlp`. Todo se ejecuta de forma local, sin telemetría.

Consulta las mejoras planificadas en [`ROADMAP.md`](ROADMAP.md).

La interfaz usa la fuente **Inter** (Regular y Medium, incrustadas en el binario) para texto proporcional y **Hack** para el registro monoespaciado. La licencia OFL de Inter está en `assets/fonts/LICENSE.txt`.

## Controles

- URL del video o playlist.
- Opción **Descargar completa**; si está desactivada solo se descarga un video. El campo **Rango** acepta valores como `1-10` o `1,3,5` (vacío descarga toda la playlist).
- **Cookies**: se puede leer la sesión de Chrome, Edge, Firefox, Brave, Opera, Vivaldi o Chromium, o elegir un archivo `cookies.txt`.
- Formato: mejor calidad, video hasta 1080p, video hasta 720p, solo audio M4A o solo audio MP3.
- Carpeta de destino con selector de carpeta y botón para abrirla.
- Menú contextual en los campos de texto: Cortar, Copiar, Pegar y Seleccionar todo (además de `Ctrl+V`).
- Botones Descargar y Cancelar.
- Barra de progreso y estado, con velocidad, ETA, elemento actual/total y progreso total aproximado en playlists.
- Registro de salida de `yt-dlp` con exportación a `.txt`.
- Los ajustes (carpeta, formato, playlist, rango, cookies y tamaño de ventana) se guardan al cerrar y se restauran al abrir.
- Botón de engranaje en la cabecera que abre la ventana **Ajustes**, con la versión de `yt-dlp` y la opción **Actualizar yt-dlp** desde GitHub con verificación SHA-256 e instalación atómica.
- Los archivos se guardan con el título como nombre: `<titulo>.<extension>`.
- Si el archivo ya existe, se guarda como `<titulo> (2).<extension>` sin sobrescribir.
- Las descargas se preparan en una carpeta temporal y se mueven al destino al completarse.

## Descargar

Los artifacts y las releases contienen paquetes completos con `yt-dlp` incluido. Ya no se publican artifacts de solo binario, para evitar ejecutables sin `yt-dlp`:

- Windows: `ytdlpgui-windows-x86_64.zip`
- Linux: `ytdlpgui-linux-x86_64.tar.gz`

Descomprime el paquete y ejecuta `ytdlpgui` o `ytdlpgui.exe`. La app busca `yt-dlp` en este orden:

1. Misma carpeta que el ejecutable.
2. Variable de entorno `PATH`.

## Formatos y ffmpeg

Los formatos de video que unen pista de video y audio, y la conversión a MP3, usan `ffmpeg`. Si `ffmpeg` no está instalado, `yt-dlp` mostrará el error en el registro. El audio M4A descarga únicamente una pista M4A disponible y no requiere conversión; si el sitio no ofrece M4A, la descarga falla con el error correspondiente.

## Compilar

El repositorio compila en GitHub Actions (`.github/workflows/build.yml`) en `ubuntu-latest` y `windows-latest`, con caché de Cargo, artifacts y release automática al subir un tag `v*`. El workflow usa `Cargo.lock` con `--locked`, ejecuta los tests, fija la versión de `yt-dlp` y verifica su SHA-256 antes de empaquetar.

Compilación local de referencia:

```bash
cargo build --release --locked
cargo test --release --locked
```

En Linux hacen falta las dependencias de desarrollo de X11/Wayland indicadas en el workflow. El backend gráfico es `glow` y los diálogos usan `rfd` con `xdg-portal`, sin GTK.

## Releases

```bash
git tag v0.5.1
git push origin v0.5.1
```

El workflow publica los paquetes de Windows y Linux y `SHA256SUMS` en GitHub Releases.

## Estructura

```text
.
├── .github/workflows/build.yml
├── .gitignore
├── assets/fonts
├── Cargo.lock
├── Cargo.toml
├── README.md
└── src
    ├── app.rs
    ├── downloader.rs
    └── main.rs
```

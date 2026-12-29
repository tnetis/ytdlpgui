# ytdlp-gui

Interfaz gráfica minimalista en Rust con **eframe + egui** para descargar video y audio con `yt-dlp`. Todo se ejecuta de forma local, sin telemetría.

## Controles

- URL del video.
- Formato: mejor calidad, video hasta 1080p, video hasta 720p, solo audio M4A o solo audio MP3.
- Carpeta de destino con selector de carpeta y botón para abrirla.
- Botones Descargar y Cancelar.
- Barra de progreso y estado.
- Registro de salida de `yt-dlp` con exportación a `.txt`.
- Los archivos se guardan con el título como nombre: `<titulo>.<extension>`.

## Descargar

Los artifacts y releases incluyen `yt-dlp` junto a la aplicación:

- Windows: `ytdlpgui-windows-x86_64.zip`
- Linux: `ytdlpgui-linux-x86_64.tar.gz`

Descomprime el paquete y ejecuta `ytdlpgui` o `ytdlpgui.exe`. La app busca `yt-dlp` en este orden:

1. Misma carpeta que el ejecutable.
2. Variable de entorno `PATH`.

## Formatos y ffmpeg

Los formatos de video que unen pista de video y audio, y la conversión a MP3, usan `ffmpeg`. Si `ffmpeg` no está instalado, `yt-dlp` mostrará el error en el registro. El audio M4A no requiere conversión.

## Compilar

El repositorio compila en GitHub Actions (`.github/workflows/build.yml`) en `ubuntu-latest` y `windows-latest`, con caché de Cargo, artifacts y release automática al subir un tag `v*`. El workflow usa `Cargo.lock` con `--locked`, fija la versión de `yt-dlp` y verifica su SHA-256 antes de empaquetar.

Compilación local de referencia:

```bash
cargo build --release
```

En Linux hacen falta las dependencias de desarrollo de X11/Wayland indicadas en el workflow. El backend gráfico es `glow` y los diálogos usan `rfd` con `xdg-portal`, sin GTK.

## Releases

```bash
git tag v0.1.0
git push origin v0.1.0
```

El workflow publica los paquetes de Windows y Linux en GitHub Releases.

## Estructura

```text
.
├── .github/workflows/build.yml
├── .gitignore
├── Cargo.toml
├── README.md
└── src
    ├── app.rs
    ├── downloader.rs
    └── main.rs
```

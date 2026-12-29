# ytdlpgui

Interfaz grafica minimalista en Rust con **eframe + egui** para descargar video y audio con `yt-dlp`. Todo se ejecuta de forma local, sin telemetria.

## Controles

- URL del video.
- Formato: mejor calidad, video hasta 1080p, video hasta 720p, solo audio M4A o solo audio MP3.
- Carpeta de destino con selector de carpeta y boton para abrirla.
- Botones Descargar y Cancelar.
- Barra de progreso y estado.
- Registro de salida de `yt-dlp` con exportacion a `.txt`.
- Los archivos se guardan con el titulo como nombre: `<titulo>.<extension>`.

## Descargar

Los artifacts y releases incluyen `yt-dlp` junto a la aplicacion:

- Windows: `ytdlpgui-windows-x86_64.zip`
- Linux: `ytdlpgui-linux-x86_64.tar.gz`

Descomprime el paquete y ejecuta `ytdlpgui` o `ytdlpgui.exe`. La app busca `yt-dlp` en este orden:

1. Misma carpeta que el ejecutable.
2. Variable de entorno `PATH`.

## Formatos y ffmpeg

Los formatos de video que unen pista de video y audio, y la conversion a MP3, usan `ffmpeg`. Si `ffmpeg` no esta instalado, `yt-dlp` mostrara el error en el registro. El audio M4A no requiere conversion.

## Compilar

El repositorio compila en GitHub Actions (`.github/workflows/build.yml`) en `ubuntu-latest` y `windows-latest`, con cache de Cargo, artifacts y release automatica al subir un tag `v*`.

Compilacion local de referencia:

```bash
cargo build --release
```

En Linux hacen falta las dependencias de desarrollo de X11/Wayland indicadas en el workflow. El backend grafico es `glow` y los dialogos usan `rfd` con `xdg-portal`, sin GTK.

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

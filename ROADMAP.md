# Roadmap de ytdlp-gui

Estado de partida: **v0.3.6**.

La app ya descarga video, audio y playlists completas con `yt-dlp`, usa una interfaz oscura con Inter, acento `#b4e356`, menú contextual en los campos de texto, descarga en carpeta temporal, protección contra colisiones, cancelación del árbol de procesos y empaquetado verificado con SHA-256 en Windows y Linux.

Principios que debe conservar cualquier cambio:

- Uso 100% local, sin telemetría ni cuentas.
- Seguro por defecto: sin shell, argumentos separados, URLs validadas, ejecutables verificados.
- Interfaz minimalista y clara, siguiendo las reglas de `unslop-ui`.
- Sin dependencias pesadas nuevas salvo que aporten una mejora clara y medible.
- Windows y Linux como plataformas principales.

Prioridades:

- **P0:** fricción o fallo que afecta al uso diario.
- **P1:** mejora clara de UX o fiabilidad.
- **P2:** función avanzada o ampliación del alcance.
- **P3:** infraestructura, distribución y mantenimiento.

Esfuerzo estimado: **S** (menos de 1 día), **M** (1 a 3 días), **L** (más de 3 días).

---

## 1. Agregar

| Prioridad | Esfuerzo | Función | Problema que resuelve | Propuesta |
|---|---|---|---|---|
| P0 | S | Detección de `ffmpeg` | El usuario elige un formato y solo descubre que falta `ffmpeg` cuando falla la descarga | Comprobar `ffmpeg` en la carpeta del ejecutable y en `PATH`. Mostrar estado y desactivar o marcar los formatos que lo necesitan. Permitir elegir una ruta manual de `ffmpeg` |
| P0 | S | Progreso real para playlists | La barra actual es por archivo y se reinicia en cada elemento; no se sabe cuántos videos faltan | Mostrar `Elemento 2/15`, progreso total aproximado, velocidad y ETA. Parsear `--print before_dl` y `--progress-template` |
| P0 | S | Finalizar con Enter / Ctrl+Enter | Hay que mover el ratón hasta el botón para iniciar la descarga | Iniciar con `Enter` en el campo URL y `Ctrl+Enter` desde cualquier campo. Mantener clic en Descargar |
| P1 | S | Rango de playlist | Activar “playlist completa” descarga siempre todo, aunque el usuario quiera solo una parte | Añadir campos opcionales de rango: desde/hasta, por ejemplo `1-10`, o “máximo N elementos” |
| P1 | S | Historial de descargas | Al cerrar la app se pierde lo descargado y no se puede reintentar ni abrir el archivo | Guardar historial local con URL, título, carpeta, formato, estado y fecha. Botones para abrir archivo/carpeta y reintentar fallos |
| P1 | S | Auto-detectar URL de playlist | El usuario tiene que activar manualmente la casilla si pega una lista | Detectar `list=` o `/playlist` y sugerir activar “Descargar playlist completa” con un aviso, sin activarlo a la fuerza |
| P1 | M | Cola de descargas | Solo se puede descargar una cosa a la vez y hay que esperar | Cola secuencial con estado por elemento, pausar/reanudar, cancelar solo el actual y reintentar fallidos |
| P1 | M | Cookies para contenido privado o con restricción de edad | Algunos videos fallan con “Sign in to confirm your age” o requieren sesión | Opción avanzada para `--cookies-from-browser` (Firefox, Chrome, Edge) o archivo `cookies.txt`. Aviso claro de privacidad y sin guardar credenciales |
| P1 | M | Persistencia de ajustes | Carpeta, formato, playlist, tamaño de ventana y preferencias se reinician en cada apertura | Guardar configuración local en el directorio de configuración del usuario: carpeta, formato, playlist, opciones avanzadas, geometría de ventana y ruta de `yt-dlp`/`ffmpeg` |
| P1 | M | Actualizar `yt-dlp` desde la app | La versión está fijada en el workflow y se queda obsoleta cuando cambian los sitios | Mostrar versión actual y botón “Actualizar yt-dlp”: descargar release oficial, verificar SHA-256, reemplazar de forma atómica y mostrar fecha de versión |
| P2 | S | Abrir archivo o carpeta al terminar | El botón “Abrir carpeta” está siempre disponible, pero no hay acceso directo al último archivo descargado | Botón “Abrir archivo” tras completar una descarga individual; “Abrir carpeta” tras playlist |
| P2 | M | Formatos personalizados | Los presets actuales cubren lo básico, pero no permiten contenedor, códecs, bitrate ni subtítulos | Sección “Avanzado” plegable: formato `-f`, contenedor, calidad de audio, subtítulos, miniatura, metadatos y capítulos |
| P2 | M | Historial/archivo de descargas para evitar duplicados | La colisión de nombres solo evita sobrescribir, pero no recuerda qué videos ya se descargaron | Usar `--download-archive` por carpeta o global, con opción para desactivarlo |
| P2 | M | Plantillas de nombre y organización | Siempre se guarda como `<titulo>.<ext>`; para playlists o colecciones puede quedar desordenado | Selector de plantilla: solo título, título + ID opcional al colisionar, subcarpeta por uploader, subcarpeta por playlist, fecha |
| P2 | M | Reintentos y ajustes de red | Fallos temporales de red obligan a empezar de cero | Opciones: reintentos, timeout, límite de velocidad, descargas concurrentes de fragmentos (`-N`), proxy |
| P2 | M | Más fuentes de audio y video | Faltan formatos frecuentes como OPUS, FLAC, WAV o MKV | Ampliar presets solo si `ffmpeg` está disponible; mostrar el contenedor final Esperado |
| P2 | L | Integración opcional de `gallery-dl` | No se pueden descargar galerías de imágenes de sitios que `yt-dlp` no cubre | Modo “Video / Galería”, detección de URL y opciones de rango/metadatos. Empaquetar `gallery-dl` o detectarlo en `PATH`; el paquete crecería entre 20 y 35 MB |
| P3 | M | Localización español/inglés | La interfaz está solo en español | Archivo de textos por idioma y selector en ajustes; mantener español por defecto |
| P3 | M | Accesibilidad | `accesskit` está desactivado para reducir peso | Activar la feature `accesskit` de eframe y revisar foco, tabulación, nombres accesibles y contraste |
| P3 | L | Firma de código y actualizaciones | SmartScreen puede advertir y no hay actualizaciones automáticas | Firmar los ejecutables de Windows, publicar `SHA256SUMS` ya existente y considerar un actualizador firmado opcional |
| P3 | M | Paquete para macOS | Solo hay builds de Windows y Linux | Añadir job `macos-latest` al workflow si se quiere soporte oficial |

---

## 2. Cambiar

| Prioridad | Esfuerzo | Cambio | Motivo |
|---|---|---|---|
| P0 | S | Convertir el aviso fijo “Video y MP3 requieren ffmpeg.” en un aviso dinámico | Hoy se muestra siempre; debería indicar si `ffmpeg` está instalado y si el formato elegido realmente lo necesita |
| P0 | S | Validación en vivo de la URL | Deshabilitar Descargar cuando la URL esté vacía o inválida y mostrar el error junto al campo, no solo al pulsar |
| P1 | S | Mejorar los mensajes de error de `yt-dlp` | Traducir errores comunes a mensajes claros: video privado, eliminado, restricción de edad, geobloqueo, falta de `ffmpeg`, URL inválida, sin conexión. Conservar el log técnico completo |
| P1 | S | Cambiar la etiqueta “URL del video” por “URL del video o playlist” o una etiqueta más corta equivalente | Ahora también acepta playlists; la etiqueta actual queda incompleta |
| P1 | S | Renombrar el estado mientras hay playlist a “Elemento N de M” | “Descargando (archivo 2)...” no distingue pistas de video/audio de elementos de una lista |
| P1 | S | Hacer que la barra de progreso no retroceda entre video y audio | Hoy se reinicia al empezar la segunda pista; se puede mostrar progreso por etapa o una barra compuesta |
| P1 | M | Reorganizar la tarjeta del formulario | Separar visualmente URL, opciones y destino; mover opciones avanzadas a un panel plegable para mantener la pantalla principal limpia |
| P1 | M | Mejorar el área de registro | Añadir botón Copiar todo, fecha por línea opcional, filtro de warnings y estado final resumido (descargados, fallidos, omitidos) |
| P2 | M | Manejar varias URLs en una sola entrada | Permitir pegar una URL por línea para descargar varios videos o playlists en cola |
| P2 | M | Cambiar el modelo de errores de cancelación | Al cancelar una playlist se borra la carpeta temporal completa, incluyendo elementos ya descargados en ese trabajo. Decidir si conservar lo completado o avisar claramente antes de cancelar |
| P2 | M | Guardar la última carpeta usada como predeterminada | Hoy siempre arranca en `Downloads`; si el usuario elige otra carpeta, debería recordarla |
| P2 | M | Mostrar versión de la app y de `yt-dlp` en la cabecera o ajustes | Facilita reportar problemas y saber si `yt-dlp` está desactualizado |
| P3 | M | Revisar el orden de búsqueda de `yt-dlp` | Actualmente prioriza la carpeta del ejecutable y luego `PATH`; documentar en la UI de dónde se cargó y permitir una ruta manual |
| P3 | S | Homogeneizar textos y estados | Revisar que todos los mensajes usen el mismo nombre para “registro”, “carpeta de destino”, “playlist” y “formato” |

---

## 3. Eliminar o simplificar

| Prioridad | Esfuerzo | Acción | Motivo |
|---|---|---|---|
| P1 | S | Eliminar los artifacts `ytdlpgui-*-binary` si no se van a usar | No incluyen `yt-dlp`; un usuario puede descargarlos y recibir “yt-dlp no encontrado”. Publicar solo paquetes completos reduce confusión |
| P1 | S | Quitar la casilla “Descargar playlist completa” de la vista principal cuando aún no hay URL | Solo mostrarla o destacarla cuando la URL parezca playlist o el usuario abra “Opciones” |
| P1 | S | Simplificar el texto de ayuda de formatos | Reemplazar la línea fija por un tooltip corto junto al selector y un indicador de estado de `ffmpeg` |
| P2 | S | Mover “Limpiar” y “Exportar registro” a un menú “Más” solo si la cabecera se satura | Reduce ruido visual; mantener Exportar registro visible si se usa con frecuencia |
| P2 | S | Evitar líneas vacías decorativas en el registro exportado | El registro debe ser fácil de pegar en un reporte; conservar solo separadores útiles |
| P2 | M | No mostrar estados técnicos internos como “archivo 2” si se puede mostrar “video” / “audio” | El usuario entiende mejor la etapa que el número interno de descarga |
| P3 | S | Revisar dependencias y features de eframe/egui | Mantener solo features usadas (`glow`, `default_fonts`, `x11`, `wayland`) y justificar `arboard`; evaluar si el menú contextual se puede cubrir sin dependencia extra en el futuro |

---

## 4. Fases sugeridas

### Fase 1: pulido de uso diario (P0 y P1 rápidos)

- [ ] Detección de `ffmpeg` y aviso dinámico.
- [ ] Validación de URL en vivo y Enter/Ctrl+Enter para descargar.
- [ ] Progreso `Elemento N/M` y progreso total en playlists.
- [ ] Rango de playlist (`desde`/`hasta` o máximo N).
- [ ] Cookies desde navegador o `cookies.txt`.
- [ ] Persistencia de ajustes y última carpeta.
- [ ] Mensajes de error traducidos y resumen final de la descarga.
- [ ] Etiqueta “URL del video o playlist” y estados por elemento.

### Fase 2: flujo completo de descargas

- [ ] Cola de descargas con pausa, cancelación y reintento.
- [ ] Historial local con abrir archivo, abrir carpeta y reintentar.
- [ ] Actualizador de `yt-dlp` con verificación SHA-256.
- [ ] Archivo de descargas para evitar duplicados.
- [ ] Plantillas de nombre y subcarpetas para playlists.
- [ ] Panel avanzado para formatos, subtítulos, metadatos y opciones de red.

### Fase 3: distribución y calidad

- [ ] Firma Authenticode de los ejecutables de Windows.
- [ ] Build opcional para macOS.
- [ ] Accesibilidad con `accesskit`.
- [ ] Localización español/inglés.
- [ ] Más tests de integración con un `yt-dlp` simulado y pruebas manuales de UI en Windows/Linux.
- [ ] Revisar artifacts publicados y dejar solo paquetes completos.

### Fase 4: ampliación opcional

- [ ] Evaluar integración de `gallery-dl` si hay demanda real.
- [ ] Evaluar formatos adicionales (OPUS, FLAC, MKV) si `ffmpeg` está disponible.
- [ ] Evaluar soporte de descarga concurrente de varios elementos.

---

## 5. Criterios para considerar una función terminada

- Compila en Windows y Linux con `--locked`.
- Pasa los tests existentes y añade tests para la lógica nueva.
- No rompe las reglas de `unslop-ui` ni el diseño oscuro actual.
- No introduce telemetría ni ejecución de shell.
- Tiene manejo de errores visible en la interfaz y en el registro.
- Se prueba al menos en ventana normal y en el tamaño mínimo (640×560).
- Actualiza `README.md` y, si cambia el comportamiento, la versión y el workflow cuando corresponda.

---

## 6. Descartado por ahora

- Reescribir la app en Tauri/Electron: aumentaría peso y consumo sin mejorar el objetivo de app local ligera.
- Cuentas propias, nube o sincronización: contradice el enfoque 100% local.
- Extensiones de navegador o integración profunda con navegadores: fuera de alcance para una utilidad de escritorio.
- Incluir `ffmpeg` por defecto en el paquete: aumentaría bastante el tamaño y la complejidad legal; es mejor detectarlo y permitir configurar su ruta.
- Rastreo de errores remoto: cualquier diagnóstico debe quedarse en el equipo del usuario.

# Hypr Native

Mi escritorio en Hyprland con Waybar, paneles en Rust y una paleta que cambia con el fondo. La barra, el reproductor, las notificaciones y la terminal comparten los colores. Cada pieza se puede consultar por separado.

![Escritorio con Waybar y reproductor](docs/previews/escritorio.webp)



https://github.com/user-attachments/assets/1c0e4bc1-164f-4e31-8d0d-642746a23425



**[Previsualizaciones](docs/PREVIEWS.md) · [Galería de 92 fondos](docs/WALLPAPERS.md) · [Instalación manual](docs/INSTALL.md)**

## Previsualizaciones

### Fondos y colores

![Carrusel de fondos en Hyprland](docs/previews/carrusel.webp)

Al cambiar el fondo se actualizan los acentos de la barra, los paneles y la terminal. En Kitty se conserva la transparencia y la configuración del fondo de la terminal mientras cambian los colores del prompt y los comandos. Los fondos de la colección se pueden abrir a resolución completa desde la [galería](docs/WALLPAPERS.md).

| Paleta violeta | Paleta dorada |
| --- | --- |
| [![Reproductor con paleta violeta](docs/previews/violeta.webp)](docs/previews/violeta.webp) | [![Reproductor con paleta dorada](docs/previews/dorado.webp)](docs/previews/dorado.webp) |

El carrusel de las capturas se basa en [HyprQuickPaper](https://github.com/iamsurjog/hyprquickpaper). El repositorio incluye el [renderizador de la transición](hypr-native/wallpaper-carousel/) y el selector de respaldo con Fuzzel.

### Paneles del escritorio

| Calendario | Menú de sesión |
| --- | --- |
| [![Calendario abierto desde la barra](docs/previews/calendario.webp)](docs/previews/calendario.webp) | [![Menú de sesión](docs/previews/sesion.webp)](docs/previews/sesion.webp) |
| **Volumen** | **Notificaciones** |
| [![Control de volumen vertical](docs/previews/volumen.webp)](docs/previews/volumen.webp) | [![Centro de notificaciones](docs/previews/notificaciones.webp)](docs/previews/notificaciones.webp) |

La [galería de capturas](docs/PREVIEWS.md) también muestra el lanzador y los perfiles de energía.

## Componentes

| Componente | Qué incluye |
| --- | --- |
| [Waybar](hypr-native/waybar/) | Escritorios, reloj, CPU, RAM, disco y GPU AMD y NVIDIA cuando están disponibles. Supervisada con [hypr-native-waybar.service](hypr-native/systemd/user/hypr-native-waybar.service) y sin `nm-applet` en la bandeja. Los iconos usan `ttf-firacode-nerd` y dan acceso a los paneles. |
| [Paneles en Rust](hypr-native/rust-panels/) | Reproductor MPRIS con portada y progreso, calendario, audio, brillo, Wi-Fi, Bluetooth, energía y sesión. |
| [Tema](hypr-native/theme.toml) y [paleta](hypr-native/scripts/palette.py) | Colores, tipografías, transparencia y estilos que comparten los componentes. |
| [SwayNC](config/swaync/) y [enfoque de avisos](hypr-native/scripts/focus-notification.py) | Avisos temporales, historial y acceso a la ventana de origen cuando se puede identificar. |
| [Hyprlock](hypr-native/hyprlock.conf) y [Hypridle](hypr-native/hypridle.conf) | Bloqueo, tiempos de inactividad y control de reposo. |
| [Brillo por monitor](hypr-native/scripts/brightness.py) | Control del panel interno con `brightnessctl` y de monitores externos compatibles mediante DDC/CI. |

## Atajos

| Atajo | Acción |
| --- | --- |
| Super + K | Abrir o cerrar el reproductor |
| Super + F1 / Super + Shift + F1 | Fondo aleatorio / selector de fondos |
| Super + D / Super + M | Mostrar u ocultar C / M |
| Super + Alt + D / Super + Alt + M | Mover la ventana activa a C / M o devolverla |
| Super + Shift + D | Ir al escritorio vacío más cercano y volver con otra pulsación |
| Super + Shift + K | Abrir el centro de notificaciones |
| Print / Super + Shift + S | Captura completa / recorte |

## Instalación y uso por partes

La [guía de instalación manual](docs/INSTALL.md) explica las dependencias, la estructura de archivos, cómo compilar los paneles y cómo aplicar el primer fondo. También indica qué archivos necesitas si solo quieres usar la barra, la paleta o la transición.

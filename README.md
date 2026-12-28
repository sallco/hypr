# Hypr Native

Hyprland con Waybar, paneles en Rust y colores que cambian con el fondo.

![Escritorio con Waybar y reproductor](docs/previews/escritorio.webp)

[Previsualizaciones](docs/PREVIEWS.md) · [Galería de fondos](docs/WALLPAPERS.md) · [Instalación manual](docs/INSTALL.md)

## Componentes

- [Waybar](hypr-native/waybar/) muestra escritorios, CPU, AMD, NVIDIA, RAM, disco y controles rápidos.
- [Paneles en Rust](hypr-native/rust-panels/) para música, calendario, audio, brillo, red, Bluetooth y sesión.
- [Tema](hypr-native/theme.toml) y [transición](hypr-native/wallpaper-carousel/) para cambiar de fondo y aplicar su paleta a la barra, los paneles y Kitty.
- [Notificaciones](config/swaync/), [bloqueo](hypr-native/hyprlock.conf) y [brillo por monitor](hypr-native/scripts/brightness.py).

![Carrusel de fondos](docs/previews/carrusel.webp)

El carrusel de las capturas se basa en [HyprQuickPaper](https://github.com/iamsurjog/hyprquickpaper). Aquí están el renderizador de la transición y el selector de respaldo con Fuzzel.

## Atajos

| Atajo | Acción |
| --- | --- |
| Super + K | Reproductor |
| Super + Shift + F1 | Selector de fondos |
| Super + D / Super + M | Mostrar C / M |
| Super + Shift + D | Mostrar el escritorio vacío más cercano y regresar |
| Super + Shift + K | Centro de notificaciones |

La guía de [instalación manual](docs/INSTALL.md) incluye las dependencias y cómo usar cada componente por separado.

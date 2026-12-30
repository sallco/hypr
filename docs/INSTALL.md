# Instalación manual

[Volver al README](../README.md) · [Galería de fondos](WALLPAPERS.md)

Las rutas de esta guía usan `~/.config` y `~/.local/state`. La configuración Lua se validó con Hyprland 0.57.2. Los nombres de paquetes siguientes son una referencia para Arch y EndeavourOS.

### 1. Dependencias

- Sesión y escritorio: `hyprland`, `hyprpaper`, `hypridle`, `hyprlock`, `waybar`, `swaync`, `fuzzel`, `kitty`, `jq`, `libnotify`, `xdg-user-dirs`, `python`, `python-pillow` y `python-gobject`.
- Paneles Rust: `rust`, `base-devel`, `gtk4` y `gtk4-layer-shell`. El respaldo Python usa `gtk3` y `gtk-layer-shell`.
- Controles: `playerctl` para MPRIS, `libpulse` y una sesión de audio PipeWire/PulseAudio, `brightnessctl` para el panel interno, `ddcutil` para DDC/CI, NetworkManager para Wi‑Fi, BlueZ para Bluetooth y `power-profiles-daemon` si tu equipo ofrece perfiles compatibles.
- Fuentes de referencia: `ttf-cascadia-code-nerd` (CaskaydiaCove Nerd Font), `ttf-firacode-nerd` (FiraCode Nerd Font) y Noto Sans. Si falta `ttf-firacode-nerd`, `fontconfig` puede resolver `U+F001`, `U+F028` y `U+F011` en `Courier New` (iconos diminutos o incorrectos en Waybar). Puedes sustituirlas en [theme.toml](../hypr-native/theme.toml).
- Extras: Quickshell para la transición, `grim`, `slurp`, `hyprpicker` y Satty o Swappy para capturas. Para la bandeja puedes usar `blueman-applet` si lo tienes instalado (`nm-applet` está excluido en el módulo `tray` porque `network` ya muestra el estado de red).

### 2. Archivos

Clona el repositorio con acceso a GitHub. Conserva una copia de tus configuraciones actuales y compara cualquier archivo existente antes de sustituirlo.

```sh
git clone git@github.com:sallco/hypr.git
cd hypr
mkdir -p ~/.config/hypr-native
cp -a -n hypr-native/. ~/.config/hypr-native/
```

Copia o integra los archivos de [config/hypr](../config/hypr/) y [config/swaync](../config/swaync/) en `~/.config/hypr/` y `~/.config/swaync/`, respectivamente. El archivo `hyprland.lua` de la carpeta `hypr` delega en `hypr-native/hyprland.lua`. Kitty es opcional. Puedes integrar [su configuración](../config/kitty/) y enlazar [la extensión de notificaciones](../hypr-native/integrations/kitty/) como `~/.config/kitty/notifications.py`.

Si tienes ajustes de monitor o necesidades particulares, crea `~/.config/hypr-native/hyprland-local.lua`. Usa [hypr-vars.lua](../hypr-native/hypr-vars.lua) para tus valores y [hypr-user.lua](../hypr-native/hypr-user.lua) para tus atajos.

### 3. Paneles y servicios

```sh
cd ~/.config/hypr-native/rust-panels
cargo build --locked --release --bin hypr-native-panels
install -Dm755 target/release/hypr-native-panels ~/.local/bin/hypr-native-panels
mkdir -p ~/.config/systemd/user
cp -n ../systemd/user/*.service ../systemd/user/*.socket ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now hypr-native-brightness.socket
```

Si instalaste SwayNC, inicia o recarga su servicio de usuario dentro de Hyprland. Su [ajuste opcional de desenfoque](../config/systemd/user/swaync.service.d/) va en `~/.config/systemd/user/swaync.service.d/`. [hypr-native-waybar.service](../hypr-native/systemd/user/hypr-native-waybar.service) supervisa Waybar (`Restart=on-failure`) y guarda sus logs en `journalctl --user -u hypr-native-waybar.service`; el arranque y `scripts/desktop bar restart` lo usan cuando está instalado y conservan el arranque directo como respaldo. El servicio de micrófono por cable es opcional. Revisa primero qué puertos expone tu equipo.

### 4. Primer fondo

Usa un archivo de imagen que tengas a mano. El primer comando genera los colores aunque todavía estés preparando la sesión. El segundo aplica el fondo desde Hyprland.

```sh
~/.config/hypr-native/scripts/desktop wallpaper --theme-only "/ruta/a/fondo.jpg"
~/.config/hypr-native/scripts/desktop wallpaper "/ruta/a/fondo.jpg"
```

Para el selector y el fondo aleatorio, copia los [fondos del repo](../wallpapers/) a la carpeta `Wallpapers` dentro de tu carpeta XDG de imágenes, o define `HYPR_NATIVE_WALLPAPERS` para tu sesión. La integración de luces ASUS se activa si ya tienes un ejecutable compatible en `~/.local/bin/sync-asus-aura-theme`.

## Atajos

| Atajo | Acción |
| --- | --- |
| `Super+K` | Reproductor |
| `Super+F1` / `Super+Shift+F1` | Fondo aleatorio / selector |
| `Super+D` / `Super+M` | Mostrar u ocultar C o M |
| `Super+Alt+D` / `Super+Alt+M` | Mover la ventana activa a C o M, o devolverla al escritorio normal |
| `Super+Shift+D` | Ir al escritorio vacío más cercano y regresar con otra pulsación |
| `Super+Shift+K` | Centro de notificaciones |
| `Print` / `Super+Shift+S` | Captura completa / recorte |

Puedes abrir el calendario pulsando el reloj y los menús de sonido, brillo, red o Bluetooth desde sus indicadores.

## Tomar solo un componente

- **Waybar:** copia [la configuración y las hojas de estilo](../hypr-native/waybar/). El [generador](../hypr-native/scripts/waybar-levels.py) importa los estilos con rutas absolutas (sin esquema `file://`, para que el vigilante de Waybar también los siga) y crea las barras de nivel. La exclusión de `nm-applet` se define en `tray.icons` dentro de `modules.jsonc`. Cambia los comandos de clic si usas otros paneles.
- **Paleta:** [`palette.py`](../hypr-native/scripts/palette.py) recibe una imagen y un directorio de salida. [`theme.toml`](../hypr-native/theme.toml) define fuentes, opacidad y bordes.
- **Transición:** [`transition.qml`](../hypr-native/wallpaper-carousel/transition.qml) expone `wallpaper.setWallpaper` por IPC de Quickshell. El [adaptador](../hypr-native/wallpaper-carousel/select.sh) vuelve a generar la paleta al terminar. Puedes sustituir ese adaptador si tienes otro generador de tema.
- **Paneles:** el [servicio de usuario](../hypr-native/systemd/user/hypr-native-panels.service) registra `local.hyprnative.panels`. La acción `toggle` abre el panel nombrado, por ejemplo `gapplication action local.hyprnative.panels toggle "'calendar'"`.

Cuando ajustes un componente, comprueba la configuración con `hyprctl configerrors` y consulta el servicio correspondiente con `journalctl --user`. Para cambios de color, comprueba una aplicación abierta y una nueva. Para brillo externo, prueba el control en la pantalla enfocada y confirma que el indicador de cada barra sigue su propia salida.

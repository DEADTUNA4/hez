// Hezflix for Linux.
//
// Requires the WebKitGTK development packages:
//   Debian/Ubuntu : sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev build-essential
//   Fedora        : sudo dnf install webkit2gtk4.1-devel gtk3-devel
//
// Child webviews on Linux only work under X11 (see wry's `build_as_child`
// notes). On Wayland, run with `GDK_BACKEND=x11` until the GTK `Fixed`
// container path is implemented.
//
// Ad blocking: `FilterService::webkit_rules_json()` returns a rule list in the
// format `WebKitUserContentFilterStore` expects, so the same JSON that feeds
// macOS feeds WebKitGTK.

use hez_core::host::{self, Launch};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    host::run(Launch {
        title: "Hezflix",
        width: 1240.0,
        height: 800.0,
        platform: "linux",
        extensions_dir: None,
    })
}

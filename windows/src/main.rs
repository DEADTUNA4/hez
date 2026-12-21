// Hezflix for Windows.
//
// Everything interesting lives in `hez_core::host`; this binary only picks the
// platform defaults: window size, the platform label the shell UI uses for its
// titlebar layout, and where unpacked extensions (uBO Lite) are found.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use hez_core::host::{self, Launch};
use hez_core::paths;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    host::run(Launch {
        title: "Hez",
        width: 1280.0,
        height: 820.0,
        platform: "windows",
        extensions_dir: paths::find_extensions_dir(),
    })
}

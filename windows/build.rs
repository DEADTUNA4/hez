use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let rc_file = manifest_dir.join("hezflix.rc");
    let ico_file = manifest_dir.join("../assets/icons/hezflix.ico");
    let manifest_file = manifest_dir.join("hezflix.manifest");

    println!("cargo:rerun-if-changed={}", rc_file.display());
    println!("cargo:rerun-if-changed={}", ico_file.display());
    println!("cargo:rerun-if-changed={}", manifest_file.display());

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "gnu" {
        let obj = out_dir.join("hezflix_res.o");
        let status = Command::new("windres")
            .args([
                "-I",
                manifest_dir.to_str().unwrap(),
                "-i",
                rc_file.to_str().unwrap(),
                "-o",
                obj.to_str().unwrap(),
                "-O",
                "coff",
            ])
            .status();
        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg-bins={}", obj.display());
            }
            Ok(s) => panic!("windres failed with status {s}"),
            Err(e) => println!("cargo:warning=windres not available ({e}); exe icon skipped"),
        }
    } else if target_env == "msvc" {
        let res = out_dir.join("hezflix.res");
        let status = Command::new("rc")
            .args([
                "/nologo",
                "/fo",
                res.to_str().unwrap(),
                rc_file.to_str().unwrap(),
            ])
            .status();
        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg-bins={}", res.display());
            }
            Ok(s) => panic!("rc.exe failed with status {s}"),
            Err(e) => println!("cargo:warning=rc.exe not available ({e}); exe icon skipped"),
        }
    }
}

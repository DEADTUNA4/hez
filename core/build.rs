fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("core/ has a parent")
        .to_path_buf();

    let cpp = root.join("native/hezfilter/src/hezfilter.cpp");
    let header_dir = root.join("native/hezfilter/include");

    println!("cargo:rerun-if-changed={}", cpp.display());
    println!("cargo:rerun-if-changed={}", header_dir.display());

    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file(&cpp)
        .include(&header_dir)
        .warnings(false)
        .compile("hezfilter");
}

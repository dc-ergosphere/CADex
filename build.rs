use std::{env, fs::File, io::BufReader, path::PathBuf};

fn main() {
    // Unoptimized clap command construction exceeds the MSVC executable's
    // default 1 MiB main-thread reserve before it can print even --help.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
        && env::var("OPT_LEVEL").as_deref() == Ok("0")
    {
        println!("cargo:rustc-link-arg-bin=cadex=/STACK:8388608");
    }
    const ARCHIVE: &str = "native/occt-8.0.1-headers.tar.xz";
    println!("cargo:rerun-if-changed=native/check_solid.cpp");
    println!("cargo:rerun-if-changed=native/helical_thread.cpp");
    println!("cargo:rerun-if-changed=native/section.cpp");
    println!("cargo:rerun-if-changed=native/hole_topology.cpp");
    println!("cargo:rerun-if-changed=native/datum_ray.cpp");
    println!("cargo:rerun-if-changed=native/material_line.cpp");
    println!("cargo:rerun-if-changed=native/surface_deviation.cpp");
    println!("cargo:rerun-if-changed=native/bridge.hxx");
    println!("cargo:rerun-if-changed=native/step_trim.cpp");
    println!("cargo:rerun-if-changed=native/step_trim.hxx");
    for file in [
        "native/step_repair.cpp",
        "native/step_repair_verify.cpp",
        "native/step_repair_curves.cpp",
        "native/step_repair.hxx",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
    println!("cargo:rerun-if-changed={ARCHIVE}");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("occt-headers");
    let input = BufReader::new(File::open(ARCHIVE).expect("Missing pinned OCCT headers"));
    let stream = lzma_rust2::XzReader::new(input, true);
    let mut archive = tar::Archive::new(stream);
    // The reproducible source archive uses Unix epoch mtimes. exFAT cannot
    // represent those dates, and the compiler only needs the file contents.
    archive.set_preserve_mtime(false);
    archive
        .unpack(&out)
        .expect("Extracting pinned OCCT headers");

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .include(out.join("inc"))
        .files([
            "native/check_solid.cpp",
            "native/helical_thread.cpp",
            "native/section.cpp",
            "native/hole_topology.cpp",
            "native/datum_ray.cpp",
            "native/material_line.cpp",
            "native/surface_deviation.cpp",
            "native/step_trim.cpp",
            "native/step_repair.cpp",
            "native/step_repair_verify.cpp",
            "native/step_repair_curves.cpp",
        ]);
    if build.get_compiler().is_like_msvc() {
        build
            .flag("/EHsc")
            .flag("/utf-8")
            .define("_USE_STD_VECTOR_ALGORITHMS", "0");
    }
    build.compile("cadex_solid_check");
}

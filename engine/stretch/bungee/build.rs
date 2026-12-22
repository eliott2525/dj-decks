use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let bungee = manifest.join("vendor/bungee");
    let pffft = manifest.join("vendor/pffft");
    let eigen = manifest.join("vendor/eigen");
    let shim = manifest.join("cpp/shim.cpp");

    // Re-run only if C/C++ sources or build script change.
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=cpp/shim.cpp");
    println!("cargo:rerun-if-changed=vendor/bungee");
    println!("cargo:rerun-if-changed=vendor/pffft");

    // PFFFT is plain C, compiled separately with its own flags.
    cc::Build::new()
        .file(pffft.join("pffft.c"))
        .include(&pffft)
        .warnings(false)
        .flag_if_supported("-ffast-math")
        .flag_if_supported("-fno-finite-math-only")
        .compile("bungee_pffft");

    let bungee_sources = [
        "Assert.cpp",
        "Fourier.cpp",
        "Grain.cpp",
        "Grains.cpp",
        "Input.cpp",
        "Instrumentation.cpp",
        "Output.cpp",
        "Partials.cpp",
        "Stretch.cpp",
        "Stretcher.cpp",
        "Synthesis.cpp",
        "Timing.cpp",
        "Window.cpp",
        "version.cpp",
    ];

    let mut cxx = cc::Build::new();
    cxx.cpp(true)
        .std("c++20")
        .include(&bungee)
        .include(bungee.join("src"))
        .include(&eigen)
        .include(&pffft)
        .define("BUNGEE_SELF_TEST", Some("0"))
        .define("BUNGEE_NO_LOG", Some("1"))
        .define("BUNGEE_VERSION", Some("\"2.4.43\""))
        .define("eigen_assert", Some("BUNGEE_ASSERT1"))
        .define("EIGEN_DONT_PARALLELIZE", Some("1"))
        .warnings(false)
        // Bungee's Phase.h relies on wrapping signed integer overflow.
        .flag_if_supported("-fwrapv");

    for src in bungee_sources {
        cxx.file(bungee.join("src").join(src));
    }
    cxx.file(&shim);

    cxx.compile("bungee_core");
}

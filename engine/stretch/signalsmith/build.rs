fn main() {
    let headers = [
        "cpp/shim.h",
        "cpp/shim.cpp",
        "vendor/signalsmith-stretch/signalsmith-stretch.h",
        "vendor/signalsmith-linear/stft.h",
        "vendor/signalsmith-linear/fft.h",
    ];
    for path in headers {
        println!("cargo:rerun-if-changed={path}");
    }

    cc::Build::new()
        .cpp(true)
        .std("c++11")
        .flag_if_supported("-fno-math-errno")
        .flag_if_supported("-fno-trapping-math")
        .flag_if_supported("-ffp-contract=fast")
        .flag_if_supported("-funroll-loops")
        .include("vendor")
        .include("vendor/signalsmith-stretch")
        .file("cpp/shim.cpp")
        .compile("signalsmith_stretch_shim");
}

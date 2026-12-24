use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=native");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "macos" {
        return;
    }
    let mut compiler = cc::Build::new();
    compiler.file("native/window.m").flags(["-fobjc-arc", "-fblocks", "-Wno-undeclared-selector"]);
    if !cfg!(target_os = "macos") {
        compiler.compiler("clang").define("DECKS_CROSS", None).flag("-mmacosx-version-min=13.0");
        let out = env::var_os("OUT_DIR").unwrap();
        cross_links(Path::new(&out));
    }
    compiler.compile("window");
    println!("cargo:rustc-link-lib=objc");
    for name in ["AppKit", "WebKit", "Foundation", "CoreFoundation"] {
        println!("cargo:rustc-link-lib=framework={name}");
    }
}

// Zig supplies libSystem. For the other dynamic libraries the cross-linker only needs
// the install names and the symbols we import. The actual implementations are in macOS.
fn cross_links(out: &Path) {
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=framework={}", out.display());
    let stub = |path: &Path, install: &str, symbols: &[String]| {
        let exports = symbols.iter().map(|name| format!("'{name}'")).collect::<Vec<_>>().join(", ");
        let text = format!(
            "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\ninstall-name: '{install}'\nexports:\n  - targets: [ arm64-macos ]\n    symbols: [ {exports} ]\n...\n"
        );
        fs::write(path, text).unwrap();
    };
    for (name, version, classes) in [
        ("AppKit", "C", "NSApplication NSMenu NSMenuItem NSOpenPanel NSWindow"),
        ("WebKit", "A", "WKWebView WKWebViewConfiguration WKWebsiteDataStore"),
        ("Foundation", "C", "NSObject NSString NSBundle"),
        ("CoreFoundation", "A", ""),
    ] {
        let mut symbols: Vec<_> = classes.split_whitespace().map(|class| format!("_OBJC_CLASS_$_{class}")).collect();
        if name == "Foundation" {
            symbols.push("_OBJC_METACLASS_$_NSObject".into());
        }
        if name == "CoreFoundation" {
            symbols.push("___CFConstantStringClassReference".into());
        }
        let folder = out.join(format!("{name}.framework"));
        fs::create_dir_all(&folder).unwrap();
        stub(
            &folder.join(format!("{name}.tbd")),
            &format!("/System/Library/Frameworks/{name}.framework/Versions/{version}/{name}"),
            &symbols,
        );
    }
    let runtime = "_objc_empty_cache objc_alloc objc_alloc_init objc_allocWithZone objc_msgSend objc_msgSendSuper2
        objc_autoreleasePoolPush objc_autoreleasePoolPop objc_autoreleaseReturnValue objc_retainAutoreleaseReturnValue
        objc_retainAutoreleasedReturnValue objc_retainAutorelease objc_retainBlock objc_retain objc_release
        objc_storeStrong objc_getProperty objc_setProperty_nonatomic objc_setProperty_atomic objc_setProperty
        objc_opt_class objc_opt_isKindOfClass objc_opt_new objc_opt_self objc_claimAutoreleasedReturnValue
        objc_unsafeClaimAutoreleasedReturnValue __objc_personality_v0";
    let symbols: Vec<_> = runtime.split_whitespace().map(|s| format!("_{s}")).collect();
    stub(&out.join("libobjc.tbd"), "/usr/lib/libobjc.A.dylib", &symbols);
}

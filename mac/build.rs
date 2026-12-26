use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=native");
    let system = env::var("CARGO_CFG_TARGET_OS").unwrap();
    if system == "linux" {
        // For the tests alone, which have a pretend CoreAudio. The program itself never calls it, so it isn't in there.
        let mut compiler = cc::Build::new();
        compiler.file("native/sound.c").define("DECKS_CROSS", None).flags(["-std=c11", "-Wno-multichar"]);
        compiler.compile("sound");
    }
    if system != "macos" {
        return;
    }
    let cross = !cfg!(target_os = "macos");
    let compile = |file: &str, flags: &[&str], name: &str| {
        let mut compiler = cc::Build::new();
        compiler.file(file).flags(flags);
        if cross {
            compiler.compiler("clang").define("DECKS_CROSS", None).flag("-mmacosx-version-min=13.0");
        }
        compiler.compile(name);
    };
    compile("native/window.m", &["-fobjc-arc", "-fblocks", "-Wno-undeclared-selector"], "window");
    compile("native/drop.m", &["-fobjc-arc", "-fblocks"], "drop");
    compile("native/sound.c", &["-std=c11"], "sound");
    if cross {
        let out = env::var_os("OUT_DIR").unwrap();
        cross_links(Path::new(&out));
    }
    println!("cargo:rustc-link-lib=objc");
    for name in ["AppKit", "WebKit", "Foundation", "CoreFoundation", "CoreAudio", "AudioToolbox"] {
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
    for (name, version, classes, functions) in [
        ("AppKit", "C", "NSApplication NSEvent NSMenu NSMenuItem NSOpenPanel NSScreen NSToolbar NSWindow", ""),
        ("WebKit", "A", "WKWebView WKWebViewConfiguration WKWebsiteDataStore WKContentWorld WKUserScript", ""),
        ("Foundation", "C", "NSString NSBundle NSFileManager NSURL NSUserDefaults", ""),
        ("CoreFoundation", "A", "", "__CFConstantStringClassReference CFRelease CFStringGetCString"),
        (
            "CoreAudio",
            "A",
            "",
            "AudioObjectGetPropertyData AudioObjectSetPropertyData AudioObjectAddPropertyListener
                AudioObjectRemovePropertyListener",
        ),
        (
            "AudioToolbox",
            "A",
            "",
            "AudioComponentFindNext AudioComponentInstanceNew AudioComponentInstanceDispose AudioUnitSetProperty
                AudioUnitInitialize AudioUnitUninitialize AudioOutputUnitStart AudioOutputUnitStop",
        ),
    ] {
        let mut symbols: Vec<_> = classes.split_whitespace().map(|class| format!("_OBJC_CLASS_$_{class}")).collect();
        symbols.extend(functions.split_whitespace().map(|function| format!("_{function}")));
        // The view of drop.m is a WKWebView itself, and it handles lists of files. The window is one of our own too.
        let more = match name {
            "AppKit" => "NSPasteboardTypeFileURL OBJC_METACLASS_$_NSWindow",
            "WebKit" => "OBJC_METACLASS_$_WKWebView",
            "CoreFoundation" => "OBJC_CLASS_$_NSArray OBJC_CLASS_$_NSMutableArray",
            _ => "",
        };
        symbols.extend(more.split_whitespace().map(|symbol| format!("_{symbol}")));
        let folder = out.join(format!("{name}.framework"));
        fs::create_dir_all(&folder).unwrap();
        stub(
            &folder.join(format!("{name}.tbd")),
            &format!("/System/Library/Frameworks/{name}.framework/Versions/{version}/{name}"),
            &symbols,
        );
    }
    let runtime = "OBJC_CLASS_$_NSObject OBJC_METACLASS_$_NSObject _objc_empty_cache objc_alloc objc_alloc_init objc_allocWithZone objc_msgSend objc_msgSendSuper2
        objc_autoreleasePoolPush objc_autoreleasePoolPop objc_autoreleaseReturnValue objc_retainAutoreleaseReturnValue
        objc_retainAutoreleasedReturnValue objc_retainAutorelease objc_retainBlock objc_retain objc_release
        objc_storeStrong objc_getProperty objc_setProperty_nonatomic objc_setProperty_atomic objc_setProperty
        objc_opt_class objc_opt_isKindOfClass objc_opt_new objc_opt_self objc_claimAutoreleasedReturnValue
        objc_unsafeClaimAutoreleasedReturnValue __objc_personality_v0";
    let symbols: Vec<_> = runtime.split_whitespace().map(|s| format!("_{s}")).collect();
    stub(&out.join("libobjc.tbd"), "/usr/lib/libobjc.A.dylib", &symbols);
}

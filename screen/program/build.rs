//! Lets Linux build the program for a Mac. Zig knows only the main library of macOS. For the others a linker needs their
//! names and what we use of them: the real ones are on each Mac. On a Mac itself, nothing here is used.
use std::{env, fs, path::Path};

/// The framework, the letter of its version, and what we use of it. Its classes are looked up by name when it runs.
const FRAMEWORKS: &[(&str, &str, &str)] = &[
    (
        "AppKit",
        "C",
        "NSAppKitVersionNumber NSAppearanceNameAqua NSFilenamesPboardType NSViewFrameDidChangeNotification",
    ),
    ("Foundation", "C", "NSKeyValueChangeNewKey NSKeyValueChangeOldKey"),
    (
        "CoreFoundation",
        "A",
        "CFAbsoluteTimeGetCurrent CFDataGetBytePtr CFRelease CFRetain CFRunLoopAddObserver CFRunLoopAddSource
         CFRunLoopAddTimer CFRunLoopGetMain CFRunLoopObserverCreate CFRunLoopPerformBlock CFRunLoopSourceCreate
         CFRunLoopSourceSignal CFRunLoopTimerCreate CFRunLoopTimerInvalidate CFRunLoopTimerSetNextFireDate
         CFRunLoopWakeUp CFStringGetBytes CFStringGetLength CFUUIDGetUUIDBytes kCFRunLoopCommonModes
         kCFRunLoopDefaultMode",
    ),
    (
        "CoreGraphics",
        "A",
        "CGAcquireDisplayFadeReservation CGColorSpaceCreateDeviceRGB CGDataProviderCreateWithData CGDisplayBounds
         CGDisplayCapture CGDisplayCopyDisplayMode CGDisplayFade CGDisplayModeGetRefreshRate CGDisplayModeRelease
         CGDisplayModeRetain CGDisplayModelNumber CGDisplayPixelsHigh CGDisplayPixelsWide CGDisplayRelease
         CGDisplaySetDisplayMode CGGetActiveDisplayList CGImageCreate CGMainDisplayID
         CGReleaseDisplayFadeReservation CGRestorePermanentDisplayConfiguration CGSMainConnectionID
         CGSSetWindowBackgroundBlurRadius CGShieldingWindowLevel",
    ),
    ("ApplicationServices", "A", "CGDisplayCreateUUIDFromDisplayID CGDisplayGetDisplayIDFromUUID"),
    ("QuartzCore", "A", "kCAGravityTopLeft"),
    (
        "CoreVideo",
        "A",
        "CVDisplayLinkCreateWithCGDisplay CVDisplayLinkGetNominalOutputVideoRefreshPeriod CVDisplayLinkRelease
         CVDisplayLinkSetCurrentCGDisplay CVDisplayLinkSetOutputCallback CVDisplayLinkStart CVDisplayLinkStop",
    ),
    (
        "Carbon",
        "A",
        "LMGetKbdType TISCopyCurrentKeyboardLayoutInputSource TISGetInputSourceProperty
         kTISPropertyUnicodeKeyLayoutData",
    ),
    ("CoreServices", "A", "UCKeyTranslate"),
    (
        "CoreAudio",
        "A",
        "AudioHardwareDestroyAggregateDevice AudioObjectAddPropertyListener
         AudioObjectGetPropertyData AudioObjectGetPropertyDataSize AudioObjectRemovePropertyListener
         AudioObjectSetPropertyData",
    ),
    (
        "AudioToolbox",
        "A",
        "AudioComponentFindNext AudioComponentInstanceDispose AudioComponentInstanceNew AudioOutputUnitStart
         AudioOutputUnitStop AudioUnitGetProperty AudioUnitInitialize AudioUnitSetProperty AudioUnitUninitialize",
    ),
    ("UniformTypeIdentifiers", "A", ""),
];
const RUNTIME: &str =
    "class_addIvar class_addMethod class_addProtocol class_getInstanceMethod class_getInstanceVariable class_getName
    class_isMetaClass ivar_getOffset method_getImplementation method_setImplementation objc_alloc
    objc_allocateClassPair objc_autoreleasePoolPop objc_autoreleasePoolPush objc_autoreleaseReturnValue
    objc_destroyWeak objc_disposeClassPair objc_getClass objc_getProtocol objc_initWeak objc_loadWeakRetained
    objc_msgSend objc_msgSendSuper objc_registerClassPair objc_release objc_retain
    objc_retainAutoreleasedReturnValue object_getClass protocol_getName sel_getName sel_registerName";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let is_mac = env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "macos");
    if !is_mac || cfg!(target_os = "macos") {
        return;
    }
    let Some(out) = env::var_os("OUT_DIR") else {
        return;
    };
    let out = Path::new(&out);
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=framework={}", out.display());
    for (name, version, used) in FRAMEWORKS {
        let folder = out.join(format!("{name}.framework"));
        fs::create_dir_all(&folder).expect("the folder of the build can be written");
        let install = format!("/System/Library/Frameworks/{name}.framework/Versions/{version}/{name}");
        stub(&folder.join(format!("{name}.tbd")), &install, used);
    }
    stub(&out.join("libobjc.tbd"), "/usr/lib/libobjc.A.dylib", RUNTIME);
    // winit asks Carbon for it, and it is a part of this one.
    println!("cargo:rustc-link-lib=framework=CoreServices");
}

fn stub(path: &Path, install: &str, used: &str) {
    let exports = used.split_whitespace().map(|name| format!("'_{name}'")).collect::<Vec<_>>().join(", ");
    let text = format!(
        "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\ninstall-name: '{install}'\nexports:\n  - targets: [ arm64-macos ]\n    symbols: [ {exports} ]\n...\n"
    );
    fs::write(path, text).expect("the folder of the build can be written");
}

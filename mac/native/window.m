// The only Mac-specific part. The page can ask for a picker, never supply its own path.
#ifdef DECKS_CROSS
#import "apple.h"
#else
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#endif
#import "drop.h"

extern void decks_interrupt(void);
extern void decks_request(const char *json, const char *selectedFolder);

@interface Decks : NSObject <NSApplicationDelegate, NSWindowDelegate, WKScriptMessageHandler, WKNavigationDelegate>
@property(strong) NSWindow *window;
@property(strong) WKWebView *web;
@property(strong) NSURL *page;
@end

static Decks *app;

@implementation Decks
- (void)receive:(NSString *)script {
    [self.web evaluateJavaScript:script completionHandler:nil];
}

- (void)userContentController:(WKUserContentController *)controller
      didReceiveScriptMessage:(WKScriptMessage *)message {
    if (!message.frameInfo.isMainFrame || ![message.frameInfo.request.URL isEqual:self.page]
        || ![message.body isKindOfClass:[NSString class]]) return;
    if ([message.name isEqualToString:@"choose"]) return decks_choose(self.window, message.body);
    NSString *json = message.body;
    BOOL export = [message.name isEqualToString:@"exportTo"];
    if (export || [message.name isEqualToString:@"choose"]) {
        NSOpenPanel *panel = [NSOpenPanel openPanel];
        panel.canChooseDirectories = YES;
        panel.canChooseFiles = NO;
        panel.allowsMultipleSelection = NO;
        panel.canCreateDirectories = export;
        panel.prompt = export ? @"Choose" : @"Add Folder";
        panel.message = export ? @"Choose where Decks may create a new folder, or choose an earlier export to bring it up to date."
                               : @"Choose a folder of music to analyse on this Mac.";
        [panel beginSheetModalForWindow:self.window completionHandler:^(NSModalResponse result) {
            decks_request(json.UTF8String, result == NSModalResponseOK ? panel.URL.path.UTF8String : NULL);
        }];
    } else {
        decks_request(json.UTF8String, NULL);
    }
}

- (void)webView:(WKWebView *)web decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))answer {
    answer([action.request.URL isEqual:self.page] ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (void)webViewWebContentProcessDidTerminate:(WKWebView *)web {
    decks_interrupt();
    [web reload];
}

- (void)open:(id)sender { [self receive:@"window.dispatchEvent(new Event('decks-open'))"]; }
- (void)find:(id)sender { [self receive:@"window.dispatchEvent(new Event('decks-find'))"]; }
- (void)undoEdit:(id)sender {
    [self receive:@"if (document.activeElement.matches('input,textarea,[contenteditable]')) "
                  @"document.execCommand('undo'); else window.dispatchEvent(new Event('decks-undo'))"];
}

- (NSMenu *)submenu:(NSString *)title {
    NSMenu *menu = [[NSMenu alloc] initWithTitle:title];
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:title action:NULL keyEquivalent:@""];
    item.submenu = menu;
    [NSApplication.sharedApplication.mainMenu addItem:item];
    return menu;
}

- (void)menus {
    NSApplication.sharedApplication.mainMenu = [[NSMenu alloc] initWithTitle:@""];
    NSMenu *main = [self submenu:@"Decks"];
    [main addItemWithTitle:@"About Decks" action:@selector(orderFrontStandardAboutPanel:) keyEquivalent:@""];
    [main addItem:NSMenuItem.separatorItem];
    [main addItemWithTitle:@"Hide Decks" action:@selector(hide:) keyEquivalent:@"h"];
    [main addItemWithTitle:@"Quit Decks" action:@selector(terminate:) keyEquivalent:@"q"];
    NSMenu *file = [self submenu:@"File"];
    [file addItemWithTitle:@"Add Folder…" action:@selector(open:) keyEquivalent:@"o"].target = self;
    [file addItemWithTitle:@"Close" action:@selector(performClose:) keyEquivalent:@"w"];
    NSMenu *edit = [self submenu:@"Edit"];
    [edit addItemWithTitle:@"Undo" action:@selector(undoEdit:) keyEquivalent:@"z"].target = self;
    [edit addItem:NSMenuItem.separatorItem];
    [edit addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
    [edit addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [edit addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [edit addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    [edit addItemWithTitle:@"Find" action:@selector(find:) keyEquivalent:@"f"].target = self;
    NSMenu *window = [self submenu:@"Window"];
    [window addItemWithTitle:@"Minimize" action:@selector(performMiniaturize:) keyEquivalent:@"m"];
    [window addItemWithTitle:@"Zoom" action:@selector(performZoom:) keyEquivalent:@""];
    NSApplication.sharedApplication.windowsMenu = window;
}

- (void)applicationDidFinishLaunching:(NSNotification *)note {
    [self menus];
    NSURL *ui = [NSBundle.mainBundle.resourceURL URLByAppendingPathComponent:@"ui" isDirectory:YES];
    // The bundle gives a relative address. WebKit asks with the absolute one, and the two never count as equal.
    self.page = [ui URLByAppendingPathComponent:@"index.html" isDirectory:NO].absoluteURL;
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    [config.userContentController addScriptMessageHandler:self name:@"choose"];
    [config.userContentController addScriptMessageHandler:self name:@"exportTo"];
    [config.userContentController addScriptMessageHandler:self name:@"library"];
    NSRect frame = {{0, 0}, {1200, 740}};
    self.window = [[NSWindow alloc] initWithContentRect:frame
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                  NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
        backing:NSBackingStoreBuffered defer:NO];
    self.window.delegate = self;
    self.window.releasedWhenClosed = NO;
    self.window.title = @"Decks";
    self.window.contentMinSize = (NSSize){960, 560};
    [self.window setFrameAutosaveName:@"Library"];
    [self.window center];
    self.web = [[MusicView alloc] initWithFrame:frame configuration:config];
    self.web.navigationDelegate = self;
    self.window.contentView = self.web;
    [self.web loadFileURL:self.page allowingReadAccessToURL:ui];
    [self.window makeKeyAndOrderFront:nil];
    [NSApplication.sharedApplication activateIgnoringOtherApps:YES];
}

// Keep the window alive until WebKit has sent its pending edits and the
// analyser has cleared its in-progress record. Closing and Quit take one path.
- (BOOL)windowShouldClose:(NSWindow *)window {
    [NSApplication.sharedApplication terminate:self];
    return NO;
}

- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)sender {
    if (!self.web) return NSTerminateNow;
    [self.web callAsyncJavaScript:@"return window.decksBeforeQuit ? await window.decksBeforeQuit() : true"
        arguments:nil inFrame:nil inContentWorld:WKContentWorld.pageWorld
        completionHandler:^(id result, NSError *error) {
            if (error) decks_interrupt();
            [sender replyToApplicationShouldTerminate:error != nil || [result boolValue]];
        }];
    return NSTerminateLater;
}
@end

// Whether iCloud copies this folder. Desktop and Documents look like ordinary folders and can still be there.
int decks_in_cloud(const char *folder) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:folder] isDirectory:YES];
        return [NSFileManager.defaultManager isUbiquitousItemAtURL:url];
    }
}

// Rust owns the input buffer. Copy it before returning to the worker.
void decks_deliver(const char *script) {
    @autoreleasepool {
        [app performSelectorOnMainThread:@selector(receive:)
                              withObject:[NSString stringWithUTF8String:script] waitUntilDone:NO];
    }
}

void decks_run(void) {
    @autoreleasepool {
        NSApplication *system = NSApplication.sharedApplication;
        [system setActivationPolicy:NSApplicationActivationPolicyRegular];
        app = [Decks new];
        system.delegate = app;
        [system run];
    }
}

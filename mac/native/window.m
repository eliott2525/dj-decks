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

extern void edge_note(const char *words);
static BOOL held;
@interface PageView : MusicView
@end
@implementation PageView
- (void)mouseDown:(NSEvent *)event { held = YES; edge_note("view:down"); [super mouseDown:event]; }
- (void)mouseUp:(NSEvent *)event { held = NO; edge_note("view:up"); [super mouseUp:event]; }
@end

@interface Decks : NSObject <NSApplicationDelegate, NSWindowDelegate, WKScriptMessageHandler, WKNavigationDelegate>
@property(strong) NSWindow *window;
@property(strong) WKWebView *web;
@property(strong) NSURL *page;
@property(strong) WKUserContentController *content;
// The new page draws the whole window, also under the title bar. The old one can't.
@property BOOL whole;
@property(strong) NSEvent *press;
@property(strong) NSString *view;
@end

static Decks *app;

static double least(double a, double b) { return a < b ? a : b; }

@implementation Decks
- (void)receive:(NSString *)script {
    [self.web evaluateJavaScript:script completionHandler:nil];
}

- (void)userContentController:(WKUserContentController *)controller
      didReceiveScriptMessage:(WKScriptMessage *)message {
    if (!message.frameInfo.isMainFrame || ![message.frameInfo.request.URL isEqual:self.page]
        || ![message.body isKindOfClass:[NSString class]]) return;
    if ([message.name isEqualToString:@"window"]) {
        [self hand:message.body];
        return;
    }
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

// WebKit doesn't always hear that the hand has let go. Then the next press is no new one for the page, and does nothing.
- (void)letGo {
    if (NSEvent.pressedMouseButtons & 1) {
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 16 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{ [self letGo]; });
        return;
    }
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 30 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        if (NSEvent.pressedMouseButtons & 1) return;
        edge_note(held ? "over:held" : "over");
#if LET_GO == 1
        if (!held) return;
#endif
#if LET_GO == 1 || LET_GO == 2
        edge_note("repair");
        [self.web mouseUp:[NSEvent mouseEventWithType:NSEventTypeLeftMouseUp location:self.window.mouseLocationOutsideOfEventStream
            modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:self.window.windowNumber context:nil
            eventNumber:self.press.eventNumber clickCount:1 pressure:0]];
#endif
    });
}

// What the page asks of its window: a hand at its top edge moves or zooms it, or the page shows another screen.
- (void)hand:(NSString *)words {
    if ([words isEqualToString:@"move"]) {
        // The hand can have let go before the message came.
        if (self.press && NSEvent.pressedMouseButtons & 1) [self.window performWindowDragWithEvent:self.press];
    } else if ([words isEqualToString:@"zoom"]) {
        // What a double click on a title bar does is a choice in the settings of the Mac.
        NSString *wish = [NSUserDefaults.standardUserDefaults stringForKey:@"AppleActionOnDoubleClick"];
        if ([wish isEqualToString:@"Minimize"]) [self.window performMiniaturize:nil];
        else if (![wish isEqualToString:@"None"]) [self.window performZoom:nil];
    } else if ([words isEqualToString:@"effects"] || [words isEqualToString:@"no effects"]) {
        // The line of the effects is open ("effects") or closed ("no effects") until a hand changes it.
        [NSUserDefaults.standardUserDefaults setObject:words forKey:@"effects"];
        [self keep:self.view];
    } else {
        [self keep:words];
        [NSUserDefaults.standardUserDefaults setObject:self.view forKey:@"view"];
    }
}

// An empty toolbar puts the three buttons a bit lower and further in, so they line up with the sidebar. On a full
// screen it would lie over the page as a bar.
- (void)toolbar:(BOOL)on {
    self.window.toolbar = on ? [NSToolbar new] : nil;
    self.window.toolbarStyle = NSWindowToolbarStyleUnified;
}
- (void)windowWillEnterFullScreen:(NSNotification *)note { if (self.whole) [self toolbar:NO]; }
- (void)windowDidExitFullScreen:(NSNotification *)note { if (self.whole) [self toolbar:YES]; }

// The page starts with this screen, also when WebKit starts it again.
- (void)keep:(NSString *)view {
    BOOL known = [view isEqualToString:@"one"] || [view isEqualToString:@"music"];
    self.view = known ? view : @"two";
    BOOL effects = [[NSUserDefaults.standardUserDefaults stringForKey:@"effects"] isEqualToString:@"effects"];
    [self.content removeAllUserScripts];
    [self.content addUserScript:[[WKUserScript alloc]
        initWithSource:[NSString stringWithFormat:@"window.decksView = '%@'; window.decksEffects = %s",
                                                  self.view, effects ? "true" : "false"]
         injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES]];
}

- (void)webView:(WKWebView *)web decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))answer {
    answer([action.request.URL isEqual:self.page] ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (void)webViewWebContentProcessDidTerminate:(WKWebView *)web {
    decks_interrupt();
    [web reload];
}

// The page answers these items of the menu, as events of its window.
- (void)tell:(NSMenuItem *)item {
    [self receive:[NSString stringWithFormat:@"window.dispatchEvent(new Event('%@'))", item.representedObject]];
}
- (void)add:(NSString *)title to:(NSMenu *)menu key:(NSString *)key event:(NSString *)event {
    NSMenuItem *item = [menu addItemWithTitle:title action:@selector(tell:) keyEquivalent:key];
    item.target = self;
    item.representedObject = event;
}
// A tick at the screen that is open.
- (BOOL)validateMenuItem:(NSMenuItem *)item {
    item.state = [item.representedObject isEqual:[NSString stringWithFormat:@"decks-%@", self.view]];
    return YES;
}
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
    [main addItemWithTitle:@"Hide Others" action:@selector(hideOtherApplications:) keyEquivalent:@"h"]
        .keyEquivalentModifierMask = NSEventModifierFlagCommand | NSEventModifierFlagOption;
    [main addItemWithTitle:@"Show All" action:@selector(unhideAllApplications:) keyEquivalent:@""];
    [main addItem:NSMenuItem.separatorItem];
    [main addItemWithTitle:@"Quit Decks" action:@selector(terminate:) keyEquivalent:@"q"];
    NSMenu *file = [self submenu:@"File"];
    if (self.whole) [self add:@"New Playlist" to:file key:@"n" event:@"decks-new"];
    [self add:@"Add Folder…" to:file key:@"o" event:@"decks-open"];
    [file addItem:NSMenuItem.separatorItem];
    [file addItemWithTitle:@"Close" action:@selector(performClose:) keyEquivalent:@"w"];
    NSMenu *edit = [self submenu:@"Edit"];
    [edit addItemWithTitle:@"Undo" action:@selector(undoEdit:) keyEquivalent:@"z"].target = self;
    [edit addItem:NSMenuItem.separatorItem];
    [edit addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
    [edit addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [edit addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [edit addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    [edit addItem:NSMenuItem.separatorItem];
    [self add:@"Find" to:edit key:@"f" event:@"decks-find"];
    NSMenu *view = [self submenu:@"View"];
    if (self.whole) {
        [self add:@"One Deck" to:view key:@"1" event:@"decks-one"];
        [self add:@"Two Decks" to:view key:@"2" event:@"decks-two"];
        [self add:@"Library" to:view key:@"3" event:@"decks-music"];
        [view addItem:NSMenuItem.separatorItem];
    }
    [view addItemWithTitle:@"Enter Full Screen" action:@selector(toggleFullScreen:) keyEquivalent:@"f"]
        .keyEquivalentModifierMask = NSEventModifierFlagCommand | NSEventModifierFlagControl;
    NSMenu *window = [self submenu:@"Window"];
    [window addItemWithTitle:@"Minimize" action:@selector(performMiniaturize:) keyEquivalent:@"m"];
    [window addItemWithTitle:@"Zoom" action:@selector(performZoom:) keyEquivalent:@""];
    NSApplication.sharedApplication.windowsMenu = window;
}

- (void)applicationDidFinishLaunching:(NSNotification *)note {
    NSURL *ui = [NSBundle.mainBundle.resourceURL URLByAppendingPathComponent:@"ui" isDirectory:YES];
    // The bundle gives a relative address. WebKit asks with the absolute one, and the two never count as equal.
    self.page = [ui URLByAppendingPathComponent:@"index.html" isDirectory:NO].absoluteURL;
    self.whole = [NSFileManager.defaultManager
        fileExistsAtPath:[ui URLByAppendingPathComponent:@"window.js" isDirectory:NO].path];
    [self menus];
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    self.content = config.userContentController;
    [self.content addScriptMessageHandler:self name:@"choose"];
    [self.content addScriptMessageHandler:self name:@"exportTo"];
    [self.content addScriptMessageHandler:self name:@"library"];
    [self.content addScriptMessageHandler:self name:@"window"];
    [self keep:[NSUserDefaults.standardUserDefaults stringForKey:@"view"]];
    NSSize room = NSScreen.mainScreen.visibleFrame.size;
    NSRect frame = {{0, 0}, {1200, 740}};
    if (self.whole) frame.size = (NSSize){least(1440, room.width), least(900, room.height)};
    NSWindow.allowsAutomaticWindowTabbing = NO;
    self.window = [[NSWindow alloc] initWithContentRect:frame
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                  NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable |
                  (self.whole ? NSWindowStyleMaskFullSizeContentView : 0)
        backing:NSBackingStoreBuffered defer:NO];
    self.window.delegate = self;
    self.window.releasedWhenClosed = NO;
    self.window.title = @"Decks";
    if (self.whole) {
        self.window.titlebarAppearsTransparent = YES;
        self.window.titleVisibility = NSWindowTitleHidden;
        [self toolbar:YES];
        // Below this, two decks and three songs don't fit any more. A small screen still shows the whole window.
        self.window.contentMinSize = (NSSize){least(1180, room.width), least(680, room.height)};
        if (![self.window setFrameUsingName:@"Decks"]) [self.window center];
        [self.window setFrameAutosaveName:@"Decks"];
        // WebKit tells the page of a press, and the page asks to move the window with it.
        [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown handler:^NSEvent *(NSEvent *event) {
            self.press = event;
            [self letGo];
            return event;
        }];
#if LET_GO == 3
        // A press in the top edge lies on the toolbar. AppKit gives it to the page, but not what the hand does after it has
        // left the toolbar.
        [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDragged | NSEventMaskLeftMouseUp handler:^NSEvent *(NSEvent *event) {
            if (!held || event.window != self.window) return event;
            if (event.type == NSEventTypeLeftMouseUp) [self.web mouseUp:event];
            else [self.web mouseDragged:event];
            return nil;
        }];
#endif
    } else {
        self.window.contentMinSize = (NSSize){960, 560};
        [self.window setFrameAutosaveName:@"Library"];
        [self.window center];
    }
    self.web = [[PageView alloc] initWithFrame:frame configuration:config];
    self.web.navigationDelegate = self;
    self.window.contentView = self.web;
    [self.window makeFirstResponder:self.web];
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

// Just the declarations used by window.m, for Clang on Linux. No SDK or framework code in the bundle.
// The native build compiles the same file against the installed macOS SDK.
typedef _Bool BOOL;
#define YES ((BOOL)1)
#define NO ((BOOL)0)
#define nil ((id)0)
#define NULL ((void *)0)
typedef struct { double width, height; } NSSize;
typedef struct { struct { double x, y; } origin; NSSize size; } NSRect;
typedef unsigned long NSApplicationTerminateReply;
typedef long NSModalResponse;
typedef long WKNavigationActionPolicy;
enum {
    NSTerminateNow = 1, NSTerminateLater = 2,
    NSWindowStyleMaskTitled = 1, NSWindowStyleMaskClosable = 2,
    NSWindowStyleMaskMiniaturizable = 4, NSWindowStyleMaskResizable = 8,
    NSBackingStoreBuffered = 2, NSApplicationActivationPolicyRegular = 0, NSModalResponseOK = 1,
    WKNavigationActionPolicyAllow = 1, WKNavigationActionPolicyCancel = 0,
    NSWindowStyleMaskFullSizeContentView = 1 << 15, NSWindowTitleHidden = 1, NSWindowToolbarStyleUnified = 3,
    NSEventTypeLeftMouseDown = 1, NSEventTypeLeftMouseUp = 2, NSEventTypeLeftMouseDragged = 6,
    NSEventModifierFlagControl = 1 << 18, NSEventModifierFlagOption = 1 << 19, NSEventModifierFlagCommand = 1 << 20,
    WKUserScriptInjectionTimeAtDocumentStart = 0
};
@protocol NSApplicationDelegate @end
@protocol NSWindowDelegate @end
@protocol WKScriptMessageHandler @end
@protocol WKNavigationDelegate @end
@class NSError, NSNotification, NSWindow, NSMenu, NSString, NSMenuItem;
// Clang counts on this one field when it places the fields of our own classes. Without it they lie on top of the class
// pointer, and the app stops as soon as it stores its window.
@interface NSObject {
    Class isa;
}
+ (instancetype)new;
+ (instancetype)alloc;
+ (Class)class;
- (BOOL)isKindOfClass:(Class)c;
- (BOOL)isEqual:(id)o;
- (void)performSelectorOnMainThread:(SEL)s withObject:(id)o waitUntilDone:(BOOL)wait;
@end
@interface NSString : NSObject
+ (instancetype)stringWithUTF8String:(const char *)text;
+ (instancetype)stringWithFormat:(NSString *)format, ...;
- (BOOL)isEqualToString:(NSString *)other;
@property(readonly) const char *UTF8String;
@end
@interface NSNumber : NSObject
- (BOOL)boolValue;
@end
@interface NSURL : NSObject
- (NSURL *)URLByAppendingPathComponent:(NSString *)part isDirectory:(BOOL)isDirectory;
@property(readonly) NSString *path;
@property(readonly) NSURL *absoluteURL;
@end
@interface NSURLRequest : NSObject
@property(readonly) NSURL *URL;
@end
@interface NSBundle : NSObject
+ (NSBundle *)mainBundle;
@property(readonly) NSURL *resourceURL;
@end
@interface NSURL (Folders)
+ (NSURL *)fileURLWithPath:(NSString *)path isDirectory:(BOOL)isDirectory;
@end
@interface NSFileManager : NSObject
+ (NSFileManager *)defaultManager;
- (BOOL)isUbiquitousItemAtURL:(NSURL *)url;
- (BOOL)fileExistsAtPath:(NSString *)path;
@end
@interface NSUserDefaults : NSObject
@property(class, readonly) NSUserDefaults *standardUserDefaults;
- (NSString *)stringForKey:(NSString *)key;
- (void)setObject:(id)value forKey:(NSString *)key;
@end
@interface NSScreen : NSObject
@property(class, readonly) NSScreen *mainScreen;
@property(readonly) NSRect visibleFrame;
@end
@interface NSEvent : NSObject
@property(class, readonly) unsigned long pressedMouseButtons;
@property(readonly) unsigned long type;
@end
@interface NSMenuItem : NSObject
- (instancetype)initWithTitle:(NSString *)title action:(SEL)action keyEquivalent:(NSString *)key;
+ (NSMenuItem *)separatorItem;
@property(strong) NSMenu *submenu;
@property(weak) id target;
@property(strong) id representedObject;
@property unsigned long keyEquivalentModifierMask;
@property long state;
@end
@interface NSMenu : NSObject
- (instancetype)initWithTitle:(NSString *)title;
- (void)addItem:(NSMenuItem *)item;
- (NSMenuItem *)addItemWithTitle:(NSString *)title action:(SEL)action keyEquivalent:(NSString *)key;
@end
@interface NSApplication : NSObject
+ (NSApplication *)sharedApplication;
- (BOOL)setActivationPolicy:(long)p;
- (void)activateIgnoringOtherApps:(BOOL)active;
- (void)run;
- (void)terminate:(id)sender;
- (void)replyToApplicationShouldTerminate:(BOOL)yes;
@property(weak) id delegate;
@property(strong) NSMenu *mainMenu, *windowsMenu;
@end
@interface NSToolbar : NSObject
@end
@interface NSWindow : NSObject
@property(strong) NSToolbar *toolbar;
@property long toolbarStyle;
- (instancetype)initWithContentRect:(NSRect)rect styleMask:(unsigned long)mask backing:(unsigned long)backing defer:(BOOL)d;
- (void)sendEvent:(NSEvent *)event;
- (BOOL)setFrameAutosaveName:(NSString *)name;
- (BOOL)setFrameUsingName:(NSString *)name;
- (BOOL)makeFirstResponder:(id)responder;
- (void)performWindowDragWithEvent:(NSEvent *)event;
- (void)performZoom:(id)sender;
- (void)performMiniaturize:(id)sender;
@property(class) BOOL allowsAutomaticWindowTabbing;
@property BOOL titlebarAppearsTransparent;
@property long titleVisibility;
- (void)center;
- (void)makeKeyAndOrderFront:(id)sender;
@property(weak) id delegate;
@property BOOL releasedWhenClosed;
@property(copy) NSString *title;
@property NSSize contentMinSize;
@property(strong) id contentView;
@end
@interface NSOpenPanel : NSObject
+ (NSOpenPanel *)openPanel;
@property BOOL canChooseDirectories, canChooseFiles, allowsMultipleSelection, canCreateDirectories;
@property(copy) NSString *prompt, *message;
@property(readonly) NSURL *URL;
- (void)beginSheetModalForWindow:(NSWindow *)window completionHandler:(void (^)(NSModalResponse))handler;
@end
@interface WKFrameInfo : NSObject
@property(readonly) BOOL isMainFrame;
@property(readonly) NSURLRequest *request;
@end
@interface WKScriptMessage : NSObject
@property(readonly) WKFrameInfo *frameInfo;
@property(readonly) NSString *name;
@property(readonly) id body;
@end
@interface WKNavigationAction : NSObject
@property(readonly) NSURLRequest *request;
@end
@interface WKUserContentController : NSObject
- (void)addScriptMessageHandler:(id)handler name:(NSString *)name;
- (void)addUserScript:(id)script;
- (void)removeAllUserScripts;
@end
@interface WKUserScript : NSObject
- (instancetype)initWithSource:(NSString *)source injectionTime:(long)time forMainFrameOnly:(BOOL)main;
@end
@interface WKWebsiteDataStore : NSObject
+ (WKWebsiteDataStore *)nonPersistentDataStore;
@end
@interface WKWebViewConfiguration : NSObject
@property(strong) WKWebsiteDataStore *websiteDataStore;
@property(readonly) WKUserContentController *userContentController;
@end
@interface WKContentWorld : NSObject
+ (WKContentWorld *)pageWorld;
@end
@interface WKWebView : NSObject
- (void)callAsyncJavaScript:(NSString *)script arguments:(id)args inFrame:(WKFrameInfo *)frame
             inContentWorld:(WKContentWorld *)world completionHandler:(void (^)(id, NSError *))handler;
- (instancetype)initWithFrame:(NSRect)rect configuration:(WKWebViewConfiguration *)config;
- (void)evaluateJavaScript:(NSString *)script completionHandler:(void (^)(id, id))handler;
- (id)loadFileURL:(NSURL *)page allowingReadAccessToURL:(NSURL *)folder;
- (id)reload;
- (void)mouseDown:(NSEvent *)event;
- (void)mouseDragged:(NSEvent *)event;
- (void)mouseUp:(NSEvent *)event;
@property(weak) id navigationDelegate;
@end
// The rest is for drop.m.
typedef unsigned long NSDragOperation;
enum { NSDragOperationCopy = 1 };
extern NSString *const NSPasteboardTypeFileURL;
@interface NSArray<Kind> : NSObject
+ (instancetype)arrayWithObjects:(const Kind[])objects count:(unsigned long)count;
- (Kind)objectAtIndex:(unsigned long)n;
- (NSArray<Kind> *)arrayByAddingObject:(Kind)object;
@property(readonly) unsigned long count;
@end
@interface NSMutableArray<Kind> : NSArray<Kind>
+ (instancetype)array;
- (void)addObject:(Kind)object;
@end
@interface NSString (Parts)
- (BOOL)containsString:(NSString *)part;
@end
@interface NSURL (Files)
@property(readonly) BOOL isFileURL;
@property(readonly) NSURL *filePathURL;
@property(readonly) const char *fileSystemRepresentation __attribute__((objc_returns_inner_pointer));
@end
@interface NSOpenPanel (Several)
@property(readonly) NSArray<NSURL *> *URLs;
@end
@interface NSPasteboard : NSObject
- (NSArray *)readObjectsForClasses:(NSArray<Class> *)classes options:(id)options;
@end
@protocol NSDraggingInfo
@property(readonly) id draggingSource;
@property(readonly) NSPasteboard *draggingPasteboard;
@end
@interface WKWebView (Dragging)
- (void)registerForDraggedTypes:(NSArray<NSString *> *)types;
@property(readonly) NSArray<NSString *> *registeredDraggedTypes;
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)info;
- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)info;
- (void)draggingExited:(id<NSDraggingInfo>)info;
- (BOOL)prepareForDragOperation:(id<NSDraggingInfo>)info;
- (BOOL)performDragOperation:(id<NSDraggingInfo>)info;
- (void)concludeDragOperation:(id<NSDraggingInfo>)info;
@end

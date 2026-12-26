#import "drop.h"

// In mac/src/main.rs. Without a message they were dropped on the window.
extern void decks_chosen(const char *json, const char *const *places, unsigned long count);

static void hand_over(NSString *json, NSArray<NSURL *> *urls) {
    @autoreleasepool {
        const char *places[urls.count + 1];
        unsigned long count = 0;
        for (unsigned long n = 0; n < urls.count; n++) {
            // Finder can give the number of a file in place of its path. This is nil when there is no file any more.
            NSURL *file = [urls objectAtIndex:n].filePathURL;
            if (file) places[count++] = file.fileSystemRepresentation;
        }
        decks_chosen(json.UTF8String, places, count);
    }
}

void decks_choose(NSWindow *window, NSString *json) {
    // A quote inside a text of the page has a backslash before it, so only the name of a field looks like this.
    BOOL again = [json containsString:@"\"find\":"];
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.canChooseDirectories = YES;
    panel.canChooseFiles = YES;
    panel.allowsMultipleSelection = !again;
    panel.prompt = again ? @"Choose" : @"Add";
    panel.message = again ? @"Choose the file of this song, or the folder that it is in now."
                          : @"Choose folders or songs, with music to analyse on this Mac.";
    [panel beginSheetModalForWindow:window completionHandler:^(NSModalResponse result) {
        hand_over(json, result == NSModalResponseOK ? panel.URLs : nil);
    }];
}

// The files that Finder holds over the window. The page drags its own songs, and those stay with WebKit.
static NSArray<NSURL *> *held(id<NSDraggingInfo> info) {
    if (info.draggingSource) return nil;
    NSMutableArray<NSURL *> *files = [NSMutableArray array];
    NSArray<NSURL *> *urls = [info.draggingPasteboard readObjectsForClasses:@[NSURL.class] options:nil];
    for (unsigned long n = 0; n < urls.count; n++) {
        if ([urls objectAtIndex:n].isFileURL) [files addObject:[urls objectAtIndex:n]];
    }
    return files.count ? files : nil;
}

@implementation MusicView
// There is one window, and one hand.
static BOOL over;

- (instancetype)initWithFrame:(NSRect)frame configuration:(WKWebViewConfiguration *)configuration {
    self = [super initWithFrame:frame configuration:configuration];
    // Besides what WebKit takes itself.
    [self registerForDraggedTypes:[self.registeredDraggedTypes arrayByAddingObject:NSPasteboardTypeFileURL]];
    return self;
}

- (void)show:(BOOL)now {
    if (over == now) return;
    over = now;
    [self evaluateJavaScript:now ? @"window.dispatchEvent(new CustomEvent('decks-over', { detail: true }))"
                                 : @"window.dispatchEvent(new CustomEvent('decks-over', { detail: false }))"
           completionHandler:nil];
}

- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)info {
    [self show:held(info) != nil];
    return over ? NSDragOperationCopy : [super draggingEntered:info];
}

- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)info {
    return over ? NSDragOperationCopy : [super draggingUpdated:info];
}

- (void)draggingExited:(id<NSDraggingInfo>)info {
    if (over) [self show:NO];
    else [super draggingExited:info];
}

- (BOOL)prepareForDragOperation:(id<NSDraggingInfo>)info {
    return over || [super prepareForDragOperation:info];
}

- (BOOL)performDragOperation:(id<NSDraggingInfo>)info {
    if (!over) return [super performDragOperation:info];
    [self show:NO];
    hand_over(nil, held(info));
    return YES;
}

- (void)concludeDragOperation:(id<NSDraggingInfo>)info {
    if (!held(info)) [super concludeDragOperation:info];
}
@end

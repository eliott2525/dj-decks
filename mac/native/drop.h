// Finder's side of new music: the panel, and what the hand drops on the window. The page never sees a path of either.
#ifdef DECKS_CROSS
#import "apple.h"
#else
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#endif

// The page of the window, that also takes files.
@interface MusicView : WKWebView
@end

// Asks for folders and files, and gives them to the program with this message.
void decks_choose(NSWindow *window, NSString *json);

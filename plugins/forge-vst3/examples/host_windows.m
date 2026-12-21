// Standalone test host only. No AppKit process initialization in the plug-in.
#import <AppKit/AppKit.h>
#include <stdbool.h>

static bool check(void *parent, int expected) {
    @autoreleasepool {
        NSView *view = (__bridge NSView *)parent;
        [view displayIfNeeded];
        [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]];
        return view.subviews.count == (NSUInteger)expected;
    }
}

bool forge_test_run(const char *path,
                    bool (*exercise)(void *, void *, void *, bool (*)(void *, int))) {
    @autoreleasepool {
        if (![NSThread isMainThread]) return false;
        [NSApplication sharedApplication];
        [NSApp finishLaunching];
        NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path] isDirectory:YES];
        CFBundleRef bundle = CFBundleCreate(NULL, (__bridge CFURLRef)url);
        if (!bundle) return false;
        NSWindow *windows[2];
        for (int i = 0; i < 2; ++i) {
            windows[i] = [[NSWindow alloc] initWithContentRect:NSMakeRect(40+100*i,80,960,700)
                styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
            windows[i].releasedWhenClosed = NO;
            [windows[i] orderFront:nil];
        }
        bool ok = exercise((void *)bundle, (__bridge void *)windows[0].contentView,
                           (__bridge void *)windows[1].contentView, check);
        [windows[0] close];
        [windows[1] close];
        CFRelease(bundle);
        return ok;
    }
}

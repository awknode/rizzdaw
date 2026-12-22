// Main-thread AppKit boundary. Use only stock classes: a host may load two
// builds in one process and unload either one after its views are released.
#import <AppKit/AppKit.h>
#import <dispatch/dispatch.h>
#include <stdbool.h>
#include <stdint.h>

typedef bool (*Receive)(void *, uint32_t, bool, double, double, double, bool, uint32_t, float);
typedef void (^Stop)(void);

// One retained pair [child, cancellation block] per attachment. There is no
// retained parent, application delegate change, window creation or key hook.
static NSImageView *child(void *handle) {
    return [(__bridge NSArray *)handle firstObject];
}

double forge_scale(void *handle) {
    return child(handle).window.backingScaleFactor ?: 1.0;
}

static NSRect frame(NSView *parent, uint32_t w, uint32_t h) {
    NSRect bounds = parent.bounds;
    CGFloat y = !parent || parent.isFlipped ? NSMinY(bounds) : NSMaxY(bounds) - h;
    return NSMakeRect(NSMinX(bounds), y, w, h);
}

void forge_resize(void *handle, uint32_t w, uint32_t h) {
    NSImageView *view = child(handle);
    view.frame = frame(view.superview, w, h);
}

void *forge_attach(void *raw, uint32_t w, uint32_t h, void *context, Receive receive) {
    if (![NSThread isMainThread]) return NULL;
    @autoreleasepool {
        NSView *parent = (__bridge NSView *)raw;
        if (parent && ![parent isKindOfClass:NSView.class]) return NULL;
        NSImageView *view = [[NSImageView alloc] initWithFrame:frame(parent, w, h)];
        if (!view) return NULL;
        view.imageScaling = NSImageScaleAxesIndependently;
        view.imageFrameStyle = NSImageFrameNone;
        view.autoresizingMask = parent.isFlipped ? NSViewMaxYMargin : NSViewMinYMargin;
        [parent addSubview:view];
        if (view.superview != parent) return NULL;

        // Local monitors run on main. Limit to our own hit-tested child and
        // its active drag. A host event outside that scope must pass through.
        // https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/EventOverview/MonitoringEvents/MonitoringEvents.html
        __block BOOL live = YES;
        NSEventMask mask = NSEventMaskLeftMouseDown | NSEventMaskLeftMouseDragged |
                           NSEventMaskLeftMouseUp | NSEventMaskScrollWheel;
        id monitor = [NSEvent addLocalMonitorForEventsMatchingMask:mask handler:^NSEvent *(NSEvent *event) {
            if (!live || !view.window.isKeyWindow || event.window != view.window) return event;
            NSPoint p = [view convertPoint:event.locationInWindow fromView:nil];
            uint32_t kind;
            float delta = 0;
            switch (event.type) {
                case NSEventTypeLeftMouseDown: kind = 0; break;
                case NSEventTypeLeftMouseDragged: kind = 1; break;
                case NSEventTypeLeftMouseUp: kind = 2; break;
                case NSEventTypeScrollWheel:
                    kind = 3;
                    delta = event.scrollingDeltaY / (event.hasPreciseScrollingDeltas ? 10.0 : 1.0);
                    break;
                default: return event;
            }
            BOOL hit = NO;
            if (kind == 0 || kind == 3) {
                NSView *root = view.window.contentView;
                NSPoint q = [root.superview convertPoint:event.locationInWindow fromView:nil];
                NSView *target = [root hitTest:q];
                hit = target == view || [target isDescendantOf:view];
            }
            NSEventModifierFlags flags = event.modifierFlags;
            uint32_t state = ((flags & NSEventModifierFlagShift) ? 1 : 0) |
                             ((flags & NSEventModifierFlagControl) ? 4 : 0) |
                             ((flags & NSEventModifierFlagOption) ? 8 : 0) |
                             ((flags & NSEventModifierFlagCommand) ? 64 : 0);
            if (live && receive(context, kind, hit, p.x, p.y, view.bounds.size.height,
                                view.isFlipped, state, delta)) return nil;
            return event;
        }];
        if (!monitor) { [view removeFromSuperview]; return NULL; }

        __block CGFloat scale = view.window.backingScaleFactor;
        NSTimer *timer = [NSTimer timerWithTimeInterval:0.033 repeats:YES block:^(NSTimer *sender) {
            if (!live) return;
            NSWindow *window = view.window;
            if (!window.isKeyWindow || view.isHiddenOrHasHiddenAncestor || !(NSEvent.pressedMouseButtons & 1)) {
                receive(context, 4, false, 0, 0, 0, false, 0, 0);
            }
            if (!live || !window || view.isHiddenOrHasHiddenAncestor) return;
            BOOL changed = scale != window.backingScaleFactor;
            scale = window.backingScaleFactor;
            receive(context, changed ? 6 : 5, false, 0, 0, 0, false, 0, 0);
        }];
        Stop stop = ^{
            live = NO; // A nested event loop can still have a copy of a block.
            [timer invalidate];
            [NSEvent removeMonitor:monitor];
            [view removeFromSuperview];
        };
        if (!timer) { stop(); return NULL; }
        [NSRunLoop.mainRunLoop addTimer:timer forMode:NSRunLoopCommonModes];
        return (__bridge_retained void *)@[view, stop];
    }
}

void forge_detach(void *handle) {
    // A conforming host calls removed on main. Never post work which could
    // run after module unload, even for a serialized final release elsewhere.
    if (![NSThread isMainThread]) {
        dispatch_sync(dispatch_get_main_queue(), ^{ forge_detach(handle); });
        return;
    }
    @autoreleasepool {
        NSArray *owned = (__bridge_transfer NSArray *)handle;
        Stop stop = owned.lastObject;
        stop();
    }
}

typedef struct {
    uint32_t kind;
    int32_t x, y, x2, y2;
    uint32_t width, height, color;
    const uint8_t *bytes;
    size_t len;
} Draw;
_Static_assert(sizeof(Draw) == 48, "64-bit Forge drawing ABI");

void forge_paint(void *handle, uint32_t w, uint32_t h, const Draw *commands, size_t count) {
    @autoreleasepool {
        NSImageView *view = child(handle);
        NSSize size = view.bounds.size;
        if (!w || !h || size.width <= 0 || size.height <= 0) return;
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef cg = CGBitmapContextCreate(NULL, w, h, 8, 0, space, kCGImageAlphaPremultipliedLast);
        CGColorSpaceRelease(space);
        if (!cg) return;
        CGContextTranslateCTM(cg, 0, h);
        CGContextScaleCTM(cg, w / size.width, -(double)h / size.height);
        [NSGraphicsContext saveGraphicsState];
        NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:cg flipped:YES];
        size_t clips = 0;
        for (size_t i = 0; i < count; ++i) {
            Draw d = commands[i];
            CGRect rect = CGRectMake(d.x, d.y, d.width, d.height);
            CGFloat r = ((d.color >> 16) & 255) / 255., g = ((d.color >> 8) & 255) / 255., b = (d.color & 255) / 255.;
            switch (d.kind) {
                case 0:
                    CGContextSetRGBFillColor(cg, r, g, b, 1);
                    CGContextFillRect(cg, rect); break;
                case 1:
                    CGContextSaveGState(cg); ++clips;
                    CGContextClipToRect(cg, rect); break;
                case 2:
                    if (clips) { CGContextRestoreGState(cg); --clips; }
                    break;
                case 3:
                    CGContextSetRGBStrokeColor(cg, r, g, b, 1);
                    CGContextSetLineWidth(cg, d.width);
                    CGContextMoveToPoint(cg, d.x, d.y);
                    CGContextAddLineToPoint(cg, d.x2, d.y2);
                    CGContextStrokePath(cg); break;
                case 4:
                    CGContextSetRGBFillColor(cg, r, g, b, 1);
                    CGContextFillEllipseInRect(cg, rect); break;
                case 5: {
                    NSString *text = [[NSString alloc] initWithBytes:d.bytes length:d.len encoding:NSUTF8StringEncoding];
                    [text drawAtPoint:NSMakePoint(d.x, d.y) withAttributes:@{
                        NSFontAttributeName: [NSFont systemFontOfSize:d.width],
                        NSForegroundColorAttributeName: [NSColor colorWithSRGBRed:r green:g blue:b alpha:1]
                    }];
                    break;
                }
            }
        }
        while (clips) { CGContextRestoreGState(cg); --clips; }
        [NSGraphicsContext restoreGraphicsState];
        CGImageRef image = CGBitmapContextCreateImage(cg);
        CGContextRelease(cg);
        if (image) {
            view.image = [[NSImage alloc] initWithCGImage:image size:size];
            CGImageRelease(image);
        }
    }
}

void *forge_child(void *handle) { return (__bridge void *)child(handle); }

bool forge_child_size(void *handle, uintptr_t address, uint32_t *width, uint32_t *height) {
    for (NSView *v in child(handle).subviews) {
        if ((uintptr_t)(__bridge void *)v == address) {
            *width = v.frame.size.width;
            *height = v.frame.size.height;
            return true;
        }
    }
    return false;
}

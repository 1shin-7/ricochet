// The stream delegate owns the newest pixel buffer. Rust borrows it only during a read.
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <dispatch/dispatch.h>
#import <math.h>
#import <stdbool.h>
#import <stdint.h>
#import <time.h>

typedef struct {
    int32_t left, top;
    uint32_t width, height, dpi;
} RCRect;

typedef struct {
    RCRect bounds;
    size_t stride;
    const uint8_t *data;
    uint64_t timeUs, ageUs;
} RCPixels;

typedef void (*ProcessVisitor)(void *, uint32_t);
typedef void (*WindowVisitor)(void *, uint64_t, const char *, uint32_t, uint32_t, bool);

static uint64_t micros(void) {
    return clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1000;
}

@interface RCDiscovery : NSObject
@property(nonatomic, copy, readonly) NSString *identity;
@property(nonatomic, readonly) BOOL allowExecutable;
@property(atomic, copy) NSDictionary<NSNumber *, SCWindow *> *targets;
- (instancetype)initWithIdentity:(NSString *)identity allowExecutable:(BOOL)allow;
- (BOOL)matches:(NSRunningApplication *)app;
- (BOOL)owns:(SCWindow *)window;
@end

@implementation RCDiscovery
- (instancetype)initWithIdentity:(NSString *)identity allowExecutable:(BOOL)allow {
    if ((self = [super init])) {
        _identity = [identity copy];
        _allowExecutable = allow;
    }
    return self;
}

- (BOOL)matches:(NSRunningApplication *)app {
    if (!app || app.processIdentifier <= 0 || app.terminated || !_identity.length) return NO;
    return [_identity isEqualToString:app.bundleIdentifier] ||
           (_allowExecutable && [_identity isEqualToString:app.executableURL.lastPathComponent]);
}

- (BOOL)owns:(SCWindow *)window {
    SCRunningApplication *owner = window.owningApplication;
    if (!owner || owner.processID <= 0) return NO;
    NSRunningApplication *current =
        [NSRunningApplication runningApplicationWithProcessIdentifier:owner.processID];
    if (![self matches:current]) return NO;
    // ScreenCaptureKit and AppKit must describe the same owner, even if a
    // PID was recycled between enumeration and opening the capture stream.
    if (!owner.bundleIdentifier.length || !current.bundleIdentifier.length) {
        return _allowExecutable && !owner.bundleIdentifier.length && !current.bundleIdentifier.length;
    }
    return [owner.bundleIdentifier isEqualToString:current.bundleIdentifier];
}
@end

void *rc_discovery_new(const char *identity, bool allowExecutable) {
    @autoreleasepool {
        RCDiscovery *catalog = [[RCDiscovery alloc]
            initWithIdentity:[NSString stringWithUTF8String:identity] allowExecutable:allowExecutable];
        return (__bridge_retained void *)catalog;
    }
}

void rc_discovery_release(void *context) {
    @autoreleasepool {
        RCDiscovery *catalog = (__bridge_transfer RCDiscovery *)context;
        catalog.targets = nil;
    }
}

// Process polling uses AppKit only. Screen Recording access is requested by rc_scan.
void rc_processes(void *discovery, void *context, ProcessVisitor visit) {
    @autoreleasepool {
        RCDiscovery *catalog = (__bridge RCDiscovery *)discovery;
        NSArray<NSRunningApplication *> *apps = catalog.allowExecutable
            ? NSWorkspace.sharedWorkspace.runningApplications
            : [NSRunningApplication runningApplicationsWithBundleIdentifier:catalog.identity];
        for (NSRunningApplication *app in apps) {
            if ([catalog matches:app]) visit(context, (uint32_t)app.processIdentifier);
        }
    }
}

// Quartz reports window bounds in global top-left points. Use the display with
// the largest overlap to select an output resolution, including Retina displays.
static bool geometry(CGRect frame, RCRect *out) {
    if (CGRectIsEmpty(frame) || CGRectIsInfinite(frame)) return false;
    CGDirectDisplayID displays[16], best = CGMainDisplayID();
    uint32_t count = 0;
    double area = 0;
    if (CGGetDisplaysWithRect(frame, 16, displays, &count) == kCGErrorSuccess) {
        for (uint32_t i = 0; i < count; ++i) {
            CGRect overlap = CGRectIntersection(frame, CGDisplayBounds(displays[i]));
            double size = overlap.size.width * overlap.size.height;
            if (size > area) {
                best = displays[i];
                area = size;
            }
        }
    }
    CGDisplayModeRef mode = CGDisplayCopyDisplayMode(best);
    if (!mode) return false;
    double scale = (double)CGDisplayModeGetPixelWidth(mode) / MAX(1, CGDisplayModeGetWidth(mode));
    CGDisplayModeRelease(mode);
    if (!isfinite(scale) || scale < 1 || scale > 4) return false;
    double w = round(frame.size.width * scale), h = round(frame.size.height * scale);
    double x = round(frame.origin.x * scale), y = round(frame.origin.y * scale);
    if (!(w > 0 && h > 0 && w * h <= 34000000 &&
          x >= INT32_MIN && x <= INT32_MAX && y >= INT32_MIN && y <= INT32_MAX)) {
        return false;
    }
    *out = (RCRect){(int32_t)x, (int32_t)y, (uint32_t)w, (uint32_t)h, (uint32_t)round(scale * 96)};
    return true;
}

// The only window list is the last explicit scan, restricted to the requested PIDs.
// A stream retains its own filter independently of subsequent scans.
int32_t rc_scan(void *discovery, const uint32_t *pids, size_t count, void *context, WindowVisitor visit) {
    @autoreleasepool {
        RCDiscovery *catalog = (__bridge RCDiscovery *)discovery;
        catalog.targets = nil;
        if (NSThread.isMainThread) return 2;
        if (!CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess()) return 1;
        __block SCShareableContent *content;
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        [SCShareableContent getShareableContentExcludingDesktopWindows:YES
            onScreenWindowsOnly:NO
            completionHandler:^(SCShareableContent *result, NSError *error) {
                content = result;
                dispatch_semaphore_signal(ready);
            }];
        if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 8 * NSEC_PER_SEC))
            || !content) return 2;

        NSMutableDictionary<NSNumber *, SCWindow *> *found = [NSMutableDictionary dictionary];
        for (SCWindow *window in content.windows) {
            uint32_t pid = (uint32_t)window.owningApplication.processID;
            if (pid == 0 || window.windowID == 0 || window.windowLayer != 0) continue;
            bool eligible = false;
            for (size_t i = 0; i < count; ++i) {
                if (pids[i] == pid) { eligible = true; break; }
            }
            RCRect rect;
            if (!eligible || ![catalog owns:window] || !geometry(window.frame, &rect)) continue;
            uint64_t key = ((uint64_t)pid << 32) | window.windowID;
            found[@(key)] = window;
            NSString *title = window.title.length ? window.title : window.owningApplication.applicationName;
            visit(context, key, title.UTF8String ?: "", rect.width, rect.height, !window.onScreen);
        }
        catalog.targets = found;
        return 0;
    }
}

// kCGWindowListOptionIncludingWindow by itself queries only the selected ID.
static bool describe(uint64_t key, RCRect *out) {
    CGWindowID wid = (CGWindowID)key;
    if (wid == 0 || (key >> 32) == 0) return false;
    NSArray *rows = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow, wid));
    NSDictionary *row = rows.firstObject;
    if ([row[(__bridge NSString *)kCGWindowNumber] unsignedIntValue] != wid ||
        [row[(__bridge NSString *)kCGWindowOwnerPID] unsignedIntValue] != (key >> 32) ||
        ![row[(__bridge NSString *)kCGWindowIsOnscreen] boolValue]) return false;
    NSDictionary *bounds = row[(__bridge NSString *)kCGWindowBounds];
    CGRect frame;
    return bounds && CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)bounds, &frame)
                  && geometry(frame, out);
}

int32_t rc_placement(uint64_t key, RCRect *out) {
    @autoreleasepool {
        pid_t front = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        if (front <= 0 || (uint32_t)front != (key >> 32)) return 1;
        return describe(key, out) ? 0 : 2;
    }
}

static SCStreamConfiguration *configuration(RCRect bounds) {
    SCStreamConfiguration *value = [SCStreamConfiguration new];
    value.width = bounds.width;
    value.height = bounds.height;
    value.minimumFrameInterval = CMTimeMake(1, 120);
    value.queueDepth = 3;
    value.pixelFormat = kCVPixelFormatType_32BGRA;
    value.showsCursor = NO;
    value.ignoreShadowsSingleWindow = YES;
    value.capturesAudio = NO;
    return value;
}

@interface RCCapture : NSObject <SCStreamDelegate, SCStreamOutput> {
@public
    uint64_t key;
    RCRect configured, newestBounds;
    SCStream *stream;
    CVPixelBufferRef newest;
    uint64_t timestamp, epoch;
    BOOL paused, closed, resizing;
}
- (void)finish;
@end

@implementation RCCapture
- (void)stream:(SCStream *)sender didStopWithError:(NSError *)error {
    @synchronized (self) { closed = YES; }
}

- (void)stream:(SCStream *)sender didOutputSampleBuffer:(CMSampleBufferRef)sample
        ofType:(SCStreamOutputType)type {
    @autoreleasepool {
        if (type != SCStreamOutputTypeScreen || !CMSampleBufferIsValid(sample)) return;
        NSArray *attachments = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, false);
        NSDictionary *info = attachments.firstObject;
        NSNumber *status = info[SCStreamFrameInfoStatus];
        if (!status || status.integerValue != SCFrameStatusComplete) return;
        CVPixelBufferRef image = CMSampleBufferGetImageBuffer(sample);
        if (!image || CVPixelBufferGetPixelFormatType(image) != kCVPixelFormatType_32BGRA) return;
        uint64_t ticket, at = micros();
        @synchronized (self) {
            if (closed || paused || resizing) return;
            ticket = epoch;
        }
        // Bind the sample to the geometry observed on arrival, not the position
        // of the window when the analysis worker eventually reads this image.
        RCRect rect;
        if (!describe(key, &rect)) return;
        @synchronized (self) {
            if (closed || paused || resizing || epoch != ticket) return;
            if (newest) CVPixelBufferRelease(newest);
            newest = CVPixelBufferRetain(image);
            newestBounds = rect;
            timestamp = at;
        }
    }
}

- (void)finish {
    SCStream *active;
    @synchronized (self) {
        closed = YES;
        active = stream;
        stream = nil;
        if (newest) CVPixelBufferRelease(newest);
        newest = NULL;
    }
    [active removeStreamOutput:self type:SCStreamOutputTypeScreen error:NULL];
    [active stopCaptureWithCompletionHandler:nil];
}
@end

void *rc_open(void *discovery, uint64_t key) {
    @autoreleasepool {
        if (NSThread.isMainThread) return NULL;
        RCDiscovery *catalog = (__bridge RCDiscovery *)discovery;
        SCWindow *window = catalog.targets[@(key)];
        RCRect rect;
        if (!window || window.windowID != (CGWindowID)key || window.windowLayer != 0 ||
            (uint32_t)window.owningApplication.processID != (key >> 32) ||
            ![catalog owns:window] || !describe(key, &rect)) return NULL;
        RCCapture *source = [RCCapture new];
        source->key = key;
        source->configured = rect;
        SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:window];
        source->stream = [[SCStream alloc] initWithFilter:filter
                                          configuration:configuration(rect)
                                               delegate:source];
        dispatch_queue_t queue = dispatch_queue_create("ricochet.capture", DISPATCH_QUEUE_SERIAL);
        if (![source->stream addStreamOutput:source type:SCStreamOutputTypeScreen
                           sampleHandlerQueue:queue error:NULL]) {
            [source finish];
            return NULL;
        }
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        __block BOOL success = NO;
        [source->stream startCaptureWithCompletionHandler:^(NSError *error) {
            success = error == nil;
            dispatch_semaphore_signal(ready);
        }];
        if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 8 * NSEC_PER_SEC))
            || !success) {
            [source finish];
            return NULL;
        }
        return (__bridge_retained void *)source;
    }
}

void rc_pause(void *handle) {
    @autoreleasepool {
        RCCapture *source = (__bridge RCCapture *)handle;
        @synchronized (source) {
            ++source->epoch;
            source->paused = YES;
            if (source->newest) CVPixelBufferRelease(source->newest);
            source->newest = NULL;
        }
    }
}

bool rc_closed(void *handle) {
    @autoreleasepool {
        RCCapture *source = (__bridge RCCapture *)handle;
        @synchronized (source) { return source->closed; }
    }
}

void rc_close(void *handle) {
    @autoreleasepool {
        RCCapture *source = (__bridge_transfer RCCapture *)handle;
        [source finish];
    }
}

void *rc_take(void *handle, RCPixels *out) {
    @autoreleasepool {
        RCCapture *source = (__bridge RCCapture *)handle;
        CVPixelBufferRef image;
        RCRect rect;
        uint64_t timestamp;
        @synchronized (source) {
            source->paused = NO;
            if (source->closed || source->resizing || !source->newest) return NULL;
            image = source->newest;
            source->newest = NULL;
            timestamp = source->timestamp;
            rect = source->newestBounds;
        }
        if (rect.width != source->configured.width || rect.height != source->configured.height ||
            rect.dpi != source->configured.dpi) {
            CVPixelBufferRelease(image);
            @synchronized (source) {
                ++source->epoch;
                source->resizing = YES;
                if (source->newest) CVPixelBufferRelease(source->newest);
                source->newest = NULL;
            }
            source->configured = rect;
            [source->stream updateConfiguration:configuration(rect) completionHandler:^(NSError *error) {
                @synchronized (source) {
                    source->resizing = NO;
                    if (error) source->closed = YES;
                }
            }];
            return NULL;
        }
        if (CVPixelBufferGetWidth(image) != rect.width || CVPixelBufferGetHeight(image) != rect.height ||
            CVPixelBufferIsPlanar(image) ||
            CVPixelBufferLockBaseAddress(image, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) {
            CVPixelBufferRelease(image);
            return NULL;
        }
        size_t stride = CVPixelBufferGetBytesPerRow(image);
        const uint8_t *data = CVPixelBufferGetBaseAddress(image);
        if (!data || stride < (size_t)rect.width * 4 ||
            CVPixelBufferGetDataSize(image) / rect.height < stride) {
            CVPixelBufferUnlockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
            CVPixelBufferRelease(image);
            return NULL;
        }
        *out = (RCPixels){rect, stride, data, timestamp, micros() - timestamp};
        return image;
    }
}

void rc_unlock(void *buffer) {
    CVPixelBufferRef image = buffer;
    CVPixelBufferUnlockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
    CVPixelBufferRelease(image);
}

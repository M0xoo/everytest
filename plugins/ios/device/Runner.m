// What Device.m does in a simulator, for a real iPhone: there only a test that Xcode starts may see and touch other apps.
// It listens on a port of the phone, and lets in who knows the secret of this run.

#define RUNNER
#import "Device.m"
#import <AVFoundation/AVFoundation.h>
#import <CoreLocation/CoreLocation.h>
#import <XCTest/XCTest.h>
#import <netinet/in.h>
#import <sys/socket.h>

/// Whoever started this is gone if nobody comes by then.
static const time_t COMES_WITHIN = 120;

static const NSTimeInterval FRAME = 0.1;
/// More pixels than this a side make films large, and not clearer.
static const CGFloat FILM_SIDE = 1280;

/// Pictures of the screen, one after the other, as a video.
@interface Film : NSObject
@end

@implementation Film {
    AVAssetWriter *_writer;
    AVAssetWriterInputPixelBufferAdaptor *_frames;
    dispatch_queue_t _queue;
    dispatch_source_t _clock;
    NSDate *_began;
}

- (instancetype)init {
    self = [super init];
    NSURL *file = [[NSURL fileURLWithPath:NSTemporaryDirectory()] URLByAppendingPathComponent:@"film.mp4"];
    [NSFileManager.defaultManager removeItemAtURL:file error:nil];
    CGSize size = XCUIScreen.mainScreen.screenshot.image.size;
    CGFloat scale = FILM_SIDE / MAX(size.width, size.height);
    // Encoders work in blocks of 16.
    int width = (int)(size.width * scale) & ~15, height = (int)(size.height * scale) & ~15;
    NSError *error;
    _writer = [AVAssetWriter assetWriterWithURL:file fileType:AVFileTypeMPEG4 error:&error];
    NSDictionary *form = @{ AVVideoCodecKey : AVVideoCodecTypeH264, AVVideoWidthKey : @(width), AVVideoHeightKey : @(height) };
    AVAssetWriterInput *input = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:form];
    input.expectsMediaDataInRealTime = YES;
    NSDictionary *pixels = @{
        (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
        (id)kCVPixelBufferWidthKey : @(width),
        (id)kCVPixelBufferHeightKey : @(height)
    };
    _frames = [AVAssetWriterInputPixelBufferAdaptor assetWriterInputPixelBufferAdaptorWithAssetWriterInput:input
                                                                               sourcePixelBufferAttributes:pixels];
    if (_writer) [_writer addInput:input];
    if (![_writer startWriting]) [NSException raise:@"NoFilm" format:@"the screen cannot be filmed: %@", error ?: _writer.error];
    [_writer startSessionAtSourceTime:kCMTimeZero];
    _began = [NSDate date];
    _queue = dispatch_queue_create("film", DISPATCH_QUEUE_SERIAL);
    _clock = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, _queue);
    dispatch_source_set_timer(_clock, DISPATCH_TIME_NOW, FRAME * NSEC_PER_SEC, 0);
    dispatch_source_set_event_handler(_clock, ^{
      @autoreleasepool {
          [self add];
      }
    });
    dispatch_resume(_clock);
    return self;
}

- (void)add {
    CMTime now = CMTimeMakeWithSeconds(-_began.timeIntervalSinceNow, 600);
    CGImageRef picture = XCUIScreen.mainScreen.screenshot.image.CGImage;
    CVPixelBufferRef buffer = NULL;
    if (!picture || !_frames.assetWriterInput.readyForMoreMediaData) return;
    if (CVPixelBufferPoolCreatePixelBuffer(NULL, _frames.pixelBufferPool, &buffer)) return;
    CVPixelBufferLockBaseAddress(buffer, 0);
    size_t width = CVPixelBufferGetWidth(buffer), height = CVPixelBufferGetHeight(buffer);
    CGColorSpaceRef colors = CGColorSpaceCreateDeviceRGB();
    CGContextRef canvas = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(buffer), width, height, 8, CVPixelBufferGetBytesPerRow(buffer),
                                                colors, kCGBitmapByteOrder32Little | (CGBitmapInfo)kCGImageAlphaPremultipliedFirst);
    CGContextDrawImage(canvas, CGRectMake(0, 0, width, height), picture);
    CGContextRelease(canvas);
    CGColorSpaceRelease(colors);
    CVPixelBufferUnlockBaseAddress(buffer, 0);
    [_frames appendPixelBuffer:buffer withPresentationTime:now];
    CVPixelBufferRelease(buffer);
}

/// What was filmed until now.
- (NSData *)end {
    dispatch_source_cancel(_clock);
    dispatch_sync(_queue, ^{
      [self add];
    });
    [_frames.assetWriterInput markAsFinished];
    dispatch_semaphore_t written = dispatch_semaphore_create(0);
    [_writer finishWritingWithCompletionHandler:^{
      dispatch_semaphore_signal(written);
    }];
    dispatch_semaphore_wait(written, dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_SEC));
    NSData *film = [NSData dataWithContentsOfURL:_writer.outputURL];
    [NSFileManager.defaultManager removeItemAtURL:_writer.outputURL error:nil];
    return film;
}

@end

/// What `ask` answers on the main thread, the only one that may change the phone. It waits there for the run to be over.
static id onMain(id (^ask)(void)) {
    __block id answer;
    __block NSException *refused;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    // Not on the main queue: what is asked may wait for that one itself.
    CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopCommonModes, ^{
      @try {
          answer = ask();
      } @catch (NSException *exception) {
          refused = exception;
      }
      dispatch_semaphore_signal(done);
    });
    CFRunLoopWakeUp(CFRunLoopGetMain());
    dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
    if (refused) @throw refused;
    return answer;
}

/// Does what `simctl` does for a simulator, and undoes it in the end.
@interface Phone : Device
@end

@implementation Phone {
    NSNumber *_appearanceBefore;
    BOOL _isTurned, _isMoved;
    Film *_film;
}

- (id)answer:(NSDictionary *)asked {
    NSString *what = asked[@"do"];
    if ([what isEqual:@"picture"]) return [XCUIScreen.mainScreen.screenshot.PNGRepresentation base64EncodedStringWithOptions:0];
    if ([what isEqual:@"film"]) {
        _film = [Film new];
        return @YES;
    }
    if ([what isEqual:@"endFilm"]) {
        NSData *film = [_film end];
        _film = nil;
        return [film base64EncodedStringWithOptions:0] ?: NSNull.null;
    }
    if ([@[ @"appearance", @"appear", @"move", @"open", @"forget" ] containsObject:what]) {
        return onMain(^{
          return [self change:asked];
        });
    }
    if ([what isEqual:@"turn"]) _isTurned = YES;
    return [super answer:asked];
}

- (id)change:(NSDictionary *)asked {
    NSString *what = asked[@"do"];
    XCUIDevice *phone = XCUIDevice.sharedDevice;
    if ([what isEqual:@"appearance"]) return phone.appearance == XCUIDeviceAppearanceDark ? @"dark" : @"light";
    if ([what isEqual:@"appear"]) {
        if (!_appearanceBefore) _appearanceBefore = @(phone.appearance);
        phone.appearance = [asked[@"as"] isEqual:@"dark"] ? XCUIDeviceAppearanceDark : XCUIDeviceAppearanceLight;
        return @YES;
    }
    if ([what isEqual:@"move"]) {
        _isMoved = YES;
        CLLocation *place = [[CLLocation alloc] initWithLatitude:[asked[@"latitude"] doubleValue]
                                                       longitude:[asked[@"longitude"] doubleValue]];
        phone.location = [[XCUILocation alloc] initWithLocation:place];
        return @YES;
    }
    if ([what isEqual:@"forget"]) {
        XCUIApplication *app = [[XCUIApplication alloc] initWithBundleIdentifier:asked[@"app"]];
        for (NSNumber *resource in @[
                 @(XCUIProtectedResourceContacts), @(XCUIProtectedResourceCalendar), @(XCUIProtectedResourceReminders),
                 @(XCUIProtectedResourcePhotos), @(XCUIProtectedResourceMicrophone), @(XCUIProtectedResourceCamera),
                 @(XCUIProtectedResourceMediaLibrary), @(XCUIProtectedResourceHomeKit), @(XCUIProtectedResourceBluetooth),
                 @(XCUIProtectedResourceLocation), @(XCUIProtectedResourceUserTracking)
             ]) {
            [app resetAuthorizationStatusForResource:resource.integerValue];
        }
        return @YES;
    }
    [phone.system openURL:[NSURL URLWithString:asked[@"url"]]];
    return @YES;
}

- (void)restore {
    XCUIDevice *phone = XCUIDevice.sharedDevice;
    if (_appearanceBefore) phone.appearance = _appearanceBefore.integerValue;
    if (_isMoved) phone.location = nil;
    if (_isTurned) phone.orientation = UIDeviceOrientationPortrait;
}

@end

/// A caller that sent the secret first, or -1 if none does.
static int caller(int port, const char *secret) {
    int listener = socket(AF_INET6, SOCK_STREAM, 0), yes = 1, no = 0;
    struct timeval limit = {.tv_sec = COMES_WITHIN};
    setsockopt(listener, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof yes);
    setsockopt(listener, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit);
    setsockopt(listener, IPPROTO_IPV6, IPV6_V6ONLY, &no, sizeof no);
    struct sockaddr_in6 address = {.sin6_len = sizeof address, .sin6_family = AF_INET6, .sin6_port = htons(port)};
    int found = -1;
    if (!bind(listener, (struct sockaddr *)&address, sizeof address) && !listen(listener, 4)) {
        for (int next; found < 0 && (next = accept(listener, NULL, NULL)) >= 0;) {
            struct timeval soon = {.tv_sec = 5}, whenever = {0};
            setsockopt(next, SOL_SOCKET, SO_RCVTIMEO, &soon, sizeof soon);
            char said[65] = "";
            BOOL knows = recv(next, said, 64, MSG_WAITALL) == 64 && !timingsafe_bcmp(said, secret, 64);
            setsockopt(next, SOL_SOCKET, SO_RCVTIMEO, &whenever, sizeof whenever);
            setsockopt(next, SOL_SOCKET, SO_NOSIGPIPE, &yes, sizeof yes);
            if (knows) found = next;
            else close(next);
        }
    }
    close(listener);
    return found;
}

@interface EveryTest : XCTestCase
@end

@implementation EveryTest

- (void)testServe {
    NSDictionary *told = NSProcessInfo.processInfo.environment;
    NSString *secret = told[@"EVERYTEST_SECRET"];
    XCTAssertEqual(secret.length, 64);
    XCTestExpectation *over = [self expectationWithDescription:@"the run is over"];
    Phone *phone = [Phone new];
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        int connection = caller([told[@"EVERYTEST_PORT"] intValue], secret.UTF8String);
        if (connection >= 0) {
            FILE *in = fdopen(connection, "r"), *out = fdopen(dup(connection), "w");
            serve(phone, in, out);
            fclose(in);
            fclose(out);
        }
        [over fulfill];
    });
    [self waitForExpectations:@[ over ]];
    [phone restore];
}

@end

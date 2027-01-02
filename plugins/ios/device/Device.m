// Runs in the simulator and tells what is on its screen. It talks to the system's own automation service through Apple's
// XCUIAutomation, which comes with Xcode and is loaded from there; no test bundle and no xcodebuild are needed. For a real
// iPhone, Runner.m makes them.
//
// Reads requests from stdin and writes answers to stdout, one JSON object per line.

#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#import <dlfcn.h>
#import <objc/runtime.h>
#import <unistd.h>

// What of XCUIAutomation is used here.

@protocol Session <NSObject>
- (void)fetchSnapshotForElement:(id)element
                     attributes:(NSArray *)attributes
                     parameters:(NSDictionary *)parameters
                          reply:(void (^)(id result, NSError *error))reply;
- (void)updateDeviceOrientation:(NSInteger)orientation completion:(void (^)(void))completion;
@end

@protocol Accessibility <NSObject>
- (BOOL)loadAccessibility:(NSError **)error;
- (NSArray *)activeApplications;
- (NSDictionary *)defaultParameters;
- (NSDictionary *)attributesForElement:(id)element attributes:(NSArray *)attributes error:(NSError **)error;
@end

@protocol Snapshot <NSObject>
@property(readonly) NSUInteger elementType;
@property(readonly) NSString *label, *identifier, *placeholderValue;
@property(readonly) id value;
@property(readonly) CGRect frame;
@property(readonly) unsigned long long traits;
@property(readonly) BOOL hasKeyboardFocus;
@property(readonly) NSArray<id<Snapshot>> *children;
@end

@interface NSObject (XCUIAutomation)
+ (id)sharedSession;
+ (id)sharedDevice;
- (id<Accessibility>)accessibilityInterface;
- (id<Snapshot>)rootElementSnapshot;
- (id)accessibilityElement;
- (int)processIdentifier;
+ (NSSet *)axAttributesForElementSnapshotKeyPaths:(NSArray *)paths isMacOS:(BOOL)isMacOS;
- (id)initForTouchAtPoint:(CGPoint)point offset:(double)offset;
- (void)moveToPoint:(CGPoint)point atOffset:(double)offset;
- (void)liftUpAtOffset:(double)offset;
- (id)initForTextInput;
- (void)typeText:(NSString *)text atOffset:(double)offset typingSpeed:(NSUInteger)speed shouldRedact:(BOOL)redacted;
- (void)typeKey:(NSString *)key modifiers:(NSUInteger)modifiers atOffset:(double)offset;
- (id)initWithName:(NSString *)name;
- (void)addPointerEventPath:(id)path;
- (BOOL)synthesizeWithError:(NSError **)error;
@end

static const NSUInteger TYPING_SPEED = 1000;
/// Switches do not react to a finger that is quicker than this.
static const NSTimeInterval QUICKEST_TAP = 0.06;

@interface Device : NSObject
@end

@implementation Device {
    id<Session> _session;
    id<Accessibility> _accessibility;
    NSArray *_attributes;
    NSDictionary *_seen;
    NSInteger _changes;
    /// Whether what was seen last was not asked for yet.
    BOOL _isFresh;
    /// The app of the last look, if the system told all of it at once.
    id<Snapshot> _whole;
}

static void ignore(id self, SEL name, id notification, id element, id payload) {
}

- (instancetype)init {
    self = [super init];
    // What it does when an app says that something changed needs a test bundle, and waits for itself. Nothing here needs it.
    Method handle = class_getInstanceMethod(NSClassFromString(@"XCAXClient_iOS"),
                                            NSSelectorFromString(@"handleAccessibilityNotification:fromElement:payload:"));
    if (handle) method_setImplementation(handle, (IMP)ignore);
    _session = [NSClassFromString(@"XCTRunnerDaemonSession") sharedSession];
    _accessibility = [[NSClassFromString(@"XCUIDevice") sharedDevice] accessibilityInterface];
    NSError *error;
    if (!_session || ![_accessibility loadAccessibility:&error]) {
        [NSException raise:@"NoAutomation" format:@"%@", error ?: @"the automation service does not answer"];
    }
    NSArray *paths = @[ @"label", @"value", @"identifier", @"elementType", @"frame", @"placeholderValue", @"hasKeyboardFocus", @"traits" ];
    _attributes = [[NSClassFromString(@"XCElementSnapshot") axAttributesForElementSnapshotKeyPaths:paths isMacOS:NO] allObjects];
    return self;
}

- (id)answer:(NSDictionary *)asked {
    NSString *what = asked[@"do"];
    if ([what isEqual:@"look"]) return [self look];
    if ([what isEqual:@"wait"]) return [self waitSince:[asked[@"since"] integerValue] limit:[asked[@"limit"] doubleValue] / 1000];
    if ([what isEqual:@"touch"]) return [self touch:asked[@"path"] held:[asked[@"held"] doubleValue] / 1000];
    if ([what isEqual:@"type"]) return [self type:asked[@"text"]];
    if ([what isEqual:@"key"]) return [self key:asked[@"key"] modifiers:[asked[@"modifiers"] unsignedIntegerValue]];
    if ([what isEqual:@"prefer"]) return [self prefer:asked[@"settings"]];
    if ([what isEqual:@"tell"]) return [self tell:asked[@"of"]];
    if ([what isEqual:@"turn"]) return [self turn:[asked[@"orientation"] integerValue]];
    [NSException raise:@"Unknown" format:@"unknown request %@", what];
    return nil;
}

// --- what is there ---

/// The app in front. While the system asks something, that is the system itself.
- (id)front {
    return [_accessibility activeApplications].firstObject;
}

- (NSDictionary *)see {
    id front = [self front];
    NSDictionary *root = front ? [self describeAll:front] : nil;
    return root ? @{ @"pid" : @([front processIdentifier]), @"root" : root } : @{};
}

/// The element with all that is in it, or nil if the system does not say.
- (NSDictionary *)describeAll:(id)element {
    BOOL isRefused = NO;
    id<Snapshot> whole = [self ask:element depth:INT_MAX isRefused:&isRefused];
    if (whole) {
        _whole = whole;
        return [self describe:whole];
    }
    // One part whose process has ended is enough for that. The home screen has one after a long press on the status bar.
    id<Snapshot> top = isRefused ? [self ask:element depth:1 isRefused:&isRefused] : nil;
    if (!top) return nil;
    NSMutableDictionary *told = [[self describe:top] mutableCopy];
    NSMutableArray *children = [NSMutableArray new];
    for (id child in [self partsOf:element]) {
        NSDictionary *part = [self describeAll:child];
        if (part) [children addObject:part];
    }
    told[@"children"] = children;
    _whole = nil;
    return told;
}

- (NSArray *)partsOf:(id)element {
    id children = *(__unsafe_unretained id *)dlsym(RTLD_DEFAULT, "XC_kAXXCAttributeChildren");
    return [_accessibility attributesForElement:element attributes:@[ children ] error:nil][children];
}

/// What the system itself calls visible and accessible, for elements of the last look: each a list of positions, from the
/// app inwards. It is asked one by one, as a look with all of it takes seconds. Nothing where the system does not say, or
/// where the time was over.
- (id)tell:(NSArray<NSArray *> *)paths {
    void *visible = dlsym(RTLD_DEFAULT, "XC_kAXXCAttributeIsVisible");
    void *accessible = dlsym(RTLD_DEFAULT, "XC_kAXXCAttributeIsElement");
    NSMutableDictionary<NSString *, id> *names = [NSMutableDictionary new];
    if (visible) names[@"visible"] = *(__unsafe_unretained id *)visible;
    if (accessible) names[@"accessible"] = *(__unsafe_unretained id *)accessible;
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:5];
    NSMutableArray *told = [NSMutableArray new];
    for (NSArray *path in paths) {
        id element = _whole;
        for (NSNumber *position in path) {
            NSArray *children = [element children];
            element = position.unsignedIntegerValue < children.count ? children[position.unsignedIntegerValue] : nil;
        }
        NSMutableDictionary *about = [NSMutableDictionary new];
        if (names.count && end.timeIntervalSinceNow > 0 && [element respondsToSelector:@selector(accessibilityElement)]) {
            NSDictionary *said = [_accessibility attributesForElement:[element accessibilityElement] attributes:names.allValues error:nil];
            [names enumerateKeysAndObjectsUsingBlock:^(NSString *name, id key, BOOL *stop) {
              if (said[key]) about[name] = @([said[key] boolValue]);
            }];
        }
        [told addObject:about];
    }
    return told;
}

/// An app that is just starting or busy does not answer; the next look may.
- (id<Snapshot>)ask:(id)element depth:(int)depth isRefused:(BOOL *)isRefused {
    NSMutableDictionary *parameters = [[_accessibility defaultParameters] mutableCopy];
    parameters[@"maxDepth"] = @(depth);
    __block id<Snapshot> root;
    __block NSError *failed;
    dispatch_semaphore_t answered = dispatch_semaphore_create(0);
    [_session fetchSnapshotForElement:element
                           attributes:_attributes
                           parameters:parameters
                                reply:^(id result, NSError *error) {
                                  root = [result rootElementSnapshot];
                                  failed = error;
                                  dispatch_semaphore_signal(answered);
                                }];
    if (dispatch_semaphore_wait(answered, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC))) return nil;
    *isRefused = failed != nil;
    return failed ? nil : root;
}

- (void)update {
    _whole = nil;
    NSDictionary *seen = [self see];
    if (!_seen || ![seen isEqual:_seen]) _changes++;
    _seen = seen;
    _isFresh = YES;
}

- (id)look {
    if (!_isFresh) [self update];
    _isFresh = NO;
    NSMutableDictionary *told = [_seen mutableCopy];
    told[@"changes"] = @(_changes);
    return told;
}

- (id)waitSince:(NSInteger)since limit:(NSTimeInterval)limit {
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:limit];
    do {
        [self update];
        if (_changes != since) break;
        usleep(5000);
    } while (end.timeIntervalSinceNow > 0);
    return @(_changes);
}

- (NSDictionary *)describe:(id<Snapshot>)element {
    NSMutableDictionary *told = [NSMutableDictionary new];
    told[@"type"] = @(element.elementType);
    told[@"traits"] = @(element.traits);
    CGRect frame = element.frame;
    if (!CGRectIsInfinite(frame) && !CGRectIsNull(frame)) {
        told[@"box"] = @[ @(CGRectGetMinX(frame)), @(CGRectGetMinY(frame)), @(CGRectGetMaxX(frame)), @(CGRectGetMaxY(frame)) ];
    }
    if (element.label.length) told[@"label"] = element.label;
    if (element.identifier.length) told[@"id"] = element.identifier;
    if (element.placeholderValue.length) told[@"hint"] = element.placeholderValue;
    if (element.value) told[@"value"] = [element.value description];
    if (element.hasKeyboardFocus) told[@"focus"] = @YES;
    NSMutableArray *children = [NSMutableArray new];
    for (id<Snapshot> child in element.children) [children addObject:[self describe:child]];
    if (children.count) told[@"children"] = children;
    return told;
}

// --- touching it ---

- (id)perform:(id)path named:(NSString *)name {
    id record = [[NSClassFromString(@"XCSynthesizedEventRecord") alloc] initWithName:name];
    [record addPointerEventPath:path];
    NSError *error;
    if (![record synthesizeWithError:&error]) [NSException raise:@"Refused" format:@"the system refused the input: %@", error];
    _isFresh = NO;
    return @YES;
}

static CGPoint pointOf(NSArray *step) {
    return CGPointMake([step[0] doubleValue], [step[1] doubleValue]);
}

/// Moves a finger along `path`, a list of [x, y, milliseconds since the start], after resting on its beginning.
- (id)touch:(NSArray<NSArray *> *)path held:(NSTimeInterval)held {
    id finger = [[NSClassFromString(@"XCPointerEventPath") alloc] initForTouchAtPoint:pointOf(path[0]) offset:0];
    NSTimeInterval at = held;
    for (NSUInteger index = 1; index < path.count; index++) {
        at = held + [path[index][2] doubleValue] / 1000;
        [finger moveToPoint:pointOf(path[index]) atOffset:at];
    }
    [finger liftUpAtOffset:MAX(at, QUICKEST_TAP)];
    return [self perform:finger named:@"touch"];
}

- (id)type:(NSString *)text {
    id keys = [[NSClassFromString(@"XCPointerEventPath") alloc] initForTextInput];
    [keys typeText:text atOffset:0 typingSpeed:TYPING_SPEED shouldRedact:NO];
    return [self perform:keys named:@"type"];
}

- (id)key:(NSString *)key modifiers:(NSUInteger)modifiers {
    id keys = [[NSClassFromString(@"XCPointerEventPath") alloc] initForTextInput];
    [keys typeKey:key modifiers:modifiers atOffset:0];
    return [self perform:keys named:@"key"];
}

/// Sets what is on or off for all apps, a list of [domain, name, value].
- (id)prefer:(NSArray<NSArray *> *)settings {
    for (NSArray *setting in settings) {
        CFStringRef domain = (__bridge CFStringRef)setting[0];
        CFPreferencesSetAppValue((__bridge CFStringRef)setting[1], (__bridge CFPropertyListRef)setting[2], domain);
        CFPreferencesAppSynchronize(domain);
    }
    return @YES;
}

- (id)turn:(NSInteger)orientation {
    dispatch_semaphore_t turned = dispatch_semaphore_create(0);
    [_session updateDeviceOrientation:orientation
                           completion:^{
                             dispatch_semaphore_signal(turned);
                           }];
    return @(!dispatch_semaphore_wait(turned, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)));
}


@end

static void say(FILE *out, NSDictionary *answer) {
    NSData *line = [NSJSONSerialization dataWithJSONObject:answer options:0 error:nil];
    fwrite(line.bytes, 1, line.length, out);
    fputc('\n', out);
    fflush(out);
}

/// Answers one request a line until there are no more.
static void serve(Device *device, FILE *in, FILE *out) {
    say(out, @{ @"ok" : @"ready" });
    char *line = NULL;
    size_t size = 0;
    for (ssize_t length; (length = getline(&line, &size, in)) > 0;) {
        @autoreleasepool {
            NSData *data = [NSData dataWithBytes:line length:length];
            @try {
                say(out, @{ @"ok" : [device answer:[NSJSONSerialization JSONObjectWithData:data options:0 error:nil]] });
            } @catch (NSException *exception) {
                say(out, @{ @"error" : exception.reason ?: exception.name });
            }
        }
    }
    free(line);
}

#ifndef RUNNER
int main(int count, char **arguments) {
    @autoreleasepool {
        // Whatever else is printed in here is not an answer.
        FILE *out = fdopen(dup(STDOUT_FILENO), "w");
        dup2(STDERR_FILENO, STDOUT_FILENO);
        Device *device;
        @try {
            if (count < 2 || !dlopen(arguments[1], RTLD_NOW)) [NSException raise:@"NoFramework" format:@"%s", dlerror()];
            device = [Device new];
        } @catch (NSException *exception) {
            say(out, @{ @"error" : exception.reason });
            return 1;
        }
        serve(device, stdin, out);
    }
    return 0;
}
#endif

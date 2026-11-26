#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <libproc.h>

// Only inspect the transport controls in NetEase's own accessibility tree.
static id attribute(id element, NSString *key) {
    CFTypeRef value = NULL;
    if (element) AXUIElementCopyAttributeValue((__bridge AXUIElementRef)element,
                                               (__bridge CFStringRef)key, &value);
    return CFBridgingRelease(value);
}

static NSArray *children(id element) {
    return attribute(element, @"AXChildren") ?: @[];
}

static id footerFor(id element, int depth, int *budget) {
    if (!element || depth > 12 || --*budget < 0) return nil;
    if ([attribute(element, @"AXSubrole") isEqual:@"AXLandmarkContentInfo"]) return element;
    NSString *role = attribute(element, @"AXRole");
    if ([@[@"AXTable", @"AXList", @"AXOutline", @"AXRow"] containsObject:role ?: @""]) return nil;
    for (id child in children(element).reverseObjectEnumerator) {
        id found = footerFor(child, depth + 1, budget);
        if (found) return found;
    }
    return nil;
}

static NSNumber *clockSeconds(NSString *value) {
    if (![value isKindOfClass:NSString.class]) return nil;
    NSArray *parts = [value componentsSeparatedByString:@":"];
    if (parts.count < 2 || parts.count > 3) return nil;
    NSInteger total = 0;
    NSCharacterSet *invalid = NSCharacterSet.decimalDigitCharacterSet.invertedSet;
    for (NSString *part in parts) {
        if (!part.length || [part rangeOfCharacterFromSet:invalid].location != NSNotFound) return nil;
        total = total * 60 + part.integerValue;
    }
    return @(total);
}

static void describeTrack(id group, int depth, NSMutableArray *names, NSMutableArray *artists) {
    if (depth > 5) return;
    NSString *role = attribute(group, @"AXRole");
    if ([role isEqual:@"AXLink"]) {
        id artist = attribute(group, @"AXTitle");
        if ([artist isKindOfClass:NSString.class] && [artist length]) [artists addObject:artist];
        return;
    }
    if ([role isEqual:@"AXStaticText"]) {
        NSString *name = attribute(group, @"AXValue");
        if (![name isKindOfClass:NSString.class]) return;
        name = [name stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
        if (!name.length || [name isEqual:@"-"] || [name isEqual:@"/"]) return;
        // The footer may expose some artists as plain text and others as links.
        if (names.count) [artists addObject:name];
        else [names addObject:name];
        return;
    }
    // Badges/controls in the artwork area can have their own text, for example "VIP".
    if ([role isEqual:@"AXGroup"] && ![attribute(group, @"AXDescription") length])
        for (id child in children(group)) describeTrack(child, depth + 1, names, artists);
}

// Shared by the reader and transport actions under the same lock.
static id footer;
static NSArray *transportControls(NSRunningApplication *app) {
    static pid_t previousPid;
    if (previousPid != app.processIdentifier) { footer = nil; previousPid = app.processIdentifier; }
    NSArray *controls = children(footer);
    if (!controls.count) {
        id root = CFBridgingRelease(AXUIElementCreateApplication(previousPid));
        AXUIElementSetMessagingTimeout((__bridge AXUIElementRef)root, 0.3);
        int budget = 220;
        for (id window in attribute(root, @"AXWindows")) {
            footer = footerFor(window, 0, &budget);
            if (footer) break;
        }
        controls = children(footer);
    }
    return controls;
}

static NSDictionary *snapshot(void) {
    NSRunningApplication *app = [NSRunningApplication runningApplicationsWithBundleIdentifier:@"com.netease.163music"].firstObject;
    if (!app) { footer = nil; return @{}; }
    if (!AXIsProcessTrusted()) return @{@"running": @YES, @"needsAccess": @YES};
    NSArray *controls = transportControls(app);
    NSMutableArray *times = [NSMutableArray array], *names = [NSMutableArray array], *artists = [NSMutableArray array];
    BOOL playing = NO, sawTransport = NO;
    for (id control in controls) {
        NSString *role = attribute(control, @"AXRole");
        if ([role isEqual:@"AXButton"]) {
            NSString *label = attribute(control, @"AXTitle");
            if ([label isEqual:@"play"] || [label isEqual:@"pause"]) {
                sawTransport = YES;
                playing = [label isEqual:@"pause"];
            }
        } else if ([role isEqual:@"AXStaticText"]) {
            NSNumber *t = clockSeconds(attribute(control, @"AXValue"));
            if (t) [times addObject:t];
        } else if (!sawTransport && [role isEqual:@"AXGroup"] && !names.count) {
            describeTrack(control, 0, names, artists);
        }
    }
    if (!sawTransport) { footer = nil; return @{@"running": @YES}; }
    if (!playing || !names.count || times.count < 2)
        return @{@"running": @YES, @"connected": @YES, @"playing": @(playing)};
    return @{@"running": @YES, @"connected": @YES, @"playing": @YES, @"title": names.firstObject, @"artist": [artists componentsJoinedByString:@" / "],
             @"position": times[0], @"duration": times[1]};
}

char *kuro_netease_snapshot(void) {
    @autoreleasepool {
        @synchronized(NSRunningApplication.class) {
            NSData *data = [NSJSONSerialization dataWithJSONObject:snapshot() options:0 error:nil];
            NSString *json = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
            return strdup(json.UTF8String ?: "{}");
        }
    }
}
void kuro_free_snapshot(char *value) { free(value); }

bool kuro_netease_press(const char *button) {
    @autoreleasepool {
        @synchronized(NSRunningApplication.class) {
            NSRunningApplication *app = [NSRunningApplication runningApplicationsWithBundleIdentifier:@"com.netease.163music"].firstObject;
            if (!app || !AXIsProcessTrusted()) return false;
            NSString *wanted = [NSString stringWithUTF8String:button];
            for (id c in transportControls(app)) {
                if (![attribute(c, @"AXRole") isEqual:@"AXButton"]) continue;
                NSString *label = attribute(c, @"AXTitle");
                if ([label isEqual:wanted])
                    return AXUIElementPerformAction((__bridge AXUIElementRef)c, kAXPressAction) == kAXErrorSuccess;
                if (([wanted isEqual:@"pause"] && [label isEqual:@"play"]) ||
                    ([wanted isEqual:@"play"] && [label isEqual:@"pause"])) return true;
            }
            footer = nil;
            return false;
        }
    }
}

// Called only for a lyric lookup. NetEase can prefetch other tracks, so the
// caller verifies these candidate IDs against the playback bar before use.
char *kuro_netease_open_song_ids(void) {
    @autoreleasepool {
        NSRunningApplication *app = [NSRunningApplication runningApplicationsWithBundleIdentifier:@"com.netease.163music"].firstObject;
        if (!app) return strdup("[]");
        pid_t pid = app.processIdentifier;
        int size = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, NULL, 0);
        if (size <= 0 || size > 8 * 1024 * 1024) return strdup("[]");
        NSMutableData *storage = [NSMutableData dataWithLength:size + 32 * sizeof(struct proc_fdinfo)];
        struct proc_fdinfo *fds = storage.mutableBytes;
        int bytes = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, fds, (int)storage.length);
        NSMutableOrderedSet *ids = [NSMutableOrderedSet orderedSet];
        for (int i = 0; i < bytes / (int)sizeof(*fds); ++i) {
            if (fds[i].proc_fdtype != PROX_FDTYPE_VNODE) continue;
            struct vnode_fdinfowithpath info;
            if (proc_pidfdinfo(pid, fds[i].proc_fd, PROC_PIDFDVNODEPATHINFO, &info, sizeof(info)) != sizeof(info)) continue;
            NSString *path = [NSString stringWithUTF8String:info.pvip.vip_path];
            if (![path.stringByDeletingLastPathComponent.lastPathComponent isEqual:@"online_play_cache"]) continue;
            NSString *file = path.lastPathComponent;
            if (![file hasSuffix:@".uc"] && ![file hasSuffix:@".uc!"]) continue;
            NSRange sep = [file rangeOfString:@"-_-_"];
            if (sep.location == NSNotFound || !sep.location || sep.location > 18) continue;
            NSString *prefix = [file substringToIndex:sep.location];
            if ([prefix rangeOfCharacterFromSet:NSCharacterSet.decimalDigitCharacterSet.invertedSet].location != NSNotFound) continue;
            if (prefix.longLongValue > 0) [ids addObject:@(prefix.longLongValue)];
        }
        NSData *data = [NSJSONSerialization dataWithJSONObject:ids.array options:0 error:nil];
        return strdup([[[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] UTF8String] ?: "[]");
    }
}

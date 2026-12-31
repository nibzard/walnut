#import <UIKit/UIKit.h>

int walnut_probe(const char *directory);

static void probeShow(UIWindow *window, NSString *text) {
    UILabel *label = [[UILabel alloc] initWithFrame:window.bounds];
    label.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
    label.numberOfLines = 0;
    label.textAlignment = NSTextAlignmentCenter;
    label.font = [UIFont monospacedSystemFontOfSize:16 weight:UIFontWeightRegular];
    label.text = text;
    window.rootViewController = [[UIViewController alloc] init];
    window.rootViewController.view.backgroundColor = UIColor.systemOrangeColor;
    [window.rootViewController.view addSubview:label];
}

static int probeRun(UIWindow *window) {
    NSString *documents = NSSearchPathForDirectoriesInDomains(
        NSDocumentDirectory, NSUserDomainMask, YES).firstObject;
    NSError *error = nil;
    if (![NSFileManager.defaultManager createDirectoryAtPath:documents
                                           withIntermediateDirectories:YES
                                                            attributes:nil
                                                                 error:&error]) {
        fprintf(stderr, "probe: cannot create %s: %s\n", documents.UTF8String,
            error.localizedDescription.UTF8String);
        return 1;
    }
    NSString *run = [documents stringByAppendingPathComponent:NSUUID.UUID.UUIDString];
    if (![NSFileManager.defaultManager createDirectoryAtPath:run
                                           withIntermediateDirectories:YES
                                                            attributes:nil
                                                                 error:&error]) {
        fprintf(stderr, "probe: cannot create %s: %s\n", run.UTF8String,
            error.localizedDescription.UTF8String);
        return 1;
    }
    int code = walnut_probe(run.fileSystemRepresentation);
    NSString *marker = [NSString stringWithFormat:@"code %d\n", code];
    NSString *path = [documents stringByAppendingPathComponent:@"probe.result"];
    if (![marker writeToFile:path atomically:YES encoding:NSUTF8StringEncoding error:&error]) {
        fprintf(stderr, "probe: cannot write the marker: %s\n",
            error.localizedDescription.UTF8String);
        return 1;
    }
    probeShow(window, [NSString stringWithFormat:@"code %d\n%@", code, run.lastPathComponent]);
    return 0;
}

@interface ProbeSceneDelegate : UIResponder <UIWindowSceneDelegate>
@property (strong, nonatomic) UIWindow *window;
@end

@implementation ProbeSceneDelegate

- (void)scene:(UIScene *)scene
    willConnectToSession:(UISceneSession *)session
                 options:(UISceneConnectionOptions *)connectionOptions {
    self.window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene *)scene];
    self.window.frame = ((UIWindowScene *)scene).coordinateSpace.bounds;
    probeShow(self.window, @"Checking Walnut…");
    [self.window makeKeyAndVisible];
    int failed = probeRun(self.window);
    if (failed) {
        probeShow(self.window, @"probe failed, see the log");
    }
}

@end

@interface ProbeDelegate : UIResponder <UIApplicationDelegate>
@end

@implementation ProbeDelegate
@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(ProbeDelegate.class));
    }
}

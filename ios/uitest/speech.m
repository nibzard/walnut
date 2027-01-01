#import <AVFAudio/AVFAudio.h>
#import <mach/mach_time.h>
#import <objc/runtime.h>

@interface SpokenInput : NSObject
@property(nonatomic) AVAudioPCMBuffer *speech;
@property(nonatomic) dispatch_source_t timer;
@property(nonatomic, copy) AVAudioNodeTapBlock tap;
@property(nonatomic) AVAudioFrameCount position;
@end

@implementation SpokenInput

+ (instancetype)shared {
    static SpokenInput *shared;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        shared = [SpokenInput new];
        NSURL *url = [NSURL fileURLWithPath:NSProcessInfo.processInfo.environment[@"WALNUT_SPEECH"]];
        AVAudioFile *file = [[AVAudioFile alloc] initForReading:url error:nil];
        shared.speech = [[AVAudioPCMBuffer alloc] initWithPCMFormat:file.processingFormat frameCapacity:(AVAudioFrameCount)file.length];
        [file readIntoBuffer:shared.speech error:nil];
    });
    return shared;
}

- (AVAudioFormat *)outputFormatForBus:(AVAudioNodeBus)bus {
    return self.speech.format;
}

- (void)installTapOnBus:(AVAudioNodeBus)bus bufferSize:(AVAudioFrameCount)size format:(AVAudioFormat *)format block:(AVAudioNodeTapBlock)block {
    self.tap = block;
    self.position = 0;
}

- (void)removeTapOnBus:(AVAudioNodeBus)bus {
    self.tap = nil;
}

- (void)speak {
    AVAudioFrameCount size = (AVAudioFrameCount)(self.speech.format.sampleRate / 10);
    self.timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_global_queue(QOS_CLASS_USER_INTERACTIVE, 0));
    dispatch_source_set_timer(self.timer, DISPATCH_TIME_NOW, NSEC_PER_SEC / 10, 0);
    dispatch_source_set_event_handler(self.timer, ^{
        AVAudioNodeTapBlock tap = self.tap;
        if (!tap) return;
        AVAudioPCMBuffer *chunk = [[AVAudioPCMBuffer alloc] initWithPCMFormat:self.speech.format frameCapacity:size];
        chunk.frameLength = size;
        for (AVAudioFrameCount i = 0; i < size; i++) {
            AVAudioFrameCount at = self.position + i;
            chunk.floatChannelData[0][i] = at < self.speech.frameLength ? self.speech.floatChannelData[0][at] : 0;
        }
        self.position += size;
        tap(chunk, [AVAudioTime timeWithHostTime:mach_absolute_time()]);
    });
    dispatch_resume(self.timer);
}

- (void)hush {
    if (self.timer) dispatch_source_cancel(self.timer);
    self.timer = nil;
}

@end

__attribute__((constructor)) static void replaceMicrophone(void) {
    if (!NSProcessInfo.processInfo.environment[@"WALNUT_SPEECH"]) return;
    Class engine = AVAudioEngine.class;
    void (^replace)(SEL, id) = ^(SEL name, id block) {
        method_setImplementation(class_getInstanceMethod(engine, name), imp_implementationWithBlock(block));
    };
    replace(@selector(inputNode), ^id(id self) { return SpokenInput.shared; });
    replace(@selector(prepare), ^(id self) {});
    replace(@selector(startAndReturnError:), ^BOOL(id self, NSError **error) {
        [SpokenInput.shared speak];
        return YES;
    });
    replace(@selector(stop), ^(id self) { [SpokenInput.shared hush]; });
}

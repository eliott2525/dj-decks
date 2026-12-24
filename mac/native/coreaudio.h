// Just the parts of CoreAudio used by sound.c, written by hand for Clang on Linux.
// With the SDK installed, the same lines compare every number, layout and function here with the real ones, because a wrong
// number would compile and then fail silently on a Mac. `clang -fsyntax-only native/sound.c` on a Mac is the whole check.
#ifdef DECKS_CROSS
#define NULL ((void *)0)
typedef int OSStatus;
typedef unsigned char Boolean;
typedef unsigned char UInt8;
typedef short SInt16;
typedef unsigned int UInt32;
typedef unsigned long long UInt64;
typedef float Float32;
typedef double Float64;

typedef const void *CFTypeRef;
typedef const struct __CFString *CFStringRef;
typedef long CFIndex;
typedef UInt32 CFStringEncoding;

typedef UInt32 AudioObjectID, AudioDeviceID, AudioStreamID;
typedef struct { UInt32 mSelector, mScope, mElement; } AudioObjectPropertyAddress;
typedef struct { Float64 mMinimum, mMaximum; } AudioValueRange;
typedef struct { void *mInputData; UInt32 mInputDataSize; void *mOutputData; UInt32 mOutputDataSize; } AudioValueTranslation;
typedef struct { UInt32 mNumberChannels, mDataByteSize; void *mData; } AudioBuffer;
typedef struct { UInt32 mNumberBuffers; AudioBuffer mBuffers[1]; } AudioBufferList;
typedef struct {
    Float64 mSampleRate;
    UInt32 mFormatID, mFormatFlags, mBytesPerPacket, mFramesPerPacket, mBytesPerFrame, mChannelsPerFrame, mBitsPerChannel;
    UInt32 mReserved;
} AudioStreamBasicDescription;
typedef struct {
    SInt16 mSubframes, mSubframeDivisor;
    UInt32 mCounter, mType, mFlags;
    SInt16 mHours, mMinutes, mSeconds, mFrames;
} SMPTETime;
typedef struct {
    Float64 mSampleTime;
    UInt64 mHostTime;
    Float64 mRateScalar;
    UInt64 mWordClockTime;
    SMPTETime mSMPTETime;
    UInt32 mFlags, mReserved;
} AudioTimeStamp;

typedef struct OpaqueAudioComponent *AudioComponent;
typedef struct OpaqueAudioComponentInstance *AudioUnit;
typedef struct {
    UInt32 componentType, componentSubType, componentManufacturer, componentFlags, componentFlagsMask;
} AudioComponentDescription;
typedef OSStatus (*AURenderCallback)(void *context, UInt32 *flags, const AudioTimeStamp *time, UInt32 bus, UInt32 frames,
                                     AudioBufferList *data);
typedef struct { AURenderCallback inputProc; void *inputProcRefCon; } AURenderCallbackStruct;

extern void *memset(void *to, int value, unsigned long bytes);

#define NUMBER(name, value) enum { name = value };
#else
#include <AudioToolbox/AudioToolbox.h>
#include <CoreAudio/CoreAudio.h>
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach_time.h>
#include <string.h>
#define NUMBER(name, value) _Static_assert(name == value, #name);
#endif

NUMBER(kCFStringEncodingUTF8, 0x08000100)
NUMBER(kAudioObjectUnknown, 0)
NUMBER(kAudioObjectSystemObject, 1)
NUMBER(kAudioObjectPropertyScopeGlobal, 'glob')
NUMBER(kAudioObjectPropertyScopeOutput, 'outp')
NUMBER(kAudioObjectPropertyElementMain, 0)
NUMBER(kAudioObjectPropertyName, 'lnam')
NUMBER(kAudioHardwarePropertyDevices, 'dev#')
NUMBER(kAudioHardwarePropertyDefaultOutputDevice, 'dOut')
NUMBER(kAudioHardwarePropertyRunLoop, 'rnlp')
NUMBER(kAudioDevicePropertyDeviceUID, 'uid ')
NUMBER(kAudioDevicePropertyDeviceIsAlive, 'livn')
NUMBER(kAudioDevicePropertyTransportType, 'tran')
NUMBER(kAudioDevicePropertyNominalSampleRate, 'nsrt')
NUMBER(kAudioDevicePropertyStreamConfiguration, 'slay')
NUMBER(kAudioDevicePropertyStreams, 'stm#')
NUMBER(kAudioDevicePropertyLatency, 'ltnc')
NUMBER(kAudioStreamPropertyLatency, 'ltnc')
NUMBER(kAudioDevicePropertyBufferFrameSize, 'fsiz')
NUMBER(kAudioDevicePropertyBufferFrameSizeRange, 'fsz#')
NUMBER(kAudioDevicePropertyDataSource, 'ssrc')
NUMBER(kAudioDevicePropertyDataSources, 'ssc#')
NUMBER(kAudioDevicePropertyDataSourceNameForIDCFString, 'lscn')
NUMBER(kAudioFormatLinearPCM, 'lpcm')
NUMBER(kAudioFormatFlagIsFloat, 1)
NUMBER(kAudioFormatFlagIsPacked, 8)
NUMBER(kAudioTimeStampHostTimeValid, 2)
NUMBER(kAudioUnitType_Output, 'auou')
NUMBER(kAudioUnitSubType_HALOutput, 'ahal')
NUMBER(kAudioUnitManufacturer_Apple, 'appl')
NUMBER(kAudioUnitScope_Global, 0)
NUMBER(kAudioUnitScope_Input, 1)
NUMBER(kAudioUnitProperty_StreamFormat, 8)
NUMBER(kAudioUnitProperty_MaximumFramesPerSlice, 14)
NUMBER(kAudioUnitProperty_SetRenderCallback, 23)
NUMBER(kAudioOutputUnitProperty_CurrentDevice, 2000)
#undef NUMBER

#define SIZE(type, bytes) _Static_assert(sizeof(type) == bytes, #type);
#define PLACE(type, field, bytes) _Static_assert(__builtin_offsetof(type, field) == bytes, #type "." #field);
SIZE(OSStatus, 4)
SIZE(Boolean, 1)
SIZE(CFIndex, 8)
SIZE(CFStringEncoding, 4)
SIZE(AudioObjectID, 4)
SIZE(AudioObjectPropertyAddress, 12)
PLACE(AudioObjectPropertyAddress, mSelector, 0)
PLACE(AudioObjectPropertyAddress, mScope, 4)
PLACE(AudioObjectPropertyAddress, mElement, 8)
SIZE(AudioValueRange, 16)
PLACE(AudioValueRange, mMinimum, 0)
PLACE(AudioValueRange, mMaximum, 8)
SIZE(AudioValueTranslation, 32)
PLACE(AudioValueTranslation, mInputData, 0)
PLACE(AudioValueTranslation, mInputDataSize, 8)
PLACE(AudioValueTranslation, mOutputData, 16)
PLACE(AudioValueTranslation, mOutputDataSize, 24)
SIZE(AudioBuffer, 16)
PLACE(AudioBuffer, mNumberChannels, 0)
PLACE(AudioBuffer, mDataByteSize, 4)
PLACE(AudioBuffer, mData, 8)
SIZE(AudioBufferList, 24)
PLACE(AudioBufferList, mNumberBuffers, 0)
PLACE(AudioBufferList, mBuffers, 8)
SIZE(AudioStreamBasicDescription, 40)
PLACE(AudioStreamBasicDescription, mSampleRate, 0)
PLACE(AudioStreamBasicDescription, mFormatID, 8)
PLACE(AudioStreamBasicDescription, mFormatFlags, 12)
PLACE(AudioStreamBasicDescription, mBytesPerPacket, 16)
PLACE(AudioStreamBasicDescription, mFramesPerPacket, 20)
PLACE(AudioStreamBasicDescription, mBytesPerFrame, 24)
PLACE(AudioStreamBasicDescription, mChannelsPerFrame, 28)
PLACE(AudioStreamBasicDescription, mBitsPerChannel, 32)
SIZE(AudioTimeStamp, 64)
PLACE(AudioTimeStamp, mHostTime, 8)
PLACE(AudioTimeStamp, mFlags, 56)
SIZE(AudioComponentDescription, 20)
PLACE(AudioComponentDescription, componentType, 0)
PLACE(AudioComponentDescription, componentSubType, 4)
PLACE(AudioComponentDescription, componentManufacturer, 8)
PLACE(AudioComponentDescription, componentFlags, 12)
PLACE(AudioComponentDescription, componentFlagsMask, 16)
SIZE(AURenderCallbackStruct, 16)
PLACE(AURenderCallbackStruct, inputProc, 0)
PLACE(AURenderCallbackStruct, inputProcRefCon, 8)
#undef SIZE
#undef PLACE

// C allows a function to be declared twice only when both say the same.
extern UInt64 mach_absolute_time(void);
extern UInt64 mach_continuous_time(void);
extern void CFRelease(CFTypeRef object);
extern Boolean CFStringGetCString(CFStringRef text, char *to, CFIndex size, CFStringEncoding encoding);
extern OSStatus AudioObjectGetPropertyData(AudioObjectID object, const AudioObjectPropertyAddress *what,
                                           UInt32 qualifier_size, const void *qualifier, UInt32 *size, void *to);
extern OSStatus AudioObjectSetPropertyData(AudioObjectID object, const AudioObjectPropertyAddress *what,
                                           UInt32 qualifier_size, const void *qualifier, UInt32 size, const void *from);
typedef OSStatus (*AudioObjectPropertyListenerProc)(AudioObjectID object, UInt32 count,
                                                    const AudioObjectPropertyAddress *what, void *context);
extern OSStatus AudioObjectAddPropertyListener(AudioObjectID object, const AudioObjectPropertyAddress *what,
                                               AudioObjectPropertyListenerProc call, void *context);
extern OSStatus AudioObjectRemovePropertyListener(AudioObjectID object, const AudioObjectPropertyAddress *what,
                                                  AudioObjectPropertyListenerProc call, void *context);
extern AudioComponent AudioComponentFindNext(AudioComponent after, const AudioComponentDescription *what);
extern OSStatus AudioComponentInstanceNew(AudioComponent component, AudioUnit *unit);
extern OSStatus AudioComponentInstanceDispose(AudioUnit unit);
extern OSStatus AudioUnitSetProperty(AudioUnit unit, UInt32 what, UInt32 scope, UInt32 element, const void *from,
                                     UInt32 size);
extern OSStatus AudioUnitInitialize(AudioUnit unit);
extern OSStatus AudioUnitUninitialize(AudioUnit unit);
extern OSStatus AudioOutputUnitStart(AudioUnit unit);
extern OSStatus AudioOutputUnitStop(AudioUnit unit);

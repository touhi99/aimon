#include "sensors.h"

#include <CoreFoundation/CoreFoundation.h>
#include <IOKit/IOCFPlugIn.h>
#include <IOKit/IOKitLib.h>
#include <IOKit/hidsystem/IOHIDEventSystemClient.h>
#include <IOKit/hidsystem/IOHIDServiceClient.h>
#include <libproc.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/sysctl.h>

typedef struct IOReportSubscription *IOReportSubscriptionRef;
CFMutableDictionaryRef IOReportCopyChannelsInGroup(CFStringRef, CFStringRef, uint64_t, uint64_t, uint64_t);
IOReportSubscriptionRef IOReportCreateSubscription(void *, CFMutableDictionaryRef, CFMutableDictionaryRef *, uint64_t, CFTypeRef);
CFDictionaryRef IOReportCreateSamples(IOReportSubscriptionRef, CFMutableDictionaryRef, CFTypeRef);
CFDictionaryRef IOReportCreateSamplesDelta(CFDictionaryRef, CFDictionaryRef, CFTypeRef);
CFStringRef IOReportChannelGetChannelName(CFDictionaryRef);
int64_t IOReportSimpleGetIntegerValue(CFDictionaryRef, int);

IOHIDEventSystemClientRef IOHIDEventSystemClientCreate(CFAllocatorRef);
int IOHIDEventSystemClientSetMatching(IOHIDEventSystemClientRef, CFDictionaryRef);
CFTypeRef IOHIDServiceClientCopyEvent(IOHIDServiceClientRef, int64_t, int32_t, int64_t);
double IOHIDEventGetFloatValue(CFTypeRef, int32_t);

double sensor_gpu_joules_since_last(void) {
    static IOReportSubscriptionRef subscription;
    static CFMutableDictionaryRef channels;
    static CFDictionaryRef previous;
    if (!subscription) {
        CFMutableDictionaryRef wanted = IOReportCopyChannelsInGroup(CFSTR("Energy Model"), NULL, 0, 0, 0);
        if (!wanted) return NAN;
        subscription = IOReportCreateSubscription(NULL, wanted, &channels, 0, NULL);
        CFRelease(wanted);
        if (!subscription) return NAN;
    }
    CFDictionaryRef current = IOReportCreateSamples(subscription, channels, NULL);
    if (!current) return NAN;
    double joules = NAN;
    if (previous) {
        CFDictionaryRef delta = IOReportCreateSamplesDelta(previous, current, NULL);
        CFArrayRef list = delta ? CFDictionaryGetValue(delta, CFSTR("IOReportChannels")) : NULL;
        for (CFIndex i = 0; list && i < CFArrayGetCount(list); i++) {
            CFDictionaryRef channel = CFArrayGetValueAtIndex(list, i);
            CFStringRef name = IOReportChannelGetChannelName(channel);
            if (name && CFEqual(name, CFSTR("GPU Energy"))) {
                joules = (double)IOReportSimpleGetIntegerValue(channel, 0) / 1e9;
            }
        }
        if (delta) CFRelease(delta);
        CFRelease(previous);
    }
    previous = current;
    return joules;
}

typedef struct {
    uint32_t key;
    uint8_t version[6];
    uint16_t release;
    uint32_t limits[4];
    struct {
        uint32_t size;
        uint32_t type;
        uint8_t attributes;
    } info;
    uint8_t result;
    uint8_t status;
    uint8_t command;
    uint32_t index;
    uint8_t bytes[32];
} SMCMessage;

_Static_assert(sizeof(SMCMessage) == 80, "AppleSMC expects an 80-byte message");

static bool smc_call(io_connect_t connection, SMCMessage *in, SMCMessage *out) {
    size_t size = sizeof(SMCMessage);
    return IOConnectCallStructMethod(connection, 2, in, sizeof(SMCMessage), out, &size) == KERN_SUCCESS && out->result == 0;
}

double sensor_smc_value(const char *key) {
    static io_connect_t connection;
    if (!connection) {
        io_service_t service = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSMC"));
        if (!service) return NAN;
        kern_return_t opened = IOServiceOpen(service, mach_task_self(), 0, &connection);
        IOObjectRelease(service);
        if (opened != KERN_SUCCESS) return NAN;
    }
    if (strlen(key) != 4) return NAN;
    SMCMessage in = {0}, out = {0};
    in.key = (uint32_t)key[0] << 24 | (uint32_t)key[1] << 16 | (uint32_t)key[2] << 8 | (uint32_t)key[3];
    in.command = 9;
    if (!smc_call(connection, &in, &out)) return NAN;
    uint32_t size = out.info.size;
    in.info.size = size;
    in.command = 5;
    if (!smc_call(connection, &in, &out)) return NAN;
    if (size == 1) return out.bytes[0];
    if (size != 4) return NAN;
    float value;
    memcpy(&value, out.bytes, sizeof value);
    return value;
}

static CFDictionaryRef number_pair(CFStringRef first, int a, CFStringRef second, int b) {
    CFNumberRef values[2] = {CFNumberCreate(NULL, kCFNumberIntType, &a), CFNumberCreate(NULL, kCFNumberIntType, &b)};
    CFStringRef keys[2] = {first, second};
    CFDictionaryRef pair = CFDictionaryCreate(NULL, (const void **)keys, (const void **)values, 2,
                                              &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    CFRelease(values[0]);
    CFRelease(values[1]);
    return pair;
}

SensorTemperatures sensor_temperatures(void) {
    enum { temperature_event = 15 };
    static IOHIDEventSystemClientRef client;
    static CFArrayRef services;
    SensorTemperatures out = {NAN, NAN};
    if (!client) {
        client = IOHIDEventSystemClientCreate(NULL);
        if (!client) return out;
        CFDictionaryRef matching = number_pair(CFSTR("PrimaryUsagePage"), 0xff00, CFSTR("PrimaryUsage"), 5);
        IOHIDEventSystemClientSetMatching(client, matching);
        CFRelease(matching);
        services = IOHIDEventSystemClientCopyServices(client);
    }
    double chip = 0, drive = 0;
    int chips = 0, drives = 0;
    for (CFIndex i = 0; services && i < CFArrayGetCount(services); i++) {
        IOHIDServiceClientRef service = (IOHIDServiceClientRef)CFArrayGetValueAtIndex(services, i);
        CFStringRef name = IOHIDServiceClientCopyProperty(service, CFSTR("Product"));
        if (!name) continue;
        bool is_chip = CFStringFind(name, CFSTR("tdie"), 0).location != kCFNotFound;
        bool is_drive = CFStringHasPrefix(name, CFSTR("NAND"));
        CFRelease(name);
        if (!is_chip && !is_drive) continue;
        CFTypeRef event = IOHIDServiceClientCopyEvent(service, temperature_event, 0, 0);
        if (!event) continue;
        double celsius = IOHIDEventGetFloatValue(event, temperature_event << 16);
        CFRelease(event);
        if (celsius <= 0 || celsius > 130) continue;
        if (is_chip) {
            chip += celsius;
            chips++;
        } else {
            drive += celsius;
            drives++;
        }
    }
    if (chips) out.chip = chip / chips;
    if (drives) out.drive = drive / drives;
    return out;
}

typedef struct {
    IUNKNOWN_C_GUTS;
    UInt16 version;
    UInt16 revision;
    IOReturn (*read_data)(void *, void *);
} SMARTInterface;

static CFDictionaryRef smart_capable_service(void) {
    CFMutableDictionaryRef matching = CFDictionaryCreateMutable(NULL, 1, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    const void *key = CFSTR("NVMe SMART Capable"), *value = kCFBooleanTrue;
    CFDictionaryRef property = CFDictionaryCreate(NULL, &key, &value, 1, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    CFDictionarySetValue(matching, CFSTR(kIOPropertyMatchKey), property);
    CFRelease(property);
    return matching;
}

bool sensor_drive_health(SensorDriveHealth *out) {
    CFUUIDRef client = CFUUIDGetConstantUUIDWithBytes(NULL, 0xAA, 0x0F, 0xA6, 0xF9, 0xC2, 0xD6, 0x45, 0x7F, 0xB1, 0x0B, 0x59, 0xA1, 0x32, 0x53, 0x29, 0x2F);
    CFUUIDRef interface = CFUUIDGetConstantUUIDWithBytes(NULL, 0xCC, 0xD1, 0xDB, 0x19, 0xFD, 0x9A, 0x4D, 0xAF, 0xBF, 0x95, 0x12, 0x45, 0x4B, 0x23, 0x0A, 0xB6);
    io_service_t service = IOServiceGetMatchingService(kIOMainPortDefault, smart_capable_service());
    if (!service) return false;
    IOCFPlugInInterface **plugin = NULL;
    SInt32 score = 0;
    kern_return_t made = IOCreatePlugInInterfaceForService(service, client, kIOCFPlugInInterfaceID, &plugin, &score);
    IOObjectRelease(service);
    if (made != KERN_SUCCESS || !plugin) return false;
    SMARTInterface **smart = NULL;
    (*plugin)->QueryInterface(plugin, CFUUIDGetUUIDBytes(interface), (void *)&smart);
    bool ok = false;
    if (smart) {
        _Alignas(16) uint8_t log[512] = {0};
        if ((*smart)->read_data(smart, log) == kIOReturnSuccess) {
            uint64_t units;
            memcpy(&units, log + 48, sizeof units);
            *out = (SensorDriveHealth){.percent_used = log[5], .spare = log[3], .warning = log[0], .written_bytes = (double)units * 512000};
            ok = true;
        }
        (*smart)->Release(smart);
    }
    IODestroyPlugInInterface(plugin);
    return ok;
}

int sensor_processes(SensorProcess *out, int capacity) {
    pid_t pids[8192];
    int total = proc_listallpids(pids, sizeof pids);
    int count = 0;
    for (int i = 0; i < total && count < capacity; i++) {
        struct rusage_info_v6 usage;
        if (proc_pid_rusage(pids[i], RUSAGE_INFO_V6, (rusage_info_t *)&usage) != 0) continue;
        out[count++] = (SensorProcess){
            .pid = pids[i],
            .started = usage.ri_proc_start_abstime,
            .energy_nj = usage.ri_energy_nj,
            .footprint = usage.ri_phys_footprint,
            .written = usage.ri_diskio_byteswritten,
        };
    }
    return count;
}

bool sensor_process_title(pid_t pid, char *out, int capacity) {
    int name[3] = {CTL_KERN, KERN_PROCARGS2, pid};
    size_t size = 0;
    if (sysctl(name, 3, NULL, &size, NULL, 0) != 0 || size <= sizeof(int)) return false;
    char *buffer = malloc(size + 1);
    if (!buffer) return false;
    bool ok = sysctl(name, 3, buffer, &size, NULL, 0) == 0 && size > sizeof(int);
    if (ok) {
        buffer[size] = 0;
        char *end = buffer + size, *cursor = buffer + sizeof(int);
        cursor += strlen(cursor);
        while (cursor < end && *cursor == 0) cursor++;
        strlcpy(out, cursor < end ? cursor : "", (size_t)capacity);
    }
    free(buffer);
    return ok;
}

bool sensor_process_folder(pid_t pid, char *out, int capacity) {
    struct proc_vnodepathinfo info;
    if (proc_pidinfo(pid, PROC_PIDVNODEPATHINFO, 0, &info, sizeof info) != sizeof info) return false;
    strlcpy(out, info.pvi_cdir.vip_path, (size_t)capacity);
    return true;
}

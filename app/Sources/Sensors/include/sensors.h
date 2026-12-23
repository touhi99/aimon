#ifndef SENSORS_H
#define SENSORS_H

#include <stdbool.h>
#include <stdint.h>
#include <sys/types.h>

typedef struct {
    pid_t pid;
    uint64_t started;
    uint64_t energy_nj;
    uint64_t footprint;
    uint64_t written;
} SensorProcess;

typedef struct {
    int percent_used;
    int spare;
    int warning;
    double written_bytes;
} SensorDriveHealth;

typedef struct {
    double chip;
    double drive;
} SensorTemperatures;

double sensor_gpu_joules_since_last(void);
double sensor_smc_value(const char *key);
SensorTemperatures sensor_temperatures(void);
bool sensor_drive_health(SensorDriveHealth *out);
int sensor_processes(SensorProcess *out, int capacity);
bool sensor_process_title(pid_t pid, char *out, int capacity);
bool sensor_process_folder(pid_t pid, char *out, int capacity);

#endif

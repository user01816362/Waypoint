#ifndef WAYPOINT_CORE_H
#define WAYPOINT_CORE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct WaypointCoreOpaque WaypointCoreOpaque;

typedef struct WaypointByteBuffer {
    uint8_t *data;
    size_t length;
} WaypointByteBuffer;

uint32_t waypoint_core_abi_version(void);
WaypointCoreOpaque *waypoint_core_create(const uint8_t *data_directory_utf8, size_t length);
void waypoint_core_destroy(WaypointCoreOpaque *handle);
WaypointByteBuffer waypoint_core_dispatch(
    WaypointCoreOpaque *handle,
    const uint8_t *request_json,
    size_t length
);
void waypoint_core_buffer_free(WaypointByteBuffer buffer);

#ifdef __cplusplus
}
#endif

#endif

// SPDX-License-Identifier: MIT
#pragma once
#include <vulkan/vulkan.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef enum { FRAME_AUTO, FRAME_DIRECT, FRAME_COPY } FrameRoute;

// Both routes use one plane, mip 0, layer 0. Stride is in pixels.
// Supported formats are BGRA8_UNORM and RGBA16_SFLOAT.
typedef struct {
    VkFormat format;
    VkExtent2D extent;
    uint32_t stride;
    VkDeviceSize bytes;
} FrameLayout;

// Optional scratch target on the same device. Use the same import, pitch and
// view setup as real frames. The view must cover a fresh linear attachment
// (at least 16x16) in GENERAL layout. The probe overwrites its top left.
// Supply an idle graphics queue and a fresh primary command buffer. The
// caller owns all handles, serializes queue access and resets the buffer
// before reuse. mapped must be coherent and readable after queue completion.
typedef struct {
    VkDevice device;
    VkQueue queue;
    VkCommandBuffer commands;
    VkImageView view;
    const void *mapped;
} FrameProbe;

// Call once per device and layout. Pass NULL if direct setup failed.
// A mismatch or unavailable probe selects COPY. Vulkan errors are returned
// separately so callers can handle device loss. AUTO tries direct only on
// integrated GPUs. Explicit DIRECT is experimental on unadvertised formats.
VkResult frame_route_select(VkPhysicalDeviceType type, FrameRoute request, FrameLayout layout,
                            const FrameProbe *probe, FrameRoute *selected);

// Record after ending rendering, on a graphics queue. For COPY, src is an
// optimal image in GENERAL with TRANSFER_SRC usage and dst a TRANSFER_DST
// buffer covering layout.bytes. Both start at byte zero. DIRECT only records
// a host visibility barrier. Wait for completion before reading the pages.
// First frame must cover the full extent. Empty damage is a no-op.
// Returns false for invalid parameters without recording commands.
VkBool32 frame_route_finish(FrameRoute route, VkCommandBuffer cb, FrameLayout layout, VkImage src,
                            VkBuffer dst, VkRect2D damage);

#ifdef __cplusplus
}
#endif

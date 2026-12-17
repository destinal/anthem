// SPDX-License-Identifier: MIT
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/udmabuf.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <vulkan/vulkan.h>
#include "frame_route.h"
#define W 1920
#define H 1080
#define CK(x)                                                                                                \
    do {                                                                                                     \
        VkResult e_ = (x);                                                                                   \
        if (e_) {                                                                                            \
            printf("FAIL %s: %d\n", #x, e_);                                                                 \
            exit(2);                                                                                         \
        }                                                                                                    \
    } while (0)
static VkInstance in;
static VkPhysicalDevice pd;
static VkDevice dev;
static VkQueue q;
static VkCommandPool pool;
static VkPhysicalDeviceMemoryProperties mp;
static float tick;
static VkQueryPool qp;
static int bpp = 4;
static VkFormat fmt = VK_FORMAT_B8G8R8A8_UNORM;
static size_t N;
static VkCommandBuffer cb;
static VkFence fence;
static VkPhysicalDeviceType device_type;
static PFN_vkCmdPushDescriptorSetKHR push;
static inline double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}
typedef struct {
    uint8_t *map;
    int fd;
    VkDeviceMemory mem;
    uint32_t type;
    VkBuffer buf;
} Pages;
typedef struct {
    VkImage im;
    VkImageView view;
    VkDeviceMemory mem;
} Img;
static uint32_t mtype(uint32_t bits, uint32_t want) {
    for (uint32_t i = 0; i < mp.memoryTypeCount; i++)
        if (bits >> i & 1 && (mp.memoryTypes[i].propertyFlags & want) == want)
            return i;
    printf("no memory type\n");
    exit(2);
}
static Pages pages(void) { // scattered pages of a memfd (guest RAM), as a udmabuf, imported
    Pages p;
    size_t n = N / 4096;
    int mf = memfd_create("ram", MFD_ALLOW_SEALING | MFD_CLOEXEC);
    if (ftruncate(mf, n * 8192) || fcntl(mf, F_ADD_SEALS, F_SEAL_SHRINK))
        exit(2);
    uint32_t *o = malloc(n * 4);
    if (!o)
        exit(2);
    for (size_t i = 0; i < n; i++)
        o[i] = i * 2 + (i & 1);
    for (size_t i = n - 1; i; i--) {
        size_t j = i * 7919 % (i + 1);
        uint32_t t = o[i];
        o[i] = o[j];
        o[j] = t;
    }
    struct udmabuf_create_list *l = calloc(1, sizeof *l + n * sizeof l->list[0]);
    if (!l)
        exit(2);
    l->flags = UDMABUF_FLAGS_CLOEXEC;
    l->count = n;
    for (size_t i = 0; i < n; i++)
        l->list[i] = (struct udmabuf_create_item){mf, 0, (uint64_t)o[i] * 4096, 4096};
    int u = open("/dev/udmabuf", O_RDWR);
    p.fd = ioctl(u, UDMABUF_CREATE_LIST, l);
    if (p.fd < 0) {
        perror("udmabuf");
        exit(2);
    }
    close(u);
    close(mf);
    free(l);
    free(o);
    p.map = mmap(0, N, 3, MAP_SHARED, p.fd, 0);
    if (p.map == MAP_FAILED) {
        perror("mmap");
        exit(2);
    }
    memset(p.map, 0, N);
    VkExternalMemoryBufferCreateInfo eb = {VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_BUFFER_CREATE_INFO, 0,
                                           VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT};
    VkBufferCreateInfo bi = {VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, &eb, 0, N,
                             VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT};
    CK(vkCreateBuffer(dev, &bi, 0, &p.buf));
    VkMemoryRequirements rq;
    vkGetBufferMemoryRequirements(dev, p.buf, &rq);
    if (rq.size > N)
        exit(2);
    VkMemoryFdPropertiesKHR fp = {VK_STRUCTURE_TYPE_MEMORY_FD_PROPERTIES_KHR};
    CK(((PFN_vkGetMemoryFdPropertiesKHR)vkGetDeviceProcAddr(dev, "vkGetMemoryFdPropertiesKHR"))(
        dev, VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT, p.fd, &fp));
    VkResult r = -1;
    for (p.type = 0; p.type < mp.memoryTypeCount; p.type++)
        if ((fp.memoryTypeBits & rq.memoryTypeBits) >> p.type & 1) {
            VkImportMemoryFdInfoKHR ii = {VK_STRUCTURE_TYPE_IMPORT_MEMORY_FD_INFO_KHR, 0,
                                          VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT, dup(p.fd)};
            VkMemoryAllocateInfo a = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, &ii, N, p.type};
            if (!(r = vkAllocateMemory(dev, &a, 0, &p.mem)))
                break;
            close(ii.fd);
        }
    CK(r);
    CK(vkBindBufferMemory(dev, p.buf, p.mem, 0));
    return p;
}
static Img image(Pages *p) { // p: linear over those pages; NULL: optimal in device memory
    Img x = {0};
    int mod = getenv("TILING") && *getenv("TILING") == 'm';
    VkSubresourceLayout pl = {0, 0, W * bpp, 0, 0};
    VkImageDrmFormatModifierExplicitCreateInfoEXT md = {
        VK_STRUCTURE_TYPE_IMAGE_DRM_FORMAT_MODIFIER_EXPLICIT_CREATE_INFO_EXT, 0, 0, 1, &pl};
    VkExternalMemoryImageCreateInfo ei = {VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_IMAGE_CREATE_INFO, mod ? &md : 0,
                                          VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT};
    VkImageCreateInfo ii = {VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
                            p ? &ei : 0,
                            0,
                            VK_IMAGE_TYPE_2D,
                            fmt,
                            {W, H, 1},
                            1,
                            1,
                            1,
                            p ? mod ? VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT : VK_IMAGE_TILING_LINEAR
                              : VK_IMAGE_TILING_OPTIMAL,
                            VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT |
                                VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT};
    VkResult create = vkCreateImage(dev, &ii, 0, &x.im);
    if (p && create)
        return (Img){0};
    CK(create);
    VkMemoryRequirements rq;
    vkGetImageMemoryRequirements(dev, x.im, &rq);
    if (p) {
        if (!(rq.memoryTypeBits >> p->type & 1) || rq.size > N) {
            printf("the image does not fit the pages' memory (types 0x%x, %zu bytes)\n", rq.memoryTypeBits,
                   (size_t)rq.size);
            goto unsupported;
        }
        if (vkBindImageMemory(dev, x.im, p->mem, 0))
            goto unsupported;
        if (!mod) {
            VkImageSubresource sr = {VK_IMAGE_ASPECT_COLOR_BIT};
            VkSubresourceLayout sl;
            vkGetImageSubresourceLayout(dev, x.im, &sr, &sl);
            if (sl.rowPitch != (VkDeviceSize)W * bpp || sl.offset) {
                printf("row %zu offset %zu\n", (size_t)sl.rowPitch, (size_t)sl.offset);
                goto unsupported;
            }
        }
    } else {
        VkMemoryAllocateInfo a = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, 0, rq.size,
                                  mtype(rq.memoryTypeBits, 1)};
        CK(vkAllocateMemory(dev, &a, 0, &x.mem));
        CK(vkBindImageMemory(dev, x.im, x.mem, 0));
    }
    VkImageViewCreateInfo v = {
        VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, 0, 0, x.im, VK_IMAGE_VIEW_TYPE_2D, fmt, {0},
        {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
    create = vkCreateImageView(dev, &v, 0, &x.view);
    if (p && create)
        goto unsupported;
    CK(create);
    return x;
unsupported:
    vkDestroyImage(dev, x.im, NULL);
    return (Img){0};
}
static void full_barrier(void) {
    VkMemoryBarrier m = {VK_STRUCTURE_TYPE_MEMORY_BARRIER, 0, VK_ACCESS_MEMORY_WRITE_BIT,
                         VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT};
    vkCmdPipelineBarrier(cb, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 1, &m,
                         0, 0, 0, 0);
}
static void general(VkImage im) {
    VkImageMemoryBarrier m = {VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                              0,
                              0,
                              VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT,
                              VK_IMAGE_LAYOUT_UNDEFINED,
                              VK_IMAGE_LAYOUT_GENERAL,
                              ~0u,
                              ~0u,
                              im,
                              {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
    vkCmdPipelineBarrier(cb, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0, 0,
                         0, 0, 1, &m);
}
static void start(void) {
    CK(vkResetCommandBuffer(cb, 0));
    VkCommandBufferBeginInfo b = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    CK(vkBeginCommandBuffer(cb, &b));
    vkCmdResetQueryPool(cb, qp, 0, 2);
    vkCmdWriteTimestamp(cb, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, qp, 0);
}
static double finish(void) { // GPU ms
    vkCmdWriteTimestamp(cb, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, qp, 1);
    CK(vkEndCommandBuffer(cb));
    VkSubmitInfo s = {VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &cb};
    CK(vkResetFences(dev, 1, &fence));
    VkResult r = vkQueueSubmit(q, 1, &s, fence);
    if (!r)
        r = vkWaitForFences(dev, 1, &fence, 1, 5000000000ull);
    if (r) {
        CK(r);
    }
    uint64_t t[2];
    CK(vkGetQueryPoolResults(dev, qp, 0, 2, sizeof t, t, 8,
                             VK_QUERY_RESULT_64_BIT | VK_QUERY_RESULT_WAIT_BIT));
    return (t[1] - t[0]) * tick / 1e6;
}
enum { OPAQUE, OVER, DSTOUT, MASK, DST, KINDS };
static VkPipeline pipe_[KINDS];
static VkPipelineLayout pl;
static VkSampler smp;
static Img tex[3];
static VkShaderModule mod(const uint32_t *c, size_t n) {
    VkShaderModuleCreateInfo i = {VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, 0, 0, n, c};
    VkShaderModule m;
    CK(vkCreateShaderModule(dev, &i, 0, &m));
    return m;
}
static const uint32_t VS[] =
    {
#include "quad_vert.inc"
    },
                      FS[] =
                          {
#include "tex_frag.inc"
                          },
                      DS[] = {
#include "dst_frag.inc"
                      };
static void pipelines(void) {
    VkDescriptorSetLayoutBinding b = {0, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1,
                                      VK_SHADER_STAGE_FRAGMENT_BIT};
    VkDescriptorSetLayoutCreateInfo di = {VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, 0,
                                          VK_DESCRIPTOR_SET_LAYOUT_CREATE_PUSH_DESCRIPTOR_BIT_KHR, 1, &b};
    VkDescriptorSetLayout dl;
    CK(vkCreateDescriptorSetLayout(dev, &di, 0, &dl));
    VkPushConstantRange pr = {VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, 48};
    VkPipelineLayoutCreateInfo li = {VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, 0, 0, 1, &dl, 1, &pr};
    CK(vkCreatePipelineLayout(dev, &li, 0, &pl));
    VkSamplerCreateInfo si = {VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO,
                              .magFilter = VK_FILTER_LINEAR,
                              .minFilter = VK_FILTER_LINEAR,
                              .addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
                              .addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
                              .addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE};
    CK(vkCreateSampler(dev, &si, 0, &smp));
    VkShaderModule v = mod(VS, sizeof VS), f = mod(FS, sizeof FS), d = mod(DS, sizeof DS);
    for (int k = 0; k < KINDS; k++) {
        VkPipelineShaderStageCreateInfo st[2] = {{VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, 0, 0,
                                                  VK_SHADER_STAGE_VERTEX_BIT, v, "main"},
                                                 {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, 0, 0,
                                                  VK_SHADER_STAGE_FRAGMENT_BIT, k == DST ? d : f, "main"}};
        VkPipelineVertexInputStateCreateInfo vi = {VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO};
        VkPipelineInputAssemblyStateCreateInfo ia = {
            VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO, 0, 0,
            VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP};
        VkPipelineViewportStateCreateInfo vp = {
            VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO, 0, 0, 1, 0, 1, 0};
        VkPipelineRasterizationStateCreateInfo rs = {
            VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO, .cullMode = 0, .lineWidth = 1};
        VkPipelineMultisampleStateCreateInfo ms = {VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO,
                                                   .rasterizationSamples = 1};
        VkPipelineColorBlendAttachmentState a = {
            k == OVER || k == DSTOUT,
            k == DSTOUT ? VK_BLEND_FACTOR_ZERO : VK_BLEND_FACTOR_ONE,
            VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
            0,
            k == DSTOUT ? VK_BLEND_FACTOR_ZERO : VK_BLEND_FACTOR_ONE,
            VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
            0,
            k == MASK ? VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_A_BIT : 15};
        VkPipelineColorBlendStateCreateInfo cbi = {VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO,
                                                   .attachmentCount = 1, .pAttachments = &a};
        VkDynamicState ds[] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
        VkPipelineDynamicStateCreateInfo dy = {VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO, 0, 0, 2,
                                               ds};
        VkPipelineRenderingCreateInfo ri = {VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO, 0, 0, 1, &fmt};
        VkGraphicsPipelineCreateInfo gi = {VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,
                                           &ri,
                                           0,
                                           2,
                                           st,
                                           &vi,
                                           &ia,
                                           0,
                                           &vp,
                                           &rs,
                                           &ms,
                                           0,
                                           &cbi,
                                           &dy,
                                           pl};
        CK(vkCreateGraphicsPipelines(dev, 0, 1, &gi, 0, &pipe_[k]));
    }
}
static void begin_pass(Img *t, int clear, int sx, int sy, int sw, int sh) {
    VkRenderingAttachmentInfo a = {VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO,
                                   0,
                                   t->view,
                                   VK_IMAGE_LAYOUT_GENERAL,
                                   0,
                                   0,
                                   0,
                                   clear ? VK_ATTACHMENT_LOAD_OP_CLEAR : VK_ATTACHMENT_LOAD_OP_LOAD,
                                   VK_ATTACHMENT_STORE_OP_STORE,
                                   {.color.float32 = {.1f, .2f, .3f, 1}}};
    VkRenderingInfo r = {VK_STRUCTURE_TYPE_RENDERING_INFO, 0, 0, {{sx, sy}, {sw, sh}}, 1, 0, 1, &a};
    vkCmdBeginRendering(cb, &r);
    VkViewport v = {0, 0, W, H, 0, 1};
    vkCmdSetViewport(cb, 0, 1, &v);
    VkRect2D s = {{sx, sy}, {sw, sh}};
    vkCmdSetScissor(cb, 0, 1, &s);
}
static void draw(int kind, Img *src, float x0, float y0, float x1, float y1, float u0, float v0, float u1,
                 float v1, float r, float g, float b, float a) {
    float c[12] = {x0, y0, x1, y1, u0, v0, u1, v1, r, g, b, a};
    vkCmdBindPipeline(cb, 0, pipe_[kind]);
    VkDescriptorImageInfo di = {smp, src->view, VK_IMAGE_LAYOUT_GENERAL};
    VkWriteDescriptorSet w = {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,    0,  0, 0, 0, 1,
                              VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, &di};
    push(cb, 0, pl, 0, 1, &w);
    vkCmdPushConstants(cb, pl, 17, 0, 48, c);
    vkCmdDraw(cb, 4, 1, 0, 0);
}
#define full(k, s, a) draw(k, s, 0, 0, W, H, 0, 0, 1, 1, a, a, a, a)
static uint32_t layers_;
static VKAPI_ATTR VkBool32 VKAPI_CALL said(VkDebugUtilsMessageSeverityFlagBitsEXT s,
                                           VkDebugUtilsMessageTypeFlagsEXT t,
                                           const VkDebugUtilsMessengerCallbackDataEXT *d, void *u) {
    (void)s; (void)t; (void)u;
    static char ids[64][200];
    static int n;
    for (int i = 0; i < n; i++)
        if (!strcmp(ids[i], d->pMessageIdName))
            return 0;
    if (n < 64)
        snprintf(ids[n++], 200, "%s", d->pMessageIdName);
    printf("VALIDATION %s: %.600s\n", d->pMessageIdName, d->pMessage);
    return 0;
}

static FrameLayout layout(void) { return (FrameLayout){fmt, {W, H}, W, N}; }
static FrameRoute select_route(FrameRoute request, Img t, const void *mapped) {
    FrameProbe probe = {dev, q, cb, t.view, mapped};
    FrameRoute route;
    CK(vkResetCommandBuffer(cb, 0));
    CK(frame_route_select(device_type, request, layout(), &probe, &route));
    return route;
}
static void publish(FrameRoute route, Img *t, Pages *p, int x, int y, int w, int h) {
    if (!frame_route_finish(route, cb, layout(), t->im, p->buf, (VkRect2D){{x, y}, {w, h}})) {
        fprintf(stderr, "invalid frame rectangle or layout\n");
        exit(2);
    }
}
static void init_renderer(void) {
    N = ((size_t)W * H * bpp + 65535) & ~65535ul;
    VkApplicationInfo ai = {VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_3};
    const char *lay[] = {"VK_LAYER_KHRONOS_validation"}, *ie[] = {"VK_EXT_debug_utils"};
    layers_ = getenv("VALIDATE") != 0;
    VkInstanceCreateInfo ic = {VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, 0, 0, &ai, layers_, lay, layers_, ie};
    CK(vkCreateInstance(&ic, 0, &in));
    if (layers_) {
        VkDebugUtilsMessengerCreateInfoEXT m = {
            VK_STRUCTURE_TYPE_DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT, 0, 0, 0x1100, 7, said};
        VkDebugUtilsMessengerEXT x;
        ((PFN_vkCreateDebugUtilsMessengerEXT)vkGetInstanceProcAddr(in, "vkCreateDebugUtilsMessengerEXT"))(
            in, &m, 0, &x);
    }
    uint32_t n = 1;
    VkResult enumeration = vkEnumeratePhysicalDevices(in, &n, &pd);
    if (enumeration != VK_INCOMPLETE)
        CK(enumeration);
    if (!n)
        exit(2);
    VkPhysicalDeviceProperties pp;
    vkGetPhysicalDeviceProperties(pd, &pp);
    device_type = pp.deviceType;
    tick = pp.limits.timestampPeriod;
    vkGetPhysicalDeviceMemoryProperties(pd, &mp);
    const char *on[] = {"VK_EXT_external_memory_dma_buf", "VK_KHR_external_memory_fd",
                        "VK_KHR_push_descriptor", "VK_EXT_image_drm_format_modifier"};
    VkPhysicalDeviceVulkan13Features v13 = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES, 0,
                                            .dynamicRendering = 1};
    float one = 1;
    VkDeviceQueueCreateInfo qi = {VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueCount = 1,
                                  .pQueuePriorities = &one};
    VkDeviceCreateInfo di = {VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
                             &v13,
                             0,
                             1,
                             &qi,
                             0,
                             0,
                             3 + (getenv("TILING") && *getenv("TILING") == 'm'),
                             on};
    CK(vkCreateDevice(pd, &di, 0, &dev));
    vkGetDeviceQueue(dev, 0, 0, &q);
    push = (void *)vkGetDeviceProcAddr(dev, "vkCmdPushDescriptorSetKHR");
    VkCommandPoolCreateInfo pc = {VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO, 0,
                                  VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT};
    CK(vkCreateCommandPool(dev, &pc, 0, &pool));
    VkCommandBufferAllocateInfo ca = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, 0, pool, 0, 1};
    CK(vkAllocateCommandBuffers(dev, &ca, &cb));
    VkQueryPoolCreateInfo qc = {VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO, 0, 0, VK_QUERY_TYPE_TIMESTAMP, 2};
    CK(vkCreateQueryPool(dev, &qc, 0, &qp));
    VkFenceCreateInfo fc = {VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
    CK(vkCreateFence(dev, &fc, 0, &fence));
    printf("%s, %s, %s tiling\n", pp.deviceName, bpp == 4 ? "BGRA8" : "RGBA16F",
           getenv("TILING") ? getenv("TILING") : "linear");
    pipelines();
    tex[0] = image(0);
    start();
    general(tex[0].im);
    finish();
}

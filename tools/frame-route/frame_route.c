// SPDX-License-Identifier: MIT
#include "frame_route.h"
#include <string.h>

static unsigned pixel_size(FrameLayout l) {
    unsigned size = l.format == VK_FORMAT_B8G8R8A8_UNORM        ? 4
                    : l.format == VK_FORMAT_R16G16B16A16_SFLOAT ? 8
                                                                : 0;
    if (!size || !l.extent.width || !l.extent.height || l.stride < l.extent.width ||
        l.bytes / size / l.stride < l.extent.height)
        return 0;
    return size;
}

static void to_host(VkCommandBuffer cb) {
    VkMemoryBarrier m = {VK_STRUCTURE_TYPE_MEMORY_BARRIER, NULL, VK_ACCESS_MEMORY_WRITE_BIT,
                         VK_ACCESS_HOST_READ_BIT};
    vkCmdPipelineBarrier(cb, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_HOST_BIT, 0, 1, &m, 0,
                         NULL, 0, NULL);
}

VkBool32 frame_route_finish(FrameRoute route, VkCommandBuffer cb, FrameLayout l, VkImage src, VkBuffer dst,
                            VkRect2D r) {
    unsigned size = pixel_size(l);
    uint32_t x = r.offset.x, y = r.offset.y;
    if (!size || !cb || (route != FRAME_COPY && route != FRAME_DIRECT) || r.offset.x < 0 || r.offset.y < 0 ||
        x > l.extent.width || y > l.extent.height || r.extent.width > l.extent.width - x ||
        r.extent.height > l.extent.height - y)
        return VK_FALSE;
    if (!r.extent.width || !r.extent.height)
        return VK_TRUE;
    if (route == FRAME_COPY) {
        if (!src || !dst)
            return VK_FALSE;
        VkMemoryBarrier m = {VK_STRUCTURE_TYPE_MEMORY_BARRIER, NULL, VK_ACCESS_MEMORY_WRITE_BIT,
                             VK_ACCESS_TRANSFER_READ_BIT};
        vkCmdPipelineBarrier(cb, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 1, &m,
                             0, NULL, 0, NULL);
        VkBufferImageCopy copy = {
            .bufferOffset = ((VkDeviceSize)y * l.stride + x) * size,
            .bufferRowLength = l.stride,
            .imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1},
            .imageOffset = {r.offset.x, r.offset.y, 0},
            .imageExtent = {r.extent.width, r.extent.height, 1},
        };
        vkCmdCopyImageToBuffer(cb, src, VK_IMAGE_LAYOUT_GENERAL, dst, 1, &copy);
    }
    to_host(cb);
    return VK_TRUE;
}

enum { SIDE = 16 };
static const uint32_t vertex[] =
    {
#include "probe_vert.inc"
    },
                      fragment[] = {
#include "probe_frag.inc"
                      };

static VkResult make_pipeline(VkDevice d, VkFormat format, VkPipelineLayout layout, VkPipeline *pipeline) {
    VkPipelineShaderStageCreateInfo stages[] = {{VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, NULL, 0,
                                                 VK_SHADER_STAGE_VERTEX_BIT, VK_NULL_HANDLE, "main"},
                                                {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, NULL, 0,
                                                 VK_SHADER_STAGE_FRAGMENT_BIT, VK_NULL_HANDLE, "main"}};
    VkShaderModuleCreateInfo modules[] = {
        {VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, NULL, 0, sizeof vertex, vertex},
        {VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, NULL, 0, sizeof fragment, fragment}};
    for (int i = 0; i < 2; ++i) {
        VkResult result = vkCreateShaderModule(d, &modules[i], NULL, &stages[i].module);
        if (result != VK_SUCCESS) {
            if (i)
                vkDestroyShaderModule(d, stages[0].module, NULL);
            return result;
        }
    }
    VkViewport viewport = {0, 0, SIDE, SIDE, 0, 1};
    VkRect2D scissor = {{0, 0}, {SIDE, SIDE}};
    VkPipelineViewportStateCreateInfo vp = {VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO,
                                            .viewportCount = 1, .pViewports = &viewport, .scissorCount = 1,
                                            .pScissors = &scissor};
    VkPipelineVertexInputStateCreateInfo vi = {VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO};
    VkPipelineInputAssemblyStateCreateInfo ia = {VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
                                                 .topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST};
    VkPipelineRasterizationStateCreateInfo rs = {VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
                                                 .lineWidth = 1};
    VkPipelineMultisampleStateCreateInfo ms = {VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO,
                                               .rasterizationSamples = VK_SAMPLE_COUNT_1_BIT};
    VkPipelineColorBlendAttachmentState color = {.colorWriteMask = 15};
    VkPipelineColorBlendStateCreateInfo blend = {VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO,
                                                 .attachmentCount = 1, .pAttachments = &color};
    VkPipelineRenderingCreateInfo rendering = {VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO,
                                               .colorAttachmentCount = 1, .pColorAttachmentFormats = &format};
    VkGraphicsPipelineCreateInfo info = {VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,
                                         &rendering,
                                         .stageCount = 2,
                                         .pStages = stages,
                                         .pVertexInputState = &vi,
                                         .pInputAssemblyState = &ia,
                                         .pViewportState = &vp,
                                         .pRasterizationState = &rs,
                                         .pMultisampleState = &ms,
                                         .pColorBlendState = &blend,
                                         .layout = layout};
    VkResult result = vkCreateGraphicsPipelines(d, VK_NULL_HANDLE, 1, &info, NULL, pipeline);
    for (int i = 0; i < 2; ++i)
        vkDestroyShaderModule(d, stages[i].module, NULL);
    return result;
}

static VkResult draw(const FrameProbe *p, VkPipeline pipeline) {
    VkCommandBuffer cb = p->commands;
    VkCommandBufferBeginInfo begin = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
                                      .flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT};
    VkResult result = vkBeginCommandBuffer(cb, &begin);
    if (result != VK_SUCCESS)
        return result;
    VkRenderingAttachmentInfo color = {VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO, .imageView = p->view,
                                       .imageLayout = VK_IMAGE_LAYOUT_GENERAL,
                                       .loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR,
                                       .storeOp = VK_ATTACHMENT_STORE_OP_STORE};
    VkRenderingInfo info = {VK_STRUCTURE_TYPE_RENDERING_INFO, .renderArea = {{0, 0}, {SIDE, SIDE}},
                            .layerCount = 1, .colorAttachmentCount = 1, .pColorAttachments = &color};
    vkCmdBeginRendering(cb, &info);
    vkCmdBindPipeline(cb, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
    vkCmdDraw(cb, 3, 1, 0, 0);
    vkCmdEndRendering(cb);
    to_host(cb);
    result = vkEndCommandBuffer(cb);
    if (result != VK_SUCCESS)
        return result;
    VkSubmitInfo submit = {VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &cb};
    result = vkQueueSubmit(p->queue, 1, &submit, VK_NULL_HANDLE);
    return result == VK_SUCCESS ? vkQueueWaitIdle(p->queue) : result;
}

static int matches(const uint8_t *data, FrameLayout l) {
    unsigned size = pixel_size(l);
    for (unsigned y = 0; y < SIDE; ++y) {
        for (unsigned x = 0; x < SIDE; ++x) {
            unsigned bits = x + 3 * y;
            const uint8_t *pixel = data + ((size_t)y * l.stride + x) * size;
            uint8_t bgra[] = {bits & 4 ? 255 : 0, bits & 2 ? 255 : 0, bits & 1 ? 255 : 0, 255};
            uint16_t rgba[] = {bits & 1 ? 0x3c00 : 0, bits & 2 ? 0x3c00 : 0, bits & 4 ? 0x3c00 : 0, 0x3c00};
            if (memcmp(pixel, size == 4 ? (const void *)bgra : (const void *)rgba, size))
                return 0;
        }
    }
    return 1;
}

VkResult frame_route_select(VkPhysicalDeviceType type, FrameRoute request, FrameLayout l, const FrameProbe *p,
                            FrameRoute *selected) {
    *selected = FRAME_COPY;
    if (request != FRAME_DIRECT && !(request == FRAME_AUTO && type == VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU))
        return VK_SUCCESS;
    if (!p || !p->device || !p->queue || !p->commands || !p->view || !p->mapped || !pixel_size(l) ||
        l.extent.width < SIDE || l.extent.height < SIDE || l.bytes > SIZE_MAX)
        return VK_SUCCESS;
    VkPipelineLayoutCreateInfo info = {VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
    VkPipelineLayout layout;
    VkResult result = vkCreatePipelineLayout(p->device, &info, NULL, &layout);
    if (result != VK_SUCCESS)
        return result;
    VkPipeline pipeline;
    result = make_pipeline(p->device, l.format, layout, &pipeline);
    if (result == VK_SUCCESS) {
        result = draw(p, pipeline);
        if (result == VK_SUCCESS && matches(p->mapped, l))
            *selected = FRAME_DIRECT;
        vkDestroyPipeline(p->device, pipeline, NULL);
    }
    vkDestroyPipelineLayout(p->device, layout, NULL);
    return result;
}

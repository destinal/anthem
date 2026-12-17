// SPDX-License-Identifier: MIT
#include "../renderer.h"
static FrameRoute routes[2];
#include <math.h>
static const uint32_t PS[] =
    {
#include "panel_frag.inc"
    },
                      BS[] =
                          {
#include "blur_frag.inc"
                          },
                      GS[] = {
#include "glass_frag.inc"
                      };
enum { PANEL, BLUR, GLASS };
static VkPipeline more[3];
static Pages out[2];
static Img target[2], small[2];
static int fresh[2] = {1, 1};
static VkPipeline mkpipe(const uint32_t *code, size_t n, int blend) {
    VkPipelineShaderStageCreateInfo st[2] = {{VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, 0, 0,
                                              VK_SHADER_STAGE_VERTEX_BIT, mod(VS, sizeof VS), "main"},
                                             {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, 0, 0,
                                              VK_SHADER_STAGE_FRAGMENT_BIT, mod(code, n), "main"}};
    VkPipelineVertexInputStateCreateInfo vi = {VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO};
    VkPipelineInputAssemblyStateCreateInfo ia = {VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
                                                 0, 0, VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP};
    VkPipelineViewportStateCreateInfo vp = {
        VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO, 0, 0, 1, 0, 1, 0};
    VkPipelineRasterizationStateCreateInfo rs = {VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
                                                 .lineWidth = 1};
    VkPipelineMultisampleStateCreateInfo ms = {VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO,
                                               .rasterizationSamples = 1};
    VkPipelineColorBlendAttachmentState a = {
        blend, 1, VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA, 0, 1, VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA, 0, 15};
    VkPipelineColorBlendStateCreateInfo cbi = {VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO,
                                               .attachmentCount = 1, .pAttachments = &a};
    VkDynamicState ds[] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
    VkPipelineDynamicStateCreateInfo dy = {VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO, 0, 0, 2, ds};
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
    VkPipeline p;
    CK(vkCreateGraphicsPipelines(dev, 0, 1, &gi, 0, &p));
    return p;
}
static void quad(VkPipeline pp, Img *src, float x0, float y0, float x1, float y1, float u0, float v0,
                 float u1, float v1, float r, float g, float b, float a) {
    VkPipeline keep = pipe_[0];
    pipe_[0] = pp;
    draw(0, src, x0, y0, x1, y1, u0, v0, u1, v1, r, g, b, a);
    pipe_[0] = keep;
}
void core_init(void) {
    init_renderer();
    more[PANEL] = mkpipe(PS, sizeof PS, 1);
    more[BLUR] = mkpipe(BS, sizeof BS, 0);
    more[GLASS] = mkpipe(GS, sizeof GS, 1);
    out[0] = pages();
    out[1] = pages();
    target[0] = image(&out[0]);
    target[1] = image(0);
    small[0] = image(0);
    small[1] = image(0);
    start();
    for (int i = 0; i < 2; i++) {
        if (target[i].im)
            general(target[i].im);
        general(small[i].im);
    }
    finish();
    routes[0] = select_route(FRAME_DIRECT, target[0], out[0].map);
    routes[1] = select_route(FRAME_COPY, target[0], out[0].map);
    if (routes[0] != FRAME_DIRECT) {
        fprintf(stderr, "Direct failed startup check. Cannot compare.\n");
        exit(2);
    }
    // the background: an evening sky over hills, made here
    Pages up = pages();
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++) {
            float v = y / (float)H, r = .16f + .75f * v * v, g = .26f + .42f * v, b = .48f + .22f * v;
            float sx = (x - 1380) / 300.f, sy = (y - 560) / 300.f, s = expf(-(sx * sx + sy * sy));
            r += .25f * s;
            g += .2f * s;
            b += .08f * s;
            for (int k = 0; k < 4; k++) {
                float top = H * (.60f + .1f * k) + 46 * sinf(x * (.0021f + .0007f * k) + k * 2.1f) +
                            18 * sinf(x * .0083f + k);
                float in_ = fminf(fmaxf(y - top, 0), 1.5f) / 1.5f;
                float m = 1 - k * .2f;
                r += (.20f * m - r + .05f) * in_;
                g += (.32f * m - g + .06f) * in_;
                b += (.38f * m - b + .08f) * in_;
            }
            uint8_t *o = up.map + (size_t)(y * W + x) * 4;
            float d = ((x * 13 + y * 7) % 16) / 16.f;
            o[2] = fminf(r * 255 + d, 255);
            o[1] = fminf(g * 255 + d, 255);
            o[0] = fminf(b * 255 + d, 255);
            o[3] = 255;
        }
    start();
    VkBufferImageCopy c = {0, W, H, {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, {0}, {W, H, 1}};
    vkCmdCopyBufferToImage(cb, up.buf, tex[0].im, VK_IMAGE_LAYOUT_GENERAL, 1, &c);
    full_barrier();
    finish();
}
static void panel(int i, float t, float a) {
    static const float c[10][3] = {
        {.86f, .90f, .97f}, {.95f, .88f, .78f}, {.80f, .92f, .84f}, {.90f, .82f, .93f}, {.78f, .88f, .93f},
        {.96f, .93f, .85f}, {.84f, .86f, .95f}, {.93f, .84f, .84f}, {.82f, .94f, .93f}, {.92f, .92f, .92f}};
    float w = 1000 + i % 3 * 90, h = 620 + i % 4 * 50, x = 400 + 300 * sinf(t * .11f + i * 1.9f),
          y = 190 + 130 * cosf(t * .09f + i * 2.6f), m = 70;
    quad(more[PANEL], &tex[0], x - m, y - m, x + w + m, y + h + m, -m, -m, w + m, h + m, c[i][0], c[i][1],
         c[i][2], .62f * a);
}
static void glass(Img *t, float x, float y, float w, float h, int sx, int sy, int sw, int sh) {
    const float m = 48;
    float X = x - m, Y = y - m, GW = w + 2 * m, GH = h + 2 * m, qw = GW / 4, qh = GH / 4;
    full_barrier();
    begin_pass(&small[0], 0, 0, 0, (int)qw + 2, (int)qh + 2);
    quad(pipe_[OPAQUE], t, 0, 0, qw, qh, X / W, Y / H, (X + GW) / W, (Y + GH) / H, 1, 1, 1, 1);
    vkCmdEndRendering(cb);
    for (int i = 0; i < 4; i++) {
        full_barrier();
        begin_pass(&small[!(i & 1)], 0, 0, 0, (int)qw + 2, (int)qh + 2);
        quad(more[BLUR], &small[i & 1], 0, 0, qw, qh, 0, 0, qw / W, qh / H, i & 1 ? 0 : 1.4f / W,
             i & 1 ? 1.4f / H : 0, 0, 0);
        vkCmdEndRendering(cb);
    }
    full_barrier();
    begin_pass(t, 0, sx, sy, sw, sh);
    quad(more[GLASS], &small[0], x, y, x + w, y + h, m / 4 / W, m / 4 / H, (m + w) / 4 / W, (m + h) / 4 / H,
         w, h, 0, 1);
    vkCmdEndRendering(cb);
}
// one frame; path 0 straight into the pages, 1 rendered on the card and copied. layers: panels (the last one
// fading in), small: only a little panel moves over a still scene. Returns the GPU's ms, < 0 on failure.
double core_frame(int path, double time, double layers, int smallOnly) {
    Img *t = &target[path];
    static int was[2] = {-1, -1};
    static double previous[2];
    int whole = !smallOnly || was[path] != smallOnly || previous[path] != layers;
    previous[path] = layers;
    was[path] = smallOnly;
    float T = smallOnly ? 0 : time;
    start();
    int x = 0, y = 0, w = W, h = H;
    if (!whole) {
        x = 1300;
        y = 660;
        w = 500;
        h = 390;
    }
    begin_pass(t, whole, x, y, w, h);
    full(OPAQUE, &tex[0], 1);
    for (int i = 0; i < 10 && i < layers; i++)
        panel(i, T, fminf(layers - i, 1));
    if (smallOnly) {
        float p = 40 * sinf(time * 1.3f);
        quad(more[PANEL], &tex[0], 1360 + p, 680, 1740 + p, 1010, -70, -70, 310, 260, .98f, .95f, .80f, .9f);
    }
    vkCmdEndRendering(cb);
    if (whole && !smallOnly)
        glass(t, 620 + 360 * sinf(T * .13f), 330 + 190 * sinf(T * .17f), 560, 330, 0, 0, W, H);
    publish(routes[path], t, &out[path], x, y, w, h);
    return finish();
}
const uint8_t *core_pages(int path) { return out[path].map; }

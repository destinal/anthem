// SPDX-License-Identifier: MIT
// lin: rendering straight into a guest's own pages (linear image over an imported udmabuf) against rendering
// into an optimal image and copying the result into such pages. lin correct | speed | loop N ; FMT=8|16,
// TILING=linear|modifier
#include "renderer.h"
static Img aux;
// Snapshot the destination before the overlay pass to avoid sampling
// and writing the same attachment in one draw.
static void snapshot(Img *t) {
    full_barrier();
    VkImageSubresourceLayers color = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    VkImageCopy copy = {color, {0}, color, {0}, {W, H, 1}};
    vkCmdCopyImage(cb, t->im, VK_IMAGE_LAYOUT_GENERAL, aux.im, VK_IMAGE_LAYOUT_GENERAL, 1, &copy);
    full_barrier();
}
enum { S_QUADS = 1, S_OVER = 2, S_OUT = 4, S_MASK = 8, S_PART = 16, S_SAMPLE = 32, S_FEED = 64, S_ALL = 127 };
static void scene(Img *t, int what, int k) { // the same commands whatever the target
    float o = k % 97 * 1.37f;
    begin_pass(t, 1, 0, 0, W, H);
    full(OPAQUE, &tex[0], 1);
    if (what & S_QUADS) {
        draw(OPAQUE, &tex[1], 100 + o, 80.5f, 900 + o, 600.25f, .1f, .1f, .7f, .9f, 1, 1, 1, 1);
        draw(OPAQUE, &tex[2], 700, 500 + o, 1333.3f, 1000, 1, 1, 0, 0, .5f, 1, .7f, 1);
    }
    if (what & S_OVER) {
        full(OVER, &tex[1], .6f);
        draw(OVER, &tex[2], 300.5f, 200 + o, 1700, 900 + o, 0, 0, 2, 2, .8f, .8f, .8f, .8f);
        draw(OVER, &tex[0], 500 + o, 100, 1200 + o, 800, 0, 0, .3f, .3f, .3f, .3f, .3f, .3f);
    }
    if (what & S_OUT)
        draw(DSTOUT, &tex[2], 200, 300, 1500 + o, 950, 0, 0, 1, 1, 1, 1, 1, .9f);
    if (what & S_MASK)
        draw(MASK, &tex[1], 50, 600, 1000 + o, 1050, 0, 0, 1, 1, 1, 1, 1, 1);
    vkCmdEndRendering(cb);
    if (what & S_PART)
        for (int i = 0; i < 4; i++) {
            full_barrier();
            begin_pass(t, 0, 131 + i * 377 + k % 64, 77 + i * 201, 255, 129);
            full(OVER, &tex[i % 3], .7f);
            vkCmdEndRendering(cb);
        }
    if (what & S_SAMPLE) {
        full_barrier();
        begin_pass(&aux, 1, 0, 0, W / 4, H / 4);
        draw(OPAQUE, t, 0, 0, W / 4, H / 4, 0, 0, 1, 1, 1, 1, 1, 1);
        vkCmdEndRendering(cb);
        full_barrier();
        begin_pass(t, 0, 0, 0, W, H);
        draw(OVER, &aux, 600, 400, 1400, 850, .02f, .02f, .23f, .23f, .9f, .9f, .9f, .9f);
        vkCmdEndRendering(cb);
    }
    if (what & S_FEED)
        for (int i = 0; i < 3; i++) {
            snapshot(t);
            begin_pass(t, 0, 0, 0, W, H);
            draw(DST, &aux, 250 + i * 200, 150 + i * 120, 1100 + i * 200 + o, 700 + i * 100, 0, 0, 1, 1,
                 .3f + i * .2f, .6f, .8f - i * .2f, 1);
            vkCmdEndRendering(cb);
        }
}
static size_t differ(Pages *a, Pages *b, int *worst) {
    size_t n = 0;
    *worst = 0;
    if (!memcmp(a->map, b->map, (size_t)W * H * bpp))
        return 0;
    for (size_t i = 0; i < (size_t)W * H; i++) {
        int d = 0;
        if (bpp == 4)
            for (int c = 0; c < 4; c++) {
                int e = abs(a->map[i * 4 + c] - b->map[i * 4 + c]);
                d = e > d ? e : d;
            }
        else
            for (int c = 0; c < 4; c++) {
                int e = abs(((uint16_t *)a->map)[i * 4 + c] - ((uint16_t *)b->map)[i * 4 + c]);
                d = e > d ? e : d;
            }
        n += d > 0;
        *worst = d > *worst ? d : *worst;
    }
    return n;
}
static int cmp(const void *a, const void *b) {
    double x = *(double *)a, y = *(double *)b;
    return (x > y) - (x < y);
}

static void require(int condition, const char *name) {
    if (!condition) {
        fprintf(stderr, "FAIL %s\n", name);
        exit(1);
    }
}

static void test_routes(Img direct, Img optimal, Pages a, Pages b) {
    FrameRoute route;
    CK(frame_route_select(device_type, FRAME_DIRECT, layout(), NULL, &route));
    require(route == FRAME_COPY, "missing direct target");
    // Corrupt the last byte of a saved probe. Even forced direct must fall back.
    memcpy(b.map, a.map, N);
    b.map[(15*W+16)*bpp-1] ^= 1;
    FrameRoute fallback = select_route(FRAME_DIRECT, direct, b.map);
    require(fallback == FRAME_COPY, "mismatch fallback");
    require(select_route(FRAME_COPY, direct, a.map) == FRAME_COPY, "forced copy");
    require(select_route(FRAME_AUTO, direct, a.map) ==
                (device_type == VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU ? FRAME_DIRECT : FRAME_COPY),
            "auto");
    puts("PASS route policy and mismatched readback");

    // Check an odd offset with a padded destination pitch and sentinel bytes
    // on all sides. Compare the entire allocation, including row padding.
    FrameLayout l = layout();
    l.extent.width -= 7;
    VkRect2D r = {{13, 19}, {257, 123}};
    memset(b.map, 0x77, N);
    start();
    scene(&direct, 0, 0);
    publish(FRAME_DIRECT, &direct, &a, 0, 0, W, H);
    finish();
    start();
    scene(&optimal, 0, 0);
    require(!frame_route_finish(FRAME_COPY, cb, l, optimal.im, b.buf, (VkRect2D){{-1, 0}, {1, 1}}),
            "negative");
    require(!frame_route_finish(FRAME_COPY, cb, l, optimal.im, b.buf, (VkRect2D){{1, 0}, {UINT32_MAX, 1}}),
            "overflow");
    require(frame_route_finish(FRAME_COPY, cb, l, optimal.im, b.buf, (VkRect2D){{0, 0}, {0, H}}), "empty");
    require(frame_route_finish(fallback, cb, l, optimal.im, b.buf, r), "rectangle");
    finish();
    for (size_t i = 0; i < N; i++) {
        unsigned x = i / bpp % W, y = i / bpp / W;
        int inside = x >= 13 && x < 270 && y >= 19 && y < 142;
        require(b.map[i] == (inside ? a.map[i] : 0x77), "rectangle bytes");
    }
    puts("PASS dirty rectangle and untouched surroundings");
}
int main(int argc, char **argv) {
    const char *what = argc > 1 ? argv[1] : "correct";
    setvbuf(stdout, 0, _IOLBF, 0);
    if (getenv("FMT") && !strcmp(getenv("FMT"), "16")) {
        bpp = 8;
        fmt = VK_FORMAT_R16G16B16A16_SFLOAT;
    }
    init_renderer();
    Pages pa = pages(), pb = pages(), up = pages();
    Img lin = image(&pa), opt = image(0);
    aux = image(0);
    start();
    if (lin.im)
        general(lin.im);
    general(opt.im);
    general(aux.im);
    finish();
    FrameRoute direct = select_route(FRAME_DIRECT, lin, pa.map);
    FrameRoute copy = select_route(FRAME_COPY, lin, pa.map);
    FrameRoute automatic = select_route(FRAME_AUTO, lin, pa.map);
    printf("startup direct=%s, auto=%s\n", direct == FRAME_DIRECT ? "pass" : "fallback to copy",
           automatic == FRAME_COPY ? "copy" : "direct");
    require(direct == FRAME_DIRECT, "direct unavailable, cannot compare");
    int failed = 0;
    for (int t = 0; t < 3; t++) {
        if (t)
            tex[t] = image(0);
        for (int y = 0; y < H; y++)
            for (int x = 0; x < W; x++) {
                float f[4] = {.5f + .5f * ((x * (t + 1) ^ y) % 256) / 255.f, (x + y * (t + 2)) % 512 / 511.f,
                              (x / 16 + y / 16) % 2 ? .9f : .1f, t == 0 ? 1 : (x * 3 + y * t) % 256 / 255.f};
                for (int c = 0; c < 3; c++)
                    f[c] *= f[3];
                size_t i = (size_t)(y * W + x) * 4;
                if (bpp == 4) {
                    up.map[i] = f[2] * 255 + .5f;
                    up.map[i + 1] = f[1] * 255 + .5f;
                    up.map[i + 2] = f[0] * 255 + .5f;
                    up.map[i + 3] = f[3] * 255 + .5f;
                } else
                    for (int c = 0; c < 4; c++) {
                        _Float16 h = f[c];
                        memcpy(up.map + (i + c) * 2, &h, 2);
                    }
            }
        start();
        if (t)
            general(tex[t].im);
        VkBufferImageCopy c = {0, W, H, {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, {0}, {W, H, 1}};
        vkCmdCopyBufferToImage(cb, up.buf, tex[t].im, VK_IMAGE_LAYOUT_GENERAL, 1, &c);
        full_barrier();
        finish();
    }
    int worst;

    if (!strcmp(what, "correct")) {
        test_routes(lin, opt, pa, pb);
        const struct {
            const char *n;
            int s;
        } t[] = {{"one opaque textured layer", 0},
                 {"textured quads, scaled and mirrored", S_QUADS},
                 {"source-over", S_OVER},
                 {"destination-out", S_OUT},
                 {"write mask R+A", S_MASK},
                 {"scissored updates, load=LOAD", S_PART},
                 {"target sampled, drawn back blurred", S_SAMPLE},
                 {"overlay from target snapshot", S_FEED},
                 {"all of it", S_ALL}};
        for (size_t i = 0; i < sizeof t / sizeof *t; i++) {
            size_t bad = 0;
            int w = 0;
            for (int k = 0; k < 8; k++) {
                memset(pa.map, 0x77, N);
                memset(pb.map, 0x33, N);
                start();
                scene(&lin, t[i].s, k * 11);
                publish(direct, &lin, &pa, 0, 0, W, H);
                finish();
                start();
                scene(&opt, t[i].s, k * 11);
                publish(copy, &opt, &pb, 0, 0, W, H);
                finish();
                bad += differ(&pa, &pb, &worst);
                w = worst > w ? worst : w;
            }
            failed |= bad != 0;
            printf("%s %-42s %zu of %d pixels differ, by %d at most\n", bad ? "DIFFERS" : "SAME   ", t[i].n,
                   bad, W * H * 8, w);
        }
    } else if (!strcmp(what, "shot")) {
        require(bpp == 4, "shot requires BGRA8");
        start();
        scene(&lin, S_ALL, 11);
        publish(direct, &lin, &pa, 0, 0, W, H);
        finish();
        FILE *f = fopen("shot.ppm", "wb");
        require(f != NULL, "open shot.ppm");
        fprintf(f, "P6 %d %d 255\n", W, H);
        for (int i = 0; i < W * H; i++)
            fwrite((uint8_t[]){pa.map[i * 4 + 2], pa.map[i * 4 + 1], pa.map[i * 4]}, 3, 1, f);
        fclose(f);
        start();
        scene(&opt, S_ALL & ~S_MASK, 11);
        publish(copy, &opt, &pb, 0, 0, W, H);
        finish();
        size_t d = differ(&pa, &pb, &worst);
        printf("control (one step left out on one side): %zu pixels differ, by %d at most\n", d, worst);
    } else if (!strcmp(what, "speed")) {
        printf("GPU ms, median of 300 (10th..90th percentile)\n%-38s %22s %22s %22s\n", "", "direct (linear)",
               "optimal + full copy", "optimal + dirty copy");
        for (int w = 0; w < 11; w++) {
            const char *nm[] = {"1 opaque layer",
                                "1 blended layer over it",
                                "2 blended",
                                "3 blended",
                                "5 blended",
                                "10 blended",
                                "256x256 dirty, 1 blended",
                                "256x256 dirty, 10 blended",
                                "1 opaque + target snapshot",
                                "640x400 dirty, 3 blended",
                                "640x400 dirty, full snapshot"};
            int nb[] = {0, 1, 2, 3, 5, 10, 1, 10, 0, 3, 0};
            int dw[] = {W, W, W, W, W, W, 256, 256, W, 640, 640},
                dh[] = {H, H, H, H, H, H, 256, 256, H, 400, 400};
            printf("%-38s", nm[w]);
            for (int path = 0; path < 3; path++) {
                if (path == 2 && dw[w] == W) {
                    printf(" %22s", "-");
                    continue;
                }
                double v[340];
                for (int i = 0; i < 340; i++) {
                    Img *t = path ? &opt : &lin;
                    int part = dw[w] != W;
                    start();
                    begin_pass(t, 0, part ? 600 : 0, part ? 300 : 0, dw[w], dh[w]);
                    full(OPAQUE, &tex[0], 1);
                    for (int l = 0; l < nb[w]; l++)
                        full(OVER, &tex[1 + l % 2], .7f);
                    vkCmdEndRendering(cb);
                    if (w == 8 || w == 10) {
                        snapshot(t);
                        begin_pass(t, 0, part ? 600 : 0, part ? 300 : 0, dw[w], dh[w]);
                        draw(DST, &aux, 0, 0, W, H, 0, 0, 1, 1, .3f, .6f, .8f, 1);
                        vkCmdEndRendering(cb);
                    }
                    publish(path ? copy : direct, t,
                            path ? &pb : &pa, path == 2 ? 600 : 0, path == 2 ? 300 : 0, path == 2 ? dw[w] : W,
                            path == 2 ? dh[w] : H);
                    v[i] = finish();
                }
                qsort(v + 40, 300, sizeof *v, cmp);
                char s[64];
                snprintf(s, sizeof s, "%.3f (%.3f..%.3f)", v[190], v[70], v[310]);
                printf(" %22s", s);
            }
            puts("");
        }
    } else {
        require(!strcmp(what, "loop"), "expected correct, speed, shot or loop");
        int frames = argc > 2 ? atoi(argv[2]) : 10000;
        require(frames > 0, "positive loop count");
        size_t badf = 0, badp = 0;
        int w = 0;
        double t0 = now(), g = 0;
        for (int k = 0; k < frames; k++) {
            int s = k % 3 ? (k * 37) & S_ALL : S_ALL;
            start();
            scene(&lin, s, k);
            publish(direct, &lin, &pa, 0, 0, W, H);
            g += finish();
            start();
            scene(&opt, s, k);
            publish(copy, &opt, &pb, 0, 0, W, H);
            finish();
            size_t b = differ(&pa, &pb, &worst);
            if (b) {
                if (badf < 5)
                    printf("frame %d (steps 0x%x): %zu pixels differ, by %d at most\n", k, s, b, worst);
                badf++;
                badp += b;
                w = worst > w ? worst : w;
            }
        }
        printf("%d frames in %.0f s (direct: %.2f ms of GPU each): %zu frames differ (%zu pixels, by %d at "
               "most), device %s\n",
               frames, (now() - t0) / 1e3, g / frames, badf, badp, w, "fine");
        failed |= badf != 0;
    }
    return failed;
}

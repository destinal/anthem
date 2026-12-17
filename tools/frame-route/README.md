# Vulkan frame routes

This directory is MIT licensed. The C11 library needs Vulkan 1.3 with dynamic
rendering, glslc for the probe shaders, make and pkg-config. Build just the
library with `make build/libframe_route.a` and link with Vulkan. No QEMU,
window system, Linux memory importer or global device state is required.

## Using frame_route.h

1. Call `frame_route_select` once per device and surface layout. Copy works
   without a probe. Auto chooses copy on discrete GPUs (including the RTX
   5060 Ti) and unknown devices. On integrated GPUs auto tries direct.
2. For direct, supply a scratch linear attachment over fresh coherent pages.
   Check format support, binding, row pitch and zero offset first. Pass NULL
   if unavailable. A 16×16 shader draw must match every expected byte or the
   selection falls back to copy. Handle Vulkan errors before continuing.
3. Render to the selected attachment. Call `frame_route_finish` before
   submission, first with the full frame, then with the changed rectangle
   per destination. Copy reads the optimal image into the shared buffer at
   the same coordinates. Direct needs only a barrier. Keep resources alive
   and synchronize access until both GPU and consumer are done.

## Comparing both paths

The Linux tools simulate scattered guest pages with memfd and /dev/udmabuf
(4 KiB pages, list_limit at least 2032 for BGRA8 or 4064 for RGBA16F).
They use the first Vulkan device, graphics queue family 0 with timestamps,
dma-buf import, external memory FD and push descriptors. Both explicitly
try direct even on NVIDIA drivers that do not advertise linear color
attachments. This experiment is outside the advertised Vulkan guarantees.
They fail the comparison if direct is unavailable.

```sh
make check                    # both formats, mismatch fallback, bounds, untouched bytes
build/lin speed               # 1920×1080, GPU timestamps, 40 warmups then 300 samples
FMT=16 build/lin speed
build/lin loop 100
make demo                     # additionally needs C++20 and Qt 6 Widgets
QT_QPA_PLATFORM=xcb DEMO_PLAY='0 1;2 10;6 s;7 shot build/demo.png;8 quit' \
  xvfb-run -a -s '-screen 0 2048x800x24' build/shared-memory-demo
```

The window compares the two mapped pictures as they animate. Keys 1, 5
and 0 change the panel count. S toggles small updates. The benchmark uses
a separate target snapshot for overlay reads. On one RTX 5060 Ti, BGRA8
medians in ms were

| Work | Direct | Full copy | Rectangle copy |
|---|---:|---:|---:|
| Opaque | 1.572 | 1.263 | |
| Opaque + 10 blended | 32.591 | 1.478 | |
| 256×256 + 1 blended | 0.152 | 1.298 | 0.044 |
| 640×400 + 3 blended | 1.262 | 1.280 | 0.163 |

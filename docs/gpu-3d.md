# 3D graphics: `gpu=virtio-3d`

A machine with `gpu=virtio-3d` gets QEMU's `virtio-vga-gl` with Venus: the guest's Vulkan calls run on this
computer's graphics card, through virglrenderer. Experimental.

- **Build.** `build.sh` builds virglrenderer 1.3.0 with Venus, with `qemu/virglrenderer-plain-queue-sync-fences.patch`
  (NVIDIA wakes waits on exportable fences only about every 10 ms; the patch makes the render server's fences plain),
  and configures QEMU with virglrenderer and OpenGL. Build dependencies: epoxy, gbm, libdrm and the Vulkan loader.
  `ANTHEM_3D=off` skips it. Rebuild older installations before using native scanout.
  A custom QEMU needs the scanout and flush changes in
  [fork PR #15](https://github.com/destinal/anthem-qemu/pull/15) (merged into the fork's anthem/v11.1.4). The presence of
  `dbus` in `-display help` alone does not establish support for those changes.
- **Settings.** `gpu=virtio-3d`, and `gpu_vulkan=auto|nvidia|amd|intel|lavapipe` for the one host Vulkan driver the
  guest sees (`auto`: the graphics card's, never lavapipe). New machines from Anathema 0.2.0 on have `gpu=auto`, which
  takes 3D by itself where it is proven: see "The default of new machines". Both settings are in the command line and
  the GUI's machine settings. `anthem doctor` shows what a machine would get. Not with `qemu_window=on`. Needs access to the card's render node (group `render`).
- **The screen**: QEMU's D-Bus display with GL; Anthem's window draws the guest's frames from the graphics card.
  See "The screen" below.
- **Screenshots.** `anthem screenshot` uses QEMU's screendump (it reads 3D scanouts since fork PR #10, also on the
  D-Bus display), and a VNC grab where the QEMU build has no screendump support for them.
- **Guests.** Linux guests with Mesa's Venus driver work today. macOS guests get Vulkan with no step of their own when
  the system disk and the stick come from an Anathema checkout that can put it there (`anthem engine` lists `vulkan`):
  - `setup`'s images step passes `M27_VULKAN` to Anathema's step 92, which puts its Vulkan package in every system
    disk: Venus (used with `gpu=virtio-3d`) and lavapipe (Vulkan on the processor, any machine). `all` where this
    computer can build both (lavapipe needs the host's LLVM to be the version Anathema's `build-vulkan.sh` pins),
    `venus` where it lacks that LLVM, nothing where it lacks meson, ninja, cmake, glslc or LLVM's linker; a line in
    the step says which.
  - A `gpu=virtio-3d` machine's stick gets `M27_VULKAN=venus` (AnathemaFB with its virtio-gpu 3D).
  - System disks made before have no Vulkan: `anthem setup run images` makes them again. Machines that are overlays
    of the old disks have to be made again as well (their overlay no longer matches).

Measured on an RTX 5060 Ti, Linux and macOS 27.3 guests run Vulkan at near-native speed (render and compute within a
few percent of the host).

The whole effort (QEMU, the macOS kernel driver, Vulkan in macOS, the clean-room Metal layer and what is next):
[Anathema's `docs/gpu-acceleration.md`](https://github.com/destinal/anathema/blob/agent/virtio-gpu-3d/docs/gpu-acceleration.md).

## The default of new machines (`gpu=auto`)

Chosen at each start (host/core/src/graphics.rs); `anthem status` says what was taken and why it is not a faster card:

1. `virtio-3d`, where the guest has Anathema's drivers, the QEMU has virtio-gpu 3D and the host's Vulkan driver is one
   macOS 27.3 has drawn its desktop with (`PROVEN_3D`: `amd`). On a host with two GPUs the proven one is taken. If QEMU
   ends within 10 s with an error, it is started once more in 2D.
2. `virtio` (2D) else.
3. `std`, where the guest has no virtio-gpu driver, the QEMU is not Anthem's own, or with `iommu=on`.

Machines made before, and machines an installer runs in, keep `std`. A card named in the settings is taken as it is, or
refused with QEMU's error.

**What it costs.** A machine running with 3D cannot be suspended (QEMU cannot save virgl's state); `gpu=virtio` can. The
guest's GPU work runs on the host's GPU: a guest that hangs it can disturb the host's desktop.

**Measured** on 2026-12-29 with the Anathema 0.2.0 system, no boot argument added, on a Ryzen 9 5900HS with its Radeon
(Mesa's RADV), 4 vCPUs, 6 GB, 1920x1080, one window redrawn and moved as fast as it goes (`winbench`), no display client
connected, host load 2 to 4 of 16 threads. One start each, except 2D (two):

| | `std` | `virtio` | `virtio-3d` |
|---|---|---|---|
| Window moves a second | 45 | 26 to 37 | 48 to 58 |
| Frames a second | 38 (screendumps that differ) | 22 (flushes); 28 to 31 (screendumps) | 58 (flushes) |
| Host CPU meanwhile, % of a thread | 238 | 246 to 357 | 190 to 210 |
| WindowServer's CPU, % of a thread | 98 to 103 | 99 to 110 | 54 to 84 |
| Host CPU, idle desktop | 9 | 24 to 75 | 28 to 36 |

- `virtio-3d` is the fastest here. With 8 vCPUs it drew no faster than with 4 (46 moves a second).
- `virtio` 2D is **not** faster than `std` at the same size. It is there for `resolution=` and `displays=`, which `std`
  ignores (it starts with 1280x800), and Anthem's window gets its frames in shared memory.
- Screendumps slow the 3D card down (each is a readback), so its frames are counted by QEMU's flush trace.

Through Anthem itself (`gpu=auto`, 8 vCPUs, `screen=vnc`) on the same host: `virtio-3d` on the Radeon although a
nouveau driver was there too, then `gpu=virtio` and `gpu=std`: login and desktop each time, no panic.

**Not tested** with this system: NVIDIA and Intel as the 3D host (2D is taken there), and Anthem's own window
(`screen=native`) on the Radeon.

## The screen

`screen=native` (the default; `screen=vnc` keeps the old way) shows a machine on QEMU's D-Bus display
(`-display dbus,p2p=yes`). Anthem is the display's client, peer to peer: it hands QEMU one end of a socket pair over
the machine protocol (`getfd` + `add_client @dbus-display` on `display-qmp.sock`) and registers a listener for the
console of each head (`host/core/src/dbusdisplay.rs`; the interface's names follow the MIT `qemu-display` crate).

- **gpu=virtio-3d**: `gl=on`. Every listener gets the guest's scanout as a dma-buf (`ScanoutDMABUF`, then
  `UpdateDMABUF` for each change). The window imports it with EGL (`EGL_EXT_image_dma_buf_import`, Qt's EGL display)
  and draws it as a texture: no copy through the processor, a repaint when QEMU says the picture changed. Each buffer
  is imported once and kept (up to 8, known by the dma-buf's inode), since a guest flips between a few of its own.
  QEMU's VNC cannot share a GL display, so the machine's run serves `vnc.sock` (`vnc-1.sock` ...) itself
  (`host/core/src/vncserve.rs`: RFB 3.3-3.8, raw, DesktopSize, the Cursor pseudo-encoding, QEMU's extended key
  event), reading the picture back with EGL (`host/core/src/glread.rs`) once per change, for all its viewers, and only
  while one is connected. Anthem's QEMU adds `-fw_cfg name=opt/anthem/scanout,string=1`: Anathema's loader turns it
  into `anfb_scanout=1`, and the guest then scans out a full-screen program's own buffers (direct scanout).
  The window answers `UpdateDMABUF` once it has drawn the frame and the graphics card is done reading, after 40 ms
  at most (16 ms when hidden or no longer painting). The fork waits for display replies
  before answering the guest's flush fence, with its own 50 ms timeout. A timed-out
  reply gives no guarantee that the GPU finished. VNC answers at once and can tear.
- **gpu=virtio**: `gl=off`. QEMU shares the picture's memory with the window where it can (`Listener.Unix.Map`)
  and sends the changed pixels otherwise (`Scanout`, `Update`); QEMU's own VNC stays beside it.
- **gpu=std** stays on VNC unless `screen=native` is set by name: QEMU cannot share the VGA's memory and sends each
  changed frame whole over the connection, where its VNC sends the changed tiles - about twice the window's processor
  time for the same frames (measured below). Set by name it works the same way as `gpu=virtio`; suspend and resume
  work as before (seen).
- Keys and the pointer go back over the console's Keyboard and Mouse interfaces. A guest with a hardware cursor
  (`CursorDefine`) has its pointer picture become this computer's pointer over the screen.
- Falls back to VNC, saying why in the run's log (`screen: ...` in `launch.log`): `screen=vnc`, `qemu_window=on`, or
  a QEMU whose `-display help` lists no `dbus`. A window whose GL cannot import a buffer draws it from its pixels.

Two things found on the way, both on an NVIDIA RTX 5060 Ti (driver 620.85) with a macOS 27.3 guest:

- QEMU's D-Bus listener said `Disable` whenever virtio-gpu let go of a dma-buf, also of the one shown before the
  last page flip, and the disable dropped the messages not yet sent: a guest flipping between its own buffers was
  blank most of the time. Fixed in the fork (destinal/anthem-qemu#12); Anthem also waits 300 ms before it believes a
  `Disable`, for QEMU builds without the fix.
- The guest's own scanout buffers (Venus device memory) are linear. NVIDIA's EGL imports a linear dma-buf, but as a
  `GL_TEXTURE_2D` it cannot be read (an incomplete framebuffer, black when drawn); as a `GL_TEXTURE_EXTERNAL_OES` it
  can. The window and `glread.rs` check each kind of buffer once and draw such ones as external textures; reading
  them through a mapping instead runs at about 180 MB/s (45-50 ms a 1080p frame).

Measured (8 GiB, 4 vCPUs, the guest desktop at 1920x1080, this computer busy with other VMs: load 30-40):

| | screen=native | screen=vnc |
|---|---|---|
| Composited desktop, two Vulkan windows (the guest's WindowServer composites in software: 1.3-7 frames/s reach QEMU) | 2.2-7.4 frames/s drawn, 0.10-0.14 ms a frame, the window 2.3-2.8 % of a core | 1.4-1.8 frames/s, 5.1-6.0 ms a frame, 6.2-7.2 % |
| Full-screen Vulkan program, direct scanout (guest: 73-77 frames/s, 71.5 page flips/s at QEMU) | 52 flips/s reach the window, 44 drawn/s at 0.20 ms, the window 9.2 %, QEMU 203 % | 6.4 frames/s drawn, and the guest held to 6.8 frames/s (egl-headless reads each one back through a mapping) |
| The run's VNC for other viewers | 5 updates/s at 7.5 % (composited); 16/s at 38 % (direct scanout, limited by the test client) | QEMU's |

The same desktop with the other graphics cards (two lavapipe Vulkan windows; frames drawn by the window a second,
its cost a frame, the window's share of a core):

| | screen=native | screen=vnc |
|---|---|---|
| gpu=virtio (`gl=off`) | 4.6/s, 2.2 ms, 7.6 % | 2.5/s, 3.9 ms, 7.2 % |
| gpu=std (`gl=off`, by name) | 2.5-3.7/s, 2.0-2.4 ms, 11-16 % | 3.8/s, 1.1 ms, 6.7 % |

The guest sets these rates (its WindowServer composites in software): what the table compares is the window's cost.

Seen as well: two heads (`displays=2`) in the window, on `vnc.sock`/`vnc-1.sock` and in `anthem screenshot
--display 1`; a guest mode change (1920x1080 to 1280x720 and back) followed by the window, VNC (DesktopSize) and
screenshots; the window closed and opened again many times while the machine ran; the window with the machine off.
A guest hardware cursor (an AnathemaFB with virtio-gpu's cursor plane, on a test stick) was seen: the guest's
pointer pictures (arrow, I-beam, crosshair, hands, resize arrows) became this computer's pointer over the window,
also over a full-screen program's directly scanned-out frames; the run's VNC sends them with the Cursor
pseudo-encoding. Not yet seen: the relative pointer when grabbed.

## High-priority GPU queues (`gpu_priority=high`)

A guest's Vulkan can ask for a queue's priority (VK_KHR_global_priority; Anathema's Metal layer asks HIGH for
WindowServer). Venus passes the request to this computer's driver, in virglrenderer's render server - the process
QEMU starts for Venus, which makes the host's Vulkan device. NVIDIA's driver grants HIGH and REALTIME only to a
process with CAP_SYS_NICE in effect; without it the guest is refused (VK_ERROR_NOT_PERMITTED) and sees MEDIUM only.

`gpu_priority=high` (off by default; gpu=virtio-3d) starts the render server with that one capability:

- `anthem install-qemu` (once, and again after each build of virglrenderer; `--dry-run` says the commands) puts a
  copy of the render server and `anthem-render-server` (`qemu/render-server-launch.c`, built by `build.sh`) in
  `/opt/anthem/qemu/libexec`, root-owned, with sudo, and gives the launcher the file capability `cap_sys_nice+p`.
  Nothing else changes; `sudo rm -rf /opt/anthem` undoes it. It refuses a program with a library path of its own.
- QEMU's virglrenderer starts the render server through the launcher (`RENDER_SERVER_EXEC_PATH`). The launcher runs
  only the render server beside it, and only when it and every folder above it are root's alone; it keeps
  CAP_SYS_NICE alone (passed on as an ambient capability), sets no_new_privs, runs as the user, and makes the
  render server's environment from a short list (no `LD_*`, no Vulkan layer or loader paths, HOME and the XDG
  folders an empty root-owned folder; the Vulkan driver list Anthem gives only where every file is root's).
- QEMU itself has no capability, and nothing the user can write decides what runs with it.

The trade-off: CAP_SYS_NICE lets its holder change the nice value, real-time scheduling, CPU affinity and I/O
priority of any process of this computer, and move any process's memory between NUMA nodes (no file, network or
root powers). A guest that broke into the render server could use that to slow this computer down, and the guest's
high-priority GPU work goes before the desktop's. NVIDIA's shader disk cache is off in the render server (no home).

Seen (RTX 5060 Ti, macOS 27.3 guest, `vkprio` through Venus): with `gpu_priority=high` the queue family advertises
LOW, MEDIUM, HIGH and REALTIME and all four devices are made; the render server runs as the user with only
CAP_SYS_NICE (CapEff 0x800000, NoNewPrivs 1) and QEMU with none. With `normal` (and before the install): MEDIUM only,
HIGH and REALTIME refused, as before. The launcher left out a Vulkan driver list in the user's folder, and refused to
start as a copy outside the root-owned folder.

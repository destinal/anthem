# 3D graphics: `gpu=virtio-3d`

A machine with `gpu=virtio-3d` gets QEMU's `virtio-vga-gl` with Venus: the guest's Vulkan calls run on this
computer's graphics card, through virglrenderer. Experimental.

- **Build.** `build.sh` builds virglrenderer 1.3.0 with Venus, with `qemu/virglrenderer-plain-queue-sync-fences.patch`
  (NVIDIA wakes waits on exportable fences only about every 10 ms; the patch makes the render server's fences plain),
  and configures QEMU with virglrenderer and OpenGL. Build dependencies: epoxy, gbm, libdrm and the Vulkan loader.
  `ANTHEM_3D=off` skips it.
- **Settings.** `gpu=virtio-3d`, and `gpu_vulkan=auto|nvidia|amd|intel|lavapipe` for the one host Vulkan driver the
  guest sees (`auto`: the graphics card's, never lavapipe). Both are in the command line and the GUI's machine
  settings; the new-machine wizard has no graphics choice, so set it after creating the machine. `anthem doctor`
  shows what a machine would get. Not with `qemu_window=on`. Needs access to the card's render node (group `render`).
- **Screenshots.** `anthem screenshot` uses QEMU's screendump, and a VNC grab for 3D displays when the QEMU build has
  no screendump support for them (fork PR #10 adds it).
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

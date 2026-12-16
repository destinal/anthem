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
- **Guests.** Linux guests with Mesa's Venus driver work today. macOS guests need Anathema's virtio-gpu 3D work: a
  stick from its branch and its Vulkan package.

Measured on an RTX 5060 Ti, Linux and macOS 27.3 guests run Vulkan at near-native speed (render and compute within a
few percent of the host).

The whole effort (QEMU, the macOS kernel driver, Vulkan in macOS, the clean-room Metal layer and what is next):
[Anathema's `docs/gpu-acceleration.md`](https://github.com/destinal/anathema/blob/agent/virtio-gpu-3d/docs/gpu-acceleration.md).

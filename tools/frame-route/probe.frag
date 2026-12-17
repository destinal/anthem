#version 450
// SPDX-License-Identifier: MIT
layout(location=0) out vec4 color;
void main() {
    int p = int(gl_FragCoord.x) + 3 * int(gl_FragCoord.y);
    color = vec4(p & 1, (p >> 1) & 1, (p >> 2) & 1, 1);
}

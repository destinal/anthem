// SPDX-License-Identifier: MIT
#version 450
layout(push_constant) uniform P { vec4 rect; vec4 uv; vec4 color; } p;   // rect: pixels x0 y0 x1 y1 over 1920x1080
layout(location = 0) out vec2 uv;
void main() { vec2 c = vec2(gl_VertexIndex & 1, gl_VertexIndex >> 1); uv = mix(p.uv.xy, p.uv.zw, c);
  gl_Position = vec4(mix(p.rect.xy, p.rect.zw, c) / vec2(1920, 1080) * 2 - 1, 0, 1); }

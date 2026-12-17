// SPDX-License-Identifier: MIT
#version 450
layout(push_constant) uniform P { vec4 rect; vec4 uv; vec4 color; } p;  // color.xy: one step
layout(set = 0, binding = 0) uniform sampler2D t; layout(location = 0) in vec2 uv; layout(location = 0) out vec4 o;
void main() { float w[5] = float[](.2270270, .1945946, .1216216, .0540541, .0162162); vec3 c = texture(t, uv).rgb * w[0];
  for (int i = 1; i < 5; i++) c += (texture(t, uv + p.color.xy * i).rgb + texture(t, uv - p.color.xy * i).rgb) * w[i]; o = vec4(c, 1); }

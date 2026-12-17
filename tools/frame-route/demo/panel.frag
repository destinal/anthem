// SPDX-License-Identifier: MIT
#version 450
// a translucent window with round corners, a title bar, some lines of "text" and a soft shadow; premultiplied
layout(push_constant) uniform P { vec4 rect; vec4 uv; vec4 color; } p;  // uv: the quad in the panel's own pixels, margin around it
layout(set = 0, binding = 0) uniform sampler2D t; layout(location = 0) in vec2 at; layout(location = 0) out vec4 o;
float box(vec2 q, vec2 h, float r) { vec2 d = abs(q) - h + r; return length(max(d, 0)) + min(max(d.x, d.y), 0) - r; }
void main() { vec2 size = p.uv.zw + p.uv.xy, h = size / 2; float d = box(at - h, h, 18), in_ = clamp(.5 - d, 0, 1);
  float s = box(at - h - vec2(0, 16), h, 26); float shadow = .42 * exp(-pow(max(s, 0) / 26, 1.5)) * p.color.a;
  vec3 c = p.color.rgb; if (at.y < 44) c = mix(c, vec3(1), .22);
  float row = mod(at.y - 80, 34); float len = .45 + .4 * fract(sin(floor((at.y - 80) / 34) * 12.9898) * 43758.5453);
  if (at.y > 80 && at.y < size.y - 40 && row < 10 && at.x > 32 && at.x < 32 + (size.x - 64) * len) c = mix(c, vec3(.1, .12, .16), .35);
  for (int i = 0; i < 3; i++) c = mix(c, i == 0 ? vec3(.93, .42, .38) : i == 1 ? vec3(.95, .75, .3) : vec3(.42, .76, .4), clamp(8 - length(at - vec2(26 + i * 24, 22)), 0, 1));
  float a = p.color.a * in_; o = vec4(c * a, a) + vec4(0, 0, 0, shadow * (1 - in_)); }

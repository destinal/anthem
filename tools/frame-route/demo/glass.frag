// SPDX-License-Identifier: MIT
#version 450
// a pane that shows what is behind it, blurred and tinted (t: that part of the target, small)
layout(push_constant) uniform P { vec4 rect; vec4 uv; vec4 color; } p;  // color: pane size in pixels, 0, opacity
layout(set = 0, binding = 0) uniform sampler2D t; layout(location = 0) in vec2 uv; layout(location = 0) out vec4 o;
void main() { vec2 q = (gl_FragCoord.xy - (p.rect.xy + p.rect.zw) / 2), h = p.color.xy / 2; vec2 d = abs(q) - h + 26; float s = length(max(d, 0)) + min(max(d.x, d.y), 0) - 26;
  float a = clamp(.5 - s, 0, 1); vec3 c = mix(texture(t, uv).rgb, vec3(.93, .96, 1), .28) + .25 * clamp(1.5 - abs(s + 1.5), 0, 1); o = vec4(c * a, a); }

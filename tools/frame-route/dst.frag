// SPDX-License-Identifier: MIT
#version 450
// what a compositor's blend mode does that the fixed function has not: the target read at this pixel (overlay blend)
layout(push_constant) uniform P { vec4 rect; vec4 uv; vec4 color; } p;
layout(set = 0, binding = 0) uniform sampler2D dst; layout(location = 0) in vec2 uv; layout(location = 0) out vec4 o;
void main() { vec4 d = texelFetch(dst, ivec2(gl_FragCoord.xy), 0); vec3 s = p.color.rgb;
  o = vec4(mix(2 * s * d.rgb, 1 - 2 * (1 - s) * (1 - d.rgb), step(0.5, d.rgb)), 1); }

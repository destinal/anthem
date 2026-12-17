// SPDX-License-Identifier: MIT
#version 450
layout(push_constant) uniform P { vec4 rect; vec4 uv; vec4 color; } p;
layout(set = 0, binding = 0) uniform sampler2D t; layout(location = 0) in vec2 uv; layout(location = 0) out vec4 o;
void main() { o = texture(t, uv) * p.color; }

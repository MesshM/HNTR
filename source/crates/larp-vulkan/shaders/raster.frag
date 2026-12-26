#version 460
layout(push_constant) uniform Push { vec4 colour; vec4 area; float depth; float level; uint corners; uint pad; };
layout(set = 0, binding = 0) uniform sampler2D picture;
layout(location = 0) in vec2 at;
layout(location = 0) out vec4 result;
void main() { result = level < 0 ? colour : textureLod(picture, at, level); }

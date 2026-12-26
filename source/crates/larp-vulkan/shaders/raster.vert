// A rectangle or a triangle from numbers alone, for `raster.rs`.
#version 460
layout(push_constant) uniform Push { vec4 colour; vec4 area; float depth; float level; uint corners; uint pad; };
layout(location = 0) out vec2 at;
void main() {
    vec2 unit = corners == 3 ? vec2[](vec2(0, 0), vec2(1, 0), vec2(0, 1))[gl_VertexIndex]
                             : vec2(gl_VertexIndex & 1, gl_VertexIndex >> 1);
    at = unit;
    gl_Position = vec4(mix(area.xy, area.zw, unit), depth, 1);
}

#version 450
// One rectangle for each shape. Compiled into formes.vert.spv, see mod.rs.
struct Shape { vec4 place; vec4 from; uint colour; uint kind; float size; float spare; };
layout(std430, set = 0, binding = 0) readonly buffer Shapes { Shape shapes[]; };
layout(push_constant) uniform Push { vec2 screen; uint mode; uint wide; };
layout(location = 0) out vec2 at;          // from the middle of the shape, in pixels
layout(location = 1) flat out vec4 colour;
layout(location = 2) flat out vec4 from;
layout(location = 3) flat out vec3 size;   // half its width, half its height, then `size`
layout(location = 4) flat out uint kind;

void main() {
    Shape s = shapes[gl_InstanceIndex];
    int i = gl_VertexIndex;
    vec2 corner = vec2(i == 1 || i == 2 || i == 4, i == 2 || i == 4 || i == 5) * 2.0 - 1.0;
    vec2 p;
    if (s.kind == 0) {                     // a line: its ends are sharp, its sides are soft
        vec2 along = s.place.zw - s.place.xy;
        float len = max(length(along), 1e-4);
        along /= len;
        size = vec3(len / 2.0, s.size / 2.0, s.size);
        at = corner * vec2(size.x, size.y + 1.0);
        p = (s.place.xy + s.place.zw) / 2.0 + along * at.x + vec2(-along.y, along.x) * at.y;
    } else {
        bool round = s.kind == 1 || s.kind == 2;
        vec2 middle = round ? s.place.xy : s.place.xy + s.place.zw / 2.0;
        size = vec3(round ? s.place.zz : s.place.zw / 2.0, s.size);
        float more = s.kind == 1 || s.kind == 3 ? 1.0 : s.kind == 2 ? s.size / 2.0 + 1.0 : 0.0;
        at = corner * (size.xy + more);
        p = middle + at;
    }
    gl_Position = vec4(p / screen * 2.0 - 1.0, 0.0, 1.0);
    colour = unpackUnorm4x8(s.colour);
    from = s.from;
    kind = s.kind;
}

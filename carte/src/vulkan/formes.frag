#version 450
// How much of each pixel a shape covers. Compiled into formes.frag.spv, see mod.rs.
layout(std430, set = 0, binding = 1) readonly buffer Letters { uint letters[]; };
layout(push_constant) uniform Push { vec2 screen; uint mode; uint wide; };
layout(location = 0) in vec2 at;
layout(location = 1) flat in vec4 colour;
layout(location = 2) flat in vec4 from;
layout(location = 3) flat in vec3 size;
layout(location = 4) flat in uint kind;
layout(location = 0) out vec4 result;

float letter(ivec2 p) {
    ivec2 first = ivec2(from.xy), last = first + ivec2(from.zw) - 1;
    p = clamp(p, first, last);
    uint n = uint(p.y) * wide + uint(p.x);
    return float((letters[n >> 2] >> ((n & 3u) * 8u)) & 255u) / 255.0;
}
// A band `half_width` wide on each side of its middle, `d` away from here.
float band(float d, float half_width) {
    return clamp(half_width + 0.5 - d, 0.0, 1.0) - clamp(0.5 - half_width - d, 0.0, 1.0);
}
vec3 pq(vec3 nits) {
    vec3 y = pow(clamp(nits / 10000.0, 0.0, 1.0), vec3(0.1593017578));
    return pow((0.8359375 + 18.8515625 * y) / (1.0 + 18.6875 * y), vec3(78.84375));
}
void main() {
    float cover;
    if (kind == 0) {
        cover = band(abs(at.y), size.y);
    } else if (kind == 1) {
        cover = clamp(size.x + 0.5 - length(at), 0.0, 1.0);
    } else if (kind == 2) {
        cover = band(abs(length(at) - size.x), size.z / 2.0);
    } else if (kind == 3) {
        float r = min(size.z, min(size.x, size.y));
        vec2 e = abs(at) - size.xy + r;
        cover = clamp(0.5 - (length(max(e, 0.0)) + min(max(e.x, e.y), 0.0) - r), 0.0, 1.0);
    } else {
        vec2 p = from.xy + (at / size.xy * 0.5 + 0.5) * from.zw - 0.5;
        ivec2 i = ivec2(floor(p));
        vec2 f = p - vec2(i);
        cover = mix(mix(letter(i), letter(i + ivec2(1, 0)), f.x), mix(letter(i + ivec2(0, 1)), letter(i + ivec2(1, 1)), f.x), f.y);
    }
    result = vec4(colour.rgb, colour.a * cover);
    if (mode == 0u) return;
    vec3 c = mix(pow((colour.rgb + 0.055) / 1.055, vec3(2.4)), colour.rgb / 12.92, lessThanEqual(colour.rgb, vec3(0.04045)));
    const float WHITE = 200.0;             // nits
    if (mode == 1u) {                      // HDR10
        c = vec3(dot(c, vec3(0.6274, 0.3293, 0.0433)), dot(c, vec3(0.0691, 0.9195, 0.0114)), dot(c, vec3(0.0164, 0.0880, 0.8956)));
        c = pq(c * WHITE);
    } else if (mode == 2u) {               // scRGB
        c *= WHITE / 80.0;
    }
    result.rgb = c;
}

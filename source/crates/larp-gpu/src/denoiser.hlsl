#define PREPARE "RootConstants(num32BitConstants=36, b0), DescriptorTable(SRV(t0, numDescriptors=8), UAV(u0, numDescriptors=6))"
#define FINISH "RootConstants(num32BitConstants=2, b0), DescriptorTable(SRV(t0, numDescriptors=3), UAV(u0))"

// What the resolve packs its radiance in: nine bits a channel, five of exponent.
float3 unpack_rgb(uint word) {
    return float3(uint3(word, word >> 9u, word >> 18u) & 511u) * exp2(float(word >> 27u) - 24.0);
}

uint pack_rgb(float3 c) {
    c = min(c, 65408.0);
    float peak = max(asfloat(0x37800000u), max(c.r, max(c.g, c.b)));
    uint b = (asuint(peak) + 0x07804000u) & 0x7f800000u;
    precise float3 biased = c + asfloat(b);
    uint3 m = asuint(biased) & 511u;
    return m.x | (m.y << 9u) | (m.z << 18u) | ((b << 4u) + 0x10000000u);
}

bool ray_traced(uint2 plane) {
    return plane.y != 0u && (plane.y & 4u) == 0u;
}

#ifdef PASS_PREPARE
cbuffer Constants : register(b0) {
    // Row vectors, from this frame's clip space without jitter to the earlier one's.
    row_major float4x4 clip_to_prev;
    // The world's ray through a place in clip space, one metre deep.
    float3 ray_x; float depth_a;
    float3 ray_y; float depth_b;
    float3 ray_z; float side;
    float2 size;
    float2 jitter;
    float2 vectors_scale;
    uint flags;
    float sky;
};
static const uint HAS_SPECULAR = 1u, HAS_COAT = 2u, HAS_VECTORS = 4u, HAS_EARLIER = 8u;

Texture2D<uint> metres_in : register(t0);
Texture2D<float> depth_in : register(t1);
Texture2D<float4> normal_in : register(t2);
Texture2D<uint2> stencil_in : register(t3);
Texture2D<float4> specular_in : register(t4);
Texture2D<float4> coat_in : register(t5);
Texture2D<float2> vectors_in : register(t6);
Texture2D<float> earlier_depth : register(t7);
RWTexture2D<uint> reflections : register(u0);
RWTexture2D<float4> signal_out : register(u1);
RWTexture2D<float> depth_out : register(u2);
RWTexture2D<float4> motion_out : register(u3);
RWTexture2D<float4> normal_out : register(u4);
RWTexture2D<float4> albedo_out : register(u5);

float3 decode_normal(float3 encoded) {
    uint3 b = uint3(255.0 * saturate(encoded) + 0.5);
    float2 oct = float2(b.x | ((b.y & 15u) << 8u), (b.y >> 4u) | (b.z << 4u)) * (2.0 / 4095.0) - 1.0;
    float3 n = float3(oct, 1.0 - abs(oct.x) - abs(oct.y));
    float fold = saturate(-n.z);
    n.x += n.x >= 0.0 ? -fold : fold;
    n.y += n.y >= 0.0 ? -fold : fold;
    return normalize(n);
}

// `NormalToOctahedronUv` (`denoising.md`, 5.3.1), with a sign that is never zero.
float2 octahedron(float3 n) {
    n.xy /= abs(n.x) + abs(n.y) + abs(n.z);
    float2 k = float2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
    if (n.z < 0.0) n.xy = (1.0 - abs(n.yx)) * k;
    return n.xy * 0.5 + 0.5;
}

// `ApproximateBRDF` (`denoising.md`, 5.5.2).
float3 specular_albedo(float3 f0, float alpha, float n_dot_v) {
    float nov = saturate(abs(n_dot_v));
    float3 x = float3(1.0, nov, nov * nov * nov);
    float3 y = float3(1.0, alpha, alpha * alpha * alpha);
    float2x2 m1 = float2x2(0.99044, -1.28514, 1.29678, -0.755907);
    float3x3 m2 = float3x3(1.0, 2.92338, 59.4188, 20.3225, -27.0302, 222.592, 121.563, 626.13, 316.627);
    float2x2 m3 = float2x2(0.0365463, 3.32707, 9.0632, -9.04756);
    float3x3 m4 = float3x3(1.0, 3.59685, -1.36772, 9.04401, -16.3174, 9.22949, 5.56589, 19.7886, -20.2123);
    float bias = dot(mul(m1, x.xy), y.xy) / dot(mul(m2, x), y);
    float scale = dot(mul(m3, x.xy), y.xy) / dot(mul(m4, float3(1.0, nov * nov, x.z)), y);
    bias *= saturate(f0.g * 50.0);
    return saturate(f0 * max(0.0, scale) + max(0.0, bias));
}

float metres_at(float raw) {
    float z = depth_b / (raw - depth_a);
    return isfinite(raw) && raw > 0.0 && isfinite(z) && z > 0.0 ? z : 0.0;
}

// How deep the surface was a frame ago. What stands still in the world is where the earlier camera has
// it. What moves by itself says only where on the screen it was: its depth there is the one of the
// earlier frame's that is nearest to its own now, if that can be the same surface.
float earlier_metres(float2 at, float2 vector_px, float2 camera_px, float now, float still) {
    if ((flags & HAS_VECTORS) == 0u || length(vector_px - camera_px) <= max(0.5, 0.02 * length(camera_px)))
        return still;
    int2 corner = int2(floor(at + vector_px - 0.5));
    float best = 0.0;
    [unroll] for (uint i = 0u; i < 4u; ++i) {
        int2 q = corner + int2(i & 1u, i >> 1u);
        if (any(q < 0) || any(q >= int2(size))) continue;
        float z = abs(earlier_depth[q]);
        if (z > 0.0 && z < sky && (best == 0.0 || abs(z - now) < abs(best - now))) best = z;
    }
    return best > 0.0 && abs(best - now) <= 1.5 + 0.1 * now ? best : still;
}

[RootSignature(PREPARE)]
[numthreads(8, 8, 1)]
void prepare(uint3 id : SV_DispatchThreadID) {
    uint2 p = id.xy;
    if (any(p >= uint2(size))) return;
    float raw = depth_in[p];
    float z = metres_at(raw);
    uint2 stencil = stencil_in[p];
    float hit = asfloat(metres_in[p]);
    // What is there without a ray is the title's history, and no light to denoise.
    bool lit = ray_traced(stencil) && isfinite(hit) && hit > 0.0;
    // Without a depth it goes through the denoiser as it is.
    bool traced = z > 0.0 && lit;

    float3 radiance = lit ? unpack_rgb(reflections[p]) : 0.0;
    signal_out[p] = float4(radiance, traced ? min(hit, 65504.0) : 65504.0);
    if (!(z > 0.0)) {
        depth_out[p] = side * 2.0 * sky;
        motion_out[p] = 0.0;
        normal_out[p] = float4(0.5, 0.5, 1.0, 1.0 / 3.0);
        albedo_out[p] = 0.0;
        return;
    }
    depth_out[p] = side * z;

    // The picture is moved by the jitter, in pixels to the right and down.
    float2 at = float2(p) + 0.5 - jitter;
    float2 ndc = (at / size * 2.0 - 1.0) * float2(1.0, -1.0);
    float4 before = mul(float4(ndc, raw, 1.0), clip_to_prev);
    float2 camera_px = 0.0;
    float still = z;
    if ((flags & HAS_EARLIER) != 0u && all(isfinite(before)) && before.w > 1e-6) {
        camera_px = (before.xy / before.w - ndc) * size * float2(0.5, -0.5);
        still = before.w * z;
    }
    float2 vector_px = camera_px;
    float was = still;
    if ((flags & HAS_EARLIER) != 0u && (flags & HAS_VECTORS) != 0u) {
        float2 given = vectors_in[p] * vectors_scale;
        if (all(isfinite(given))) {
            vector_px = given;
            was = earlier_metres(float2(p) + 0.5, given, camera_px, z, still);
        }
    }
    motion_out[p] = float4(vector_px / size, side * (was - z), 0.0);

    float4 texel = normal_in[p];
    float3 normal = decode_normal(texel.yzw);
    float rough = saturate(1.0 - texel.x);
    float3 view = -normalize(ray_x * ndc.x + ray_y * ndc.y + ray_z);
    // The target holds sqrt(1 - sqrt(1 - F0)).
    float3 squared = (flags & HAS_SPECULAR) != 0u ? saturate(specular_in[p].rgb) : 0.1421;
    squared *= squared;
    float3 albedo = specular_albedo(squared * (2.0 - squared), rough * rough, dot(normal, view));
    uint wet = (stencil.y >> 4u) & 3u;
    if ((flags & HAS_COAT) != 0u && wet >= 2u) {
        // Water over the surface: the ray left from its film.
        float4 coat = coat_in[p];
        normal = decode_normal(coat.rgb);
        rough = saturate(coat.a);
        float f0 = wet == 2u ? 0.04 : 0.02;
        float nov = dot(normal, view);
        float through = 1.0 - (f0 + (1.0 - f0) * pow(1.0 - saturate(nov), 5.0));
        albedo = saturate(specular_albedo(f0.xxx, rough * rough, nov) + through * through * albedo);
    }
    // Texels with no ray of their own are another material, so none is mixed with those that have one.
    normal_out[p] = float4(octahedron(normal), rough, traced ? 0.0 : 1.0 / 3.0);
    albedo_out[p] = float4(albedo, 1.0);
}
#endif

#ifdef PASS_FINISH
#ifdef MIRROR_RAW
#define RESOLVE "RootConstants(num32BitConstants=3, b0), DescriptorTable(SRV(t0, numDescriptors=4), UAV(u0))"
cbuffer Constants : register(b0) { uint2 size; uint mirror_raw; };
Texture2D<float4> prepared_normal : register(t3);
#else
#define RESOLVE FINISH
cbuffer Constants : register(b0) { uint2 size; };
#endif
Texture2D<float4> denoised : register(t0);
Texture2D<uint2> stencil_in : register(t1);
Texture2D<uint> metres_in : register(t2);
RWTexture2D<uint> reflections : register(u0);

[RootSignature(RESOLVE)]
[numthreads(8, 8, 1)]
void finish(uint3 id : SV_DispatchThreadID) {
    uint2 p = id.xy;
    // With no ray of its own nor beside it, a texel keeps what it showed.
    if (any(p >= size) || !ray_traced(stencil_in[p]) || metres_in[p] == 0u) return;
    float3 c = denoised[p].rgb;
#ifdef MIRROR_RAW
    // Prepare passes this same demodulated light to AMD, without exposure scaling.
    float4 material = prepared_normal[p];
    if (mirror_raw != 0 && material.w == 0.0 && material.z < 0.12) {
        if (material.z <= 0.04) return;
        c = lerp(unpack_rgb(reflections[p]), c, smoothstep(0.04, 0.12, material.z));
    }
#endif
    // Written over what the resolve left, which stays where the denoiser gives no number.
    if (all(isfinite(c))) reflections[p] = pack_rgb(max(c, 0.0));
}
#endif

#ifdef PASS_SHOW
cbuffer Constants : register(b0) { uint2 size; };
Texture2D<float4> view_in : register(t0);
Texture2D<uint2> unused : register(t1);
Texture2D<uint> unused_too : register(t2);
RWTexture2D<float4> shown : register(u0);

[RootSignature(FINISH)]
[numthreads(8, 8, 1)]
void show(uint3 id : SV_DispatchThreadID) {
    uint2 p = id.xy;
    if (any(p >= size)) return;
    uint2 from;
    view_in.GetDimensions(from.x, from.y);
    float4 c = view_in[p * from / size];
    if (c.a > 0.0) shown[p] = float4(c.rgb, 1.0);
}
#endif

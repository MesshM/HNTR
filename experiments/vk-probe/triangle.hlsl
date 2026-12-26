// Synthetic raster test, no game assets. Vulkan positive-height viewport.
struct Varyings {
    float4 position : SV_Position;
    [[vk::location(0)]] float3 rgb : COLOR0;
};
Varyings vs(uint i : SV_VertexID) {
    const float2 pos[3] = {float2(0,-0.8), float2(-0.8,0.8), float2(0.8,0.8)};
    const float3 colors[3] = {float3(0.1,0.95,0.85), float3(0.22,0.20,0.95), float3(1,0.25,0.12)};
    Varyings v;
    v.position = float4(pos[i],0,1);
    v.rgb = colors[i];
    return v;
}
float4 ps(Varyings v) : SV_Target {
#ifdef HDR10
    // ST 2084, synthetic BT.2020 components, 100 nits per channel maximum.
    float3 p = pow(saturate(v.rgb) * 0.01, 2610.0 / 16384.0);
    return float4(pow((3424.0 + 32.0*2413.0*p)/(4096.0 + 32.0*2392.0*p),2523.0/32.0),1);
#else
    return float4(v.rgb,1);
#endif
}

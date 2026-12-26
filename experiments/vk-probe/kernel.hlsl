struct Params { uint n; };
#ifdef __spirv__
[[vk::binding(0,0)]]
#endif
RWStructuredBuffer<uint> data : register(u0);
#ifdef __spirv__
[[vk::push_constant]]
#endif
ConstantBuffer<Params> params : register(b0);
[numthreads(64,1,1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint i = id.x;
    if (i < params.n) data[i+1] = (data[i+1] * 1664525u + 1013904223u) ^ (i * 2654435761u);
}

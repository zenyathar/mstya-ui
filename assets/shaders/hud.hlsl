// MSTYA-owned shader; straight-alpha tint times a private atlas texel.
Texture2D<float4> atlas : register(t0);
SamplerState atlas_sampler : register(s0);
struct VertexIn { float2 pos : POSITION; float4 color : COLOR0; float2 uv : TEXCOORD0; };
struct VertexOut { float4 pos : SV_POSITION; float4 color : COLOR0; float2 uv : TEXCOORD0; };
VertexOut vs_main(VertexIn v) {
    VertexOut o;
    o.pos = float4(v.pos, 0.0, 1.0);
    o.color = v.color;
    o.uv = v.uv;
    return o;
}
float4 ps_main(VertexOut v) : SV_TARGET { return v.color * atlas.Sample(atlas_sampler, v.uv); }

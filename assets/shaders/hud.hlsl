// MSTYA-owned shader; input positions already transformed to clip coordinates.
struct VertexIn { float2 pos : POSITION; float4 color : COLOR0; };
struct VertexOut { float4 pos : SV_POSITION; float4 color : COLOR0; };
VertexOut vs_main(VertexIn v) {
    VertexOut o;
    o.pos = float4(v.pos, 0.0, 1.0);
    o.color = v.color;
    return o;
}
float4 ps_main(VertexOut v) : SV_TARGET { return v.color; }

// Voodoo2 pixel pipeline (texture combine, colour combine, alpha combine, fog) in one shader.
cbuffer K : register(b0) {
    float4 constant_; float4 chroma; float4 fogColor;
    int4 cc; int4 ac; int4 tc;      // function, factor, local, other
    int4 misc;                      // alpha test function, reference, chroma key on, fog mode
    int4 misc2;                     // invert colour, invert alpha, software image, texture present
    float4 scale; float4 fog[16];
};
Texture2D tex : register(t0); SamplerState smp : register(s0);
struct V { float4 pos : SV_Position; float4 col : COL; float3 stq : TEX; };

V vs(float4 p : POS, float4 c : COL, float2 st : TEX) {
    V o; o.pos = float4(p.xyz, 1); o.col = c / 255.0; o.stq = float3(st, p.w); return o;
}
float3 factor3(int f, float3 l, float lA, float oA, float4 t) {
    if (f == 0) return 0; if (f == 1) return l; if (f == 2) return oA; if (f == 3) return lA; if (f == 4) return t.a; if (f == 5) return t.rgb;
    if (f == 8) return 1; if (f == 9) return 1 - l; if (f == 10) return 1 - oA; if (f == 11) return 1 - lA; if (f == 12) return 1 - t.a; return 1;
}
float3 combine(int f, float3 k, float3 l, float3 o, float lA) {
    if (f == 0) return 0; if (f == 1) return l; if (f == 2) return lA; if (f == 3) return k * o; if (f == 4) return k * o + l; if (f == 5) return k * o + lA;
    if (f == 6) return k * (o - l); if (f == 7) return k * (o - l) + l; if (f == 8) return k * (o - l) + lA; if (f == 9) return -k * l + l; return -k * l + lA;
}
float4 ps(V i) : SV_Target {
    float2 uv = i.stq.xy / i.stq.z * scale.xy;
    float4 t = tex.Sample(smp, uv);
    if (misc2.z) { clip(t.a - 0.5); return float4(t.rgb, 1); }
    if (!misc2.w) t = 1;
    if (misc.z) { clip(t.a - 0.5); t.a = 1; }
    if (tc.x == 0) t.rgb = 0; if (tc.z == 0) t.a = 0;
    float4 it = saturate(i.col);
    float lA = ac.z == 1 ? constant_.a : it.a;
    float oA = ac.w == 1 ? t.a : ac.w == 2 ? constant_.a : it.a;
    float3 l = cc.z == 1 ? constant_.rgb : it.rgb;
    float3 o = cc.w == 1 ? t.rgb : cc.w == 2 ? constant_.rgb : it.rgb;
    float a = saturate(combine(ac.x, factor3(ac.y, lA, lA, oA, t), lA, oA, lA).x);
    float3 c = saturate(combine(cc.x, factor3(cc.y, l, lA, oA, t), l, o, lA));
    if (misc2.x) c = 1 - c; if (misc2.y) a = 1 - a;
    float r = misc.y / 255.0, e = 0.5 / 255.0; int f = misc.x;
    if (f == 0) discard; if (f == 1 && !(a < r - e)) discard;
    if (f == 2) { if (r > 0.99) { if (a < 0.5) discard; } else if (abs(a - r) > e) discard; }   // "equals 255" is a cut-out: keep its edge in the middle of the filtered alpha
    if (f == 3 && a > r + e) discard; if (f == 4 && a <= r + e) discard; if (f == 5 && abs(a - r) <= e) discard; if (f == 6 && a < r - e) discard;
    if (misc.w) {
        float w = 1 / max(i.stq.z, 1e-6);
        float x = clamp(w, 1, 57344);
        float k = floor(log2(x)); float m = x / exp2(k);          // table entry i stands for w = 2^(3 + i/4) / (8 - i%4)
        float j = clamp(k * 4 + (8 - 8 / m), 0, 62.999);
        int n = (int)j; float v0 = fog[n >> 2][n & 3], v1 = fog[(n + 1) >> 2][(n + 1) & 3];
        c = lerp(c, fogColor.rgb, lerp(v0, v1, frac(j)));
    }
    return float4(c, a);
}
struct O { float4 pos : SV_Position; float2 uv : TEX; };
O vs_out(uint i : SV_VertexID) { O o; o.uv = float2((i << 1) & 2, i & 2); o.pos = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1); return o; }
cbuffer P : register(b0) { float power; float2 ratio; float pad; };
float4 ps_out(O i) : SV_Target {
    float3 c = 0;
    if (ratio.x > 1.3 || ratio.y > 1.3) {                          // supersampled: average the covered area
        float2 d = float2(ddx(i.uv.x), ddy(i.uv.y));
        for (int y = 0; y < 4; y++) for (int x = 0; x < 4; x++) c += tex.SampleLevel(smp, i.uv + d * (float2(x, y) - 1.5) / 4, 0).rgb;
        c /= 16;
    } else c = tex.SampleLevel(smp, i.uv, 0).rgb;
    return float4(pow(abs(c), power), 1);
}

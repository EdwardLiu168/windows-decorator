// Liquid Glass refraction shader (ps_3_0)
sampler2D input : register(s0);
float2 size : register(c0);      // element size in px
float radius : register(c1);     // corner radius px
float refraction : register(c2); // strength
float dispersion : register(c3); // chromatic aberration

float sdRoundBox(float2 p, float2 b, float r)
{
    float2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

float4 main(float2 uv : TEXCOORD) : COLOR
{
    float2 px = uv * size;
    float2 center = size * 0.5;
    float2 p = px - center;
    float d = sdRoundBox(p, center, radius);
    // edge factor: 0 inside, 1 at rim
    float edge = smoothstep(-radius, 0.0, d);
    float2 dir = normalize(p + float2(0.0001, 0.0001));
    float2 offset = dir * edge * edge * refraction / size;
    float2 uvR = uv - offset * (1.0 + dispersion);
    float2 uvG = uv - offset;
    float2 uvB = uv - offset * (1.0 - dispersion);
    float4 col;
    col.r = tex2D(input, uvR).r;
    col.g = tex2D(input, uvG).g;
    col.b = tex2D(input, uvB).b;
    col.a = tex2D(input, uv).a;
    // specular rim light top
    float spec = pow(edge, 3.0) * smoothstep(0.5, 0.0, uv.y) * 0.35;
    col.rgb += spec;
    return col;
}

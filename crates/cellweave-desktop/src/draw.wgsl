struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}
@vertex fn vs(@location(0) position:vec2<f32>, @location(1) uv:vec2<f32>, @location(2) color:vec4<f32>) -> VertexOut {
    var out:VertexOut;
    out.position=vec4(position,0.0,1.0);
    out.uv=uv;
    out.color=color;
    return out;
}
@group(0) @binding(0) var glyphs: texture_2d<f32>;
@group(0) @binding(1) var glyph_sampler: sampler;
@fragment fn fs(v:VertexOut) -> @location(0) vec4<f32> {
    let coverage=textureSample(glyphs,glyph_sampler,max(v.uv,vec2(0.0))).r;
    return vec4(v.color.rgb,v.color.a*select(1.0,coverage,v.uv.x>=0.0));
}

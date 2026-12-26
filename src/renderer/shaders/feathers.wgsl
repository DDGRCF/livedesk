// 水鸟蒙皮，三个行向量组成一个局部空间到相机空间的刚体变换。
struct Joint { x:vec4f, y:vec4f, z:vec4f }
struct Skeleton { bones:array<Joint,15>, tile:vec4f }
@group(0) @binding(0) var<uniform> flock:array<Skeleton,4>;
@group(0) @binding(1) var plumage:texture_2d<f32>;
@group(0) @binding(2) var brush:sampler;
@group(0) @binding(3) var primaries:texture_2d<f32>;
struct Feather {
    @builtin(position) clip:vec4f,
    @location(0) paint:vec3f,
    @location(1) point:vec3f,
    @location(2) @interpolate(flat) young:u32,
}
fn bone(b:Joint,p:vec3f)->vec3f {
    let v=vec4f(p,1);
    return vec3f(dot(b.x,v),dot(b.y,v),dot(b.z,v));
}
@vertex fn skin(@location(0) a:vec3f,@location(1) b:vec3f,@location(2) joints:vec3f,
                @location(3) paint:vec3f,@builtin(instance_index) i:u32)->Feather {
    let p=mix(bone(flock[i].bones[u32(joints.x)],a),bone(flock[i].bones[u32(joints.y)],b),joints.z);
    let tile=flock[i].tile;
    let projected=vec2f(p.x,0.18-0.986*p.y+0.165*p.z);
    let uv=tile.xy+tile.zw*(vec2f(0.5)+projected/2.24);
    let clip=vec4f(uv*vec2f(2,-2)+vec2f(-1,1),0.5-0.39*(0.986*p.z+0.165*p.y),1);
    return Feather(clip,paint,p,min(i,1u));
}
@fragment fn shade(v:Feather)->@location(0) vec4f {
    let coords=v.paint.xy/vec2f(textureDimensions(plumage));
    let dx=dpdx(coords);
    let dy=dpdy(coords);
    var art:vec4f;
    if v.paint.z>4.5 && v.young==0u {
        art=textureSampleGrad(primaries,brush,coords,dx,dy);
    }else{
        art=textureSampleGrad(plumage,brush,coords,dx,dy);
    }
    let normal=normalize(cross(dpdy(v.point),dpdx(v.point)));
    let n=normal*sign(dot(normal,vec3f(0,0.165,0.986)));
    let diffuse=dot(n,vec3f(-0.42,0.79,0.45));
    let chick=v.young==1u;
    let m=v.paint.z;
    let base=select(vec3f(0.78,0.67,0.56),vec3f(0.35,0.18,0.067),chick);
    var color=mix(base,art.rgb,smoothstep(0.32,0.94,art.a));
    if m>0.5 && m<1.5 {
        color=mix(select(vec3f(0.68,0.24,0.035),vec3f(0.091,0.05,0.04),chick),color,0.43);
    } else if m>1.5 && m<2.5 {
        color=vec3f(0.016,0.008,0.004);
    } else if m>2.5 && m<3.5 {
        color=vec3f(1.0);
    } else if m>3.5 && m<4.5 {
        color=vec3f(0.63,0.175,0.025);
    } else if m>4.5 {
        color*=1.01+(m-5.0)*1.3;
    }
    let cool=mix(vec3f(0.58,0.62,0.75),vec3f(1.12,1.09,1.04),smoothstep(-0.78,0.82,diffuse));
    return vec4f(color*cool,1.0);
}

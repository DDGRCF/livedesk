// 鸭身和倒影都从同一帧三维投影读取，不做姿势选择或形变。
@group(0) @binding(4) var birds:texture_2d<f32>;

@vertex fn duck_vs(@builtin(vertex_index) id:u32,@builtin(instance_index) inst:u32)->V{
    let i=inst%4u;
    let d=f.ducks[i];
    let travel=f.flight[i];
    let rect=f.region[i];
    let reflected=inst<8u;
    let q=corner(id);
    // 阴影受朝向、吃水和离水高度影响，始终在倒影和鸭身下方。
    if inst<4u {
        let delta=q*2.0-1.0;
        let footprint=vec2f(0.31+0.25*abs(cos(d.w)),0.047+0.032*abs(sin(d.w)));
        let pos=d.xy+metric(delta*footprint*d.z);
        return vertex(pos,delta,vec4f(f32(i),1.0,0,0));
    }
    let size=select(d.z,0.0,reflected && travel.x>0.17);
    let limit=mix(vec2f(0.86,0.56),vec2f(1.11),travel.w);
    let offset=(q*2.0-1.0)*limit;
    let uv=rect.xy+rect.zw*(0.5+offset/2.24);
    let y=(offset.y-0.18)*size-travel.x;
    let p=d.xy+metric(vec2f(offset.x*size,select(y,-y,reflected)));
    return vertex(p,uv,vec4f(f32(i),0.0,select(1.0,-1.0,reflected),q.x));
}

@fragment fn duck_fs(v:V)->@location(0) vec4f{
    let i=u32(v.props.x);
    let b=f.ducks[i];
    let t=f.clock.x;
    let refl=v.props.z<0.0;
    if v.props.y==1.0 {
        let falloff=1.0-smoothstep(0.0,0.085,f.flight[i].x);
        let contact=exp(-3.6*dot(v.uv,v.uv));
        return out_color(vec3f(0.002,0.009,0.012),falloff*contact*0.78);
    }
    let paint=textureSampleLevel(birds,samp,v.uv,0.0);
    if paint.a<0.001 {discard;}
    let h=(b.y-v.world.y)*v.props.z/b.z;
    // 岸边的冷色反光只影响下腹，水线轻微起伏，不改变鸟的轮廓和采样位置。
    let crest=0.005*sin(v.world.x*164.0+t*2.9)+0.004*cos(v.world.x*296.0-t*2.0);
    let wet=1.0-smoothstep(0.0,0.105,h);
    let shade=mix(vec3f(1.0,0.972,0.934),vec3f(0.48,0.60,0.68),wet);
    let color=paint.rgb/paint.a*shade*vec3f(1.02,1.01,1.03);
    let alpha=paint.a*smoothstep(0.04,0.18,paint.a)*smoothstep(-0.009,0.003,h-crest);
    if refl {
        let band=sin(v.world.y*776.0+2.5*t+v.world.x*15.0)+sin(v.world.y*288.0-1.54*t);
        let strength=(0.172+0.084*band)*(1.0-smoothstep(0.0,0.59,h));
        return out_color(lighting(color*vec3f(0.74,0.91,0.92)),alpha*strength);
    }
    return out_color(lighting(color),alpha);
}

// 所有纹理按原始坐标采样。运动只改变对象的位置、朝向与网格顶点。
struct Frame {
    clock:vec4f, light:vec4f, spark:vec4f, lily:vec4f, scatter:vec4f,
    ripples:array<vec4f,8>, fish:array<vec4f,5>, swim:array<vec4f,5>,
    ducks:array<vec4f,4>, gestures:array<vec4f,4>, flight:array<vec4f,4>, region:array<vec4f,4>, branches:array<vec4f,10>,
    food:array<vec4f,5>, wood:array<vec4f,18>, radii:array<vec4f,18>, tips:array<vec4f,8>,
}
@group(0) @binding(0) var<uniform> f:Frame;
@group(0) @binding(1) var bank:texture_2d<f32>;
@group(0) @binding(2) var atlas:texture_2d<f32>;
@group(0) @binding(3) var samp:sampler;

struct V {
    @builtin(position) clip:vec4f,
    @location(0) uv:vec2f,
    @location(1) props:vec4f,
    @location(2) world:vec2f,
}
fn corner(i:u32)->vec2f {
    return array<vec2f,6>(vec2f(0,0),vec2f(1,0),vec2f(0,1),vec2f(0,1),vec2f(1,0),vec2f(1,1))[i%6u];
}
fn vertex(p:vec2f,uv:vec2f,params:vec4f)->V{
    return V(vec4f(p*vec2f(2,-2)+vec2f(-1,1),0,1),uv,params,p);
}
fn spin(v:vec2f,a:f32)->vec2f{
    return mat2x2f(cos(a),sin(a),-sin(a),cos(a))*v;
}
fn metric(v:vec2f)->vec2f{return v/vec2f(f.clock.y,1.0);}
fn hash(n:f32)->f32{
    var x=fract(n*0.1031);
    x*=x+33.33;
    return fract(x*(x+x));
}
fn out_color(c:vec3f,a:f32)->vec4f{
    if f.light.w<0.5 {return vec4f(pow(max(c,vec3f(0)),vec3f(1.0/2.2)),a);}
    return vec4f(c,a);
}
fn lighting(c:vec3f)->vec3f{
    let day=c*mix(vec3f(1.0),f.light.rgb,0.68);
    let night=c*vec3f(0.115,0.175,0.36)+vec3f(0.003,0.006,0.019);
    return mix(day,night,f.clock.w);
}

@vertex fn bank_vs(@builtin(vertex_index) i:u32)->V{
    let p=vec2f(f32((i<<1u)&2u),f32(i&2u));
    let r=f.clock.y/(1672.0/941.0);
    let anchor=vec2f(0.5,0.585);
    let uv=(p-anchor)*min(vec2f(r,1.0/r),vec2f(1))+anchor;
    return vertex(p,uv,vec4f(0));
}
@fragment fn bank_fs(v:V)->@location(0) vec4f{
    let t=f.clock.x;
    let p=v.world;
    var c=textureSample(bank,samp,v.uv).rgb;
    if p.y<0.59 {
        // 树冠投影扫过岸边，花丛和岩石的轮廓保持稳定。
        let sun=sin(12.0*p.x+7.0*p.y+t*0.56)*sin(23.0*p.y-8.0*p.x-t*0.39);
        c*=1.0+sun*0.093;
    }else{
        // 两列交叉行进波改变水面受光，不偏移底图采样坐标。
        let a=sin(236.0*p.y+12.0*p.x-t*1.66+sin(p.x*27.0+t*0.7));
        let b=sin(366.0*p.y-22.0*p.x+t*2.17+sin(p.x*46.0-p.y*23.0));
        c*=1.0+(a+b)*0.106;
        c+=vec3f(0.028,0.062,0.051)*smoothstep(1.76,2.0,a+b);
    }
    return out_color(lighting(c),1.0);
}

// 树干、主枝、分枝按骨架的两端直接生成锥形木质枝节。
@vertex fn wood_vs(@builtin(vertex_index) id:u32,@builtin(instance_index) i:u32)->V{
    let q=corner(id);
    let seg=f.wood[i];
    let dir=normalize((seg.zw-seg.xy)*vec2f(f.clock.y,1));
    let axis=vec2f(-dir.y,dir.x);
    let r=mix(f.radii[i].x,f.radii[i].y,q.y);
    let d=(q.x*2.0-1.0)*axis+dir*(q.y-0.5)*1.48;
    let p=mix(seg.xy,seg.zw,q.y)+metric(d*r);
    return vertex(p,q,vec4f(f32(i),axis,0));
}
@fragment fn wood_fs(v:V)->@location(0) vec4f{
    let q=v.uv;
    let i=v.props.x;
    let u=q.x+0.033*sin(q.y*6.7+i)+0.018*sin(q.y*11.0);
    let light=select(u,1.0-u,v.props.z>0.0);
    let grain=sin(u*37.0+1.4*sin(q.y*4.9+i))+0.53*sin(u*101.0+q.y*13.0);
    var c=mix(vec3f(0.015,0.016,0.019),vec3f(0.125,0.067,0.036),smoothstep(0.33,0.91,light+grain*0.11));
    c+=vec3f(0.13,0.093,0.041)*smoothstep(0.86,1.0,light+grain*0.062);
    let end=abs(q.y-0.5)*2.0;
    let edge=abs(q.x-0.5)*2.0+0.39*smoothstep(0.86,1.0,end);
    return out_color(lighting(c),1.0-smoothstep(0.86,1.0,edge));
}

// 锦鲤由截面相接的三角形组成。游动波从鳃盖传到尾柄，胸鳍独立划水。
@vertex fn koi_vs(@builtin(vertex_index) id:u32,@builtin(instance_index) i:u32)->V{
    let info=f.fish[i];
    let phase=f.swim[i].x;
    let q=corner(id);
    let seg=id/6u;
    var u=(f32(seg)+q.x)/24.0;
    var side=q.y*2.0-1.0;
    var fin=0.0;
    if seg>=24u{
        fin=1.0;
        side=select(-1.0,1.0,seg==25u)*q.y;
        u=0.25+0.14*q.x+q.y*(0.13+0.045*sin(phase));
    }
    let belly=sqrt(max(0.0,1.0-pow(abs(u-0.405)/0.405,2.0)));
    let tail=smoothstep(0.745,1.0,u);
    var width=0.169*belly*(1.0-u*0.9)+0.024*smoothstep(0.0,0.13,u)+0.10*tail;
    if fin>0.0 {width=0.22+0.042*cos(phase)-0.055*q.x;}
    // 饱腹主要改变腹部截面。成长增加尾柄后方的鳍宽和胸鳍展开幅度。
    let meal=f.swim[i].z;
    let growth=f.swim[i].w;
    let bite=f.food[i].w;
    width*=1.0+meal*0.50*exp(-45.0*(u-0.43)*(u-0.43))+growth*(0.12+0.41*tail+0.22*fin);
    width+=0.031*sin(3.14159*bite)*exp(-100.0*(u-0.12)*(u-0.12));
    let wave=(0.007+0.132*u*u)*(1.0+0.38*f.swim[i].y)*sin(phase-u*5.6);
    let offset=spin(vec2f(0.36-u,wave+side*width)*info.w,info.z);
    let p=info.xy+metric(offset*vec2f(1,0.58));
    return vertex(p,vec2f(u,side),vec4f(f32(i),fin,q));
}
@fragment fn koi_fs(v:V)->@location(0) vec4f{
    if v.world.y<0.59 {discard;}
    let u=v.uv.x;
    let y=v.uv.y;
    let i=v.props.x;
    let q=v.props.zw;
    let tail=u>0.76;
    let fin=v.props.y>0.5;
    if tail && u>0.927+0.074*abs(y){discard;}
    if fin && length((q-vec2f(0.5,0.18))*vec2f(1.92,1.16))>1.0 {discard;}
    let ivory=vec3f(0.92,0.85,0.62);
    let vermilion=vec3f(0.96,0.117,0.024);
    let gold=vec3f(1.0,0.44,0.039);
    let pattern=cos(u*24.0+i*7.0+sin(y*3.0))+0.52*sin(y*6.0-u*18.0)+0.24*sin(u*50.0+y*5.0);
    var c=mix(ivory,vermilion,smoothstep(-0.15,0.16,pattern));
    if i==1.0 || i==4.0{c=mix(gold,vermilion,smoothstep(0.16,1.33,pattern));}
    if i==3.0 && pattern< -0.38 {c=vec3f(0.035,0.048,0.06);}
    c*=1.0-0.56*y*y;
    c+=vec3f(0.17)*smoothstep(0.89,1.0,1.0-abs(y+0.18));
    if length(vec2f((u-0.14)*7.5,abs(y)-0.76))<0.176 {c=vec3f(0.015);}
    if tail || fin {c=mix(c,ivory,0.5)+vec3f(0.092*cos(y*24.0+u*32.0));}
    let feeding=f.food[u32(i)].z;
    let depth=0.71+0.14*sin(i*3.9+f.clock.x*0.76)+0.12*feeding;
    c+=vec3f(0.20,0.081,0.004)*f.swim[u32(i)].w;
    // 随着鱼在水下前进，水面的亮纹掠过鳞片。
    let shine=sin(428.0*v.world.y+23.0*v.world.x+f.clock.x*2.8);
    c+=vec3f(0.105,0.15,0.14)*smoothstep(0.76,1.0,shine);
    return out_color(lighting(mix(vec3f(0.014,0.124,0.127),c,depth)),select(0.76,0.39,tail||fin));
}

// 图集只作刚体平移与旋转。负高度用于水中镜像，镜像随鸭子同步。
fn card(q:vec2f,rect:vec4f,p:vec2f,pivot:vec2f,size:vec2f,a:f32,alpha:f32,mode:f32)->V{
    let uv=(rect.xy+rect.zw*q)/vec2f(1536,1024);
    return vertex(p+metric(spin((q-pivot)*size,a)),uv,vec4f(alpha,mode,q));
}
fn ring(q:vec2f,p:vec2f,r:f32,height:f32,alpha:f32)->V{
    let d=q*2.0-1.0;
    return vertex(p+metric(d*vec2f(r,height)),d,vec4f(alpha,2.0,0,0));
}
@vertex fn objects_vs(@builtin(vertex_index) id:u32,@builtin(instance_index) i:u32)->V{
    let q=corner(id);
    let t=f.clock.x;
    if i<8u {
        let r=f.ripples[i];
        return ring(q,r.xy,r.w,r.w*0.34,r.z);
    }
    if i<12u {
        let n=i-8u;
        let d=f.ducks[n];
        let k=f.gestures[n].x/6.283185;
        let wake=d.xy-metric(vec2f(cos(d.w),0.33*sin(d.w))*d.z*(0.08+0.62*k));
        let fade=1.0-smoothstep(0.0,0.04,f.flight[n].x);
        return ring(q,wake,d.z*(0.53+0.29*k),d.z*(0.077+0.11*k),fade*0.42*sin(3.14159*k));
    }
    if i<26u {
        let n=i-20u;
        let pads=array<vec3f,6>(vec3f(-0.258,0.008,0.11),vec3f(0.19,-0.038,0.143),vec3f(-0.131,-0.033,0.134),vec3f(0.097,0.047,0.18),vec3f(-0.155,0.057,0.155),vec3f(0,0,0.221));
        let leaf=pads[n];
        let p=f.lily.xy+metric(leaf.xy+vec2f(0.004*sin(t+f32(i)),0.003*cos(t*1.4+f32(i))));
        let a=0.07*sin(f32(i)*4.5+t*0.69)+0.15*f.spark.w;
        return card(q,vec4f(1026,145,490,259),p,vec2f(0.5),vec2f(leaf.z*select(1.0,-1.0,n%2u==0u),leaf.z*0.45),a,1.0,0.0);
    }
    if i<28u {
        let stage=f.lily.z;
        let bloom=i==27u;
        if bloom && stage<3.0 {
            let bud=q*2.0-1.0;
            let size=select(vec2f(0.016,0.031),vec2f(0.023,0.042),stage>1.0);
            let p=f.lily.xy+metric(spin((bud-vec2f(0,1))*size,0.12*sin(t*1.2)+f.spark.w*0.23));
            return vertex(p,bud,vec4f(min(stage,1.0),3,stage,0));
        }
        let w=select(0.084,0.155,bloom);
        let p=select(f.lily.xy+metric(vec2f(0.174,-0.046)),f.lily.xy,bloom);
        return card(q,vec4f(1019,592,515,348),p,vec2f(0.5,0.87),vec2f(w,w*0.66),0.06*sin(t*1.71)+f.spark.w*0.18,select(1.0,0.0,bloom && stage==0.0),0.0);
    }
    if i>=38u {
        let tip=f.tips[i-38u];
        let dense=i%2u==0u;
        let rect=select(vec4f(590,4,320,506),vec4f(81,4,342,506),dense);
        let dir=select(1.0,-1.0,i>41u);
        return card(q,rect,tip.xy,vec2f(select(0.47,0.58,dense),0.02),vec2f(dir*tip.z*rect.z/rect.w,tip.z),tip.w-dir*0.39,1.0,0.0);
    }
    let b=f.branches[i-28u];
    let dense=i%2u==0u;
    let rect=select(vec4f(590,4,320,506),vec4f(81,4,342,506),dense);
    return card(q,rect,b.xy,vec2f(select(0.47,0.58,dense),0.02),vec2f(b.z*rect.z/rect.w,b.z),b.w,1.0,0.0);
}
@fragment fn objects_fs(v:V)->@location(0) vec4f{
    let dx=dpdx(v.uv);
    let dy=dpdy(v.uv);
    if v.props.y==3.0 {
        let p=v.uv;
        let wide=(1.0-p.y*p.y)*(0.78+0.28*p.y);
        let petal=smoothstep(-0.28,0.58,abs(p.x)+0.38*p.y);
        let hue=select(vec3f(0.49,0.58,0.17),vec3f(0.95,0.19,0.31),v.props.z>1.0);
        let c=mix(hue,vec3f(0.064,0.26,0.044),petal)+vec3f(0.39)*exp(-24.0*(p.x+0.14)*(p.x+0.14))*max(0.0,-p.y);
        return out_color(lighting(c),v.props.x*smoothstep(-0.06,0.06,wide-abs(p.x)));
    }
    if v.props.y==2.0 {
        let r=length(v.uv);
        let w=max(fwidth(r),0.008);
        let line=1.0-smoothstep(0.0,w*1.2,min(abs(r-0.94),abs(r-0.72)));
        if v.world.y<0.59 {discard;}
        let breakup=0.69+0.25*sin(v.world.x*108.0+f.clock.x*2.83)+0.15*cos(v.world.y*371.0);
        return out_color(lighting(vec3f(0.78,0.89,0.78)),v.props.x*line*breakup*(0.28+0.58*abs(v.uv.y)));
    }
    let c=textureSampleGrad(atlas,samp,v.uv,dx,dy);
    var alpha=c.a*v.props.x;
    if v.world.y<0.59 {
        // 花梢与下方枝叶共用一部分环境色，使前后层光照一致。
        let r=f.clock.y/(1672.0/941.0);
        let anchor=vec2f(0.5,0.585);
        let backdrop=textureSampleLevel(bank,samp,(v.world-anchor)*min(vec2f(r,1.0/r),vec2f(1))+anchor,0.0).rgb;
        let shade=0.80+0.16*smoothstep(0.05,0.44,v.world.y);
        return out_color(lighting(mix(c.rgb*shade,backdrop,0.135)),alpha);
    }
    return out_color(lighting(c.rgb),alpha);
}

// 花瓣在每次落水前后共用轨迹，落点生成一圈逐渐消散的波纹。
@vertex fn air_vs(@builtin(vertex_index) id:u32,@builtin(instance_index) i:u32)->V{
    let q=corner(id)*2.0-1.0;
    let t=f.clock.x;
    let n=f32(i)+7.0;
    let a=hash(n);
    let b=hash(n+173.0);
    let c=hash(n+51.0);
    // 可照料时，浮叶上留一颗带高光的露珠。
    if i==0u {
        let p=f.lily.xy+metric(vec2f(-0.043,0.008));
        let size=0.011+0.001*sin(t*2.6);
        return vertex(p+metric(q*size),q,vec4f(f.lily.w,4,0,0));
    }
    if i>=10u && i<15u {
        let pellet=f.food[i-10u];
        let p=pellet.xy+metric(vec2f(0.0,0.0015*sin(t*4.0+n)));
        return vertex(p+metric(q*0.009),q,vec4f(pellet.z,5.0,0,0));
    }
    if i<10u {
        let age=t-f.scatter.z-b*0.34;
        let end=0.64+0.32*a;
        let fall=(end-f.scatter.y)*3.5+0.75;
        let k=clamp(age/fall,0.0,1.0);
        let p=vec2f(f.scatter.x+((a-0.43)*0.29*k+0.029*sin(k*12.0+b*6.0)*k)/f.clock.y,mix(f.scatter.y,end,k*k));
        let alpha=select(0.0,1.0,age>0.0 && f.scatter.w>0.0);
        if age>fall+1.1 || f.scatter.w==0.0 {return vertex(vec2f(-1),q,vec4f(0));}
        if age>fall {let r=(age-fall)*0.064;return vertex(p+metric(q*vec2f(r,r*0.33)),q,vec4f(alpha*max(0.0,0.79-r*12.0),3,0,0));}
        return vertex(p+metric(spin(q*vec2f(0.011,0.005),age*4.0+a*8.0)),q,vec4f(alpha,0,a,0));
    }
    if i%3u==1u || i%3u==2u {
        let p=vec2f(fract(a+0.009*t),0.605+b*0.39+0.002*sin(n+t));
        let glint=pow(0.5+0.5*sin(t*(1.5+c)+a*31.0),4.0);
        return vertex(p+metric(q*vec2f(0.008+0.024*c,0.0009+0.0015*a)),q,vec4f(glint*(0.40+0.39*f.spark.y),1,b,0));
    }
    if i%9u==0u && f.spark.x>0.0 {
        let p=vec2f(a+0.034*sin(n+t),0.16+b*0.61+0.026*cos(n+t*1.5));
        return vertex(p+metric(q*0.015),q,vec4f(f.spark.x*(0.58+0.4*sin(t*2.3+n)),2,0,0));
    }
    let age=fract(t*(0.064+c*0.064)+b);
    let k=min(1.0,age*1.32);
    let p=vec2f(fract(a+age*0.074+0.031*sin(k*13.0+n)+0.028*f.clock.z),mix(-0.02,0.62+c*0.36,k));
    let shape=vec2f(0.007+0.005*b,0.002+0.004*abs(sin(n+t*2.1)));
    let d=spin(q*shape,select(t*2.2+n,0.0,k>=1.0));
    return vertex(p+metric(d),q,vec4f(1.0-smoothstep(0.87,1.0,age),0,a,0));
}

@fragment fn air_fs(v:V)->@location(0) vec4f {
    let d=length(v.uv);
    let a=v.props.x;
    if v.props.y==5.0 {
        let gold=mix(vec3f(1.0,0.49,0.054),vec3f(0.34,0.079,0.009),smoothstep(-0.25,0.84,v.uv.y));
        let c=gold+vec3f(0.58)*exp(-11.0*dot(v.uv+0.27,v.uv+0.27));
        return out_color(lighting(c),a*(1.0-smoothstep(0.68,1.0,d)));
    }
    if v.props.y==4.0 {
        let c=vec3f(0.12,0.44,0.37)+vec3f(0.46)*smoothstep(0.2,0.98,d)+vec3f(1.0)*exp(-19.0*dot(v.uv+0.3,v.uv+0.3));
        return out_color(lighting(c),a*(1.0-smoothstep(0.78,1.0,d)));
    }
    if v.props.y==3.0 {return out_color(lighting(vec3f(0.97,0.82,0.78)),a*(1.0-smoothstep(0.0,0.1,abs(d-0.87))));}
    if v.props.y==2.0 {return out_color(vec3f(1.0,0.95,0.38),a*(exp(-d*d*6.0)*0.45+exp(-d*d*74.0)));}
    if v.props.y==1.0 {return out_color(lighting(vec3f(0.72,0.95,0.84)),a*(1.0-smoothstep(0.0,1.0,d)));}
    let pink=mix(vec3f(0.72,0.014,0.13),vec3f(1.0,0.32,0.57),v.props.z)*(0.89+0.31*v.uv.y);
    let edge=d-0.18*v.uv.x+0.16*abs(v.uv.x*v.uv.y);
    return out_color(lighting(pink),a*(1.0-smoothstep(0.65,1.0,edge)));
}

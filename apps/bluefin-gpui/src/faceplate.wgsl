// Orthographic cabinet and tube share the model's physical coordinates.
// A vertex unit is 0.1 mm. +Y points from the audience into the set.
struct Scene {
    view: vec4<f32>,
    optics: vec4<f32>,
    field: vec4<f32>,
    lamp: vec4<f32>,
}
@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var surface: texture_2d<f32>;
@group(0) @binding(2) var program: texture_2d<f32>;
@group(0) @binding(3) var linear_sampler: sampler;
struct Out {
    @builtin(position) coord: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) glass: i32,
    @location(3) local: vec3<f32>,
    @location(4) world: vec3<f32>,
}
@vertex fn vs(@builtin(instance_index) zone:u32, @builtin(vertex_index) vertex:u32, @location(0) p: vec4<i32>, @location(1) st: vec2<f32>, @location(2) n: vec4<f32>) -> Out {
    // One strip per edge. Interpolate between adjacent LEDs rather
    // than sampling the picture once per illuminated wall pixel.
    if zone>0u {
        let edge=(zone-1u)/32u;
        let vertical=edge>=2u;
        let signum=select(-1.,1.,(edge&1u)==1u);
        let corner=array<vec2<f32>,6>(vec2(0.,0.),vec2(1.,0.),vec2(0.,1.),vec2(0.,1.),vec2(1.,0.),vec2(1.,1.))[vertex];
        let t=(f32((zone-1u)%32u)+corner.x)/32.;
        let near=select(.035,.965,signum>0.);
        let along=select(vec2(1.,0.),vec2(0.,1.),vertical);
        let inward=along.yx*(-signum);
        let st=select(vec2(t,1.-near),vec2(near,1.-t),vertical);
        let inside=select(-inward,inward,vertical);
        var energy=vec3(0.);
        for(var i=-5;i<=5;i++){
            let pos=st+along*f32(i)*(.017+.019*corner.y);
            let a=textureSampleLevel(program,linear_sampler,pos,0.).rgb;
            let b=textureSampleLevel(program,linear_sampler,pos+inside*.08,0.).rgb;
            energy+=max(a*a,b*b*.73)/11.;
        }
        let size=vec2(.61,.467)+scene.field.xy;
        let extent=vec2(size.x*abs(scene.optics.x)+.49*abs(scene.optics.y),size.y);
        let local=select(vec2(2.*t-1.,signum),vec2(signum,2.*t-1.),vertical);
        var led:Out;
        led.coord=vec4(scene.view.xy+local*(.486*extent+vec2(.24*corner.y))*scene.view.zw,.99,1.);
        led.glass=2;
        led.uv=vec2(corner.y,0.);
        led.local=vec3(0.);
        led.normal=vec3(0.);
        led.world=sqrt(energy);
        return led;
    }
    let original = vec3<f32>(p.xyz) / 10000.;
    let rel = original.xz-vec2(-.065402,.030781);
    let glass = p.w==1;
    // Vertices are split at the joints on each rigid end cap. The
    // side-mounted dials and nameplates never inherit the screen's scale.
    let stretch = select(clamp(vec2(rel.x/.18,(original.z+.057)/.026),vec2(-.5),vec2(.5)),rel/vec2(.36,.27),glass);
    let delta = stretch*scene.field.xy;
    let m=original+vec3(delta.x,0.,delta.y);
    let cs = scene.optics.xy;
    let x = dot(cs,m.xy);
    let d = m.y*cs.x - m.x*cs.y;
    var o: Out;
    o.coord = vec4(scene.view.xy + vec2(x,m.z)*scene.view.zw, 0.5+d/(1.+scene.field.x), 1.);
    o.uv=st;
    o.glass=p.w;
    o.local=original;
    o.world=vec3(x,d,m.z);
    if p.w==1 {
        let flat_uv=rel/vec2(.36,-.27)+.5;
        // A deflected beam sweeps a longer path near the curved corners.
        // Preserve the centre and edge midpoints in either lens setting.
        let xy=2.*flat_uv-1.;
        let bow=xy*(dot(xy,xy)-1.)*.042;
        o.uv=mix(flat_uv,(st-.5)*2.+.5+bow,scene.optics.w);
    }
    o.normal=vec3(dot(cs,n.xy),n.y*cs.x-n.x*cs.y,n.z);
    return o;
}
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let t=in.uv;
    let phase=t.y*scene.field.z;
    // Integrate the line beam across a physical pixel and cut off past Nyquist.
    let cycles=abs(dpdy(phase))+abs(dpdx(phase));
    var rgb: vec3<f32>;
    if in.glass==2 {
        let color=select(in.world,pow(in.world,vec3(2.2)),scene.optics.z>0.);
        let amount=.68*max(max(in.world.x,in.world.y),in.world.z);
        return vec4(color,amount*(1.-smoothstep(0.,1.,t.x))*exp(-1.5*t.x));
    }
    if in.glass==0 {
        // Mirror-repeat the undisturbed band of material between the
        // two fixed end caps. In particular, speaker holes stay circular.
        var st=t;
        let v=(in.local.z+.07)/.026;
        if v>0. && v<1. && scene.field.y>.01 {
            let copies=1.+2.*round(scene.field.y/.052);
            let repeated=1.-abs(fract(v*copies*.5)*2.-1.);
            let h=select(786.,1262.,t.y<.61621);
            st.y+=(v-repeated)*.026/.467*h/2048.;
        }
        let u=(in.local.x+.1554)/.18;
        if u>0. && u<1. && scene.field.x>.15 && (t.y<.61621 || t.x>.64454) {
            let copies=1.+2.*round(scene.field.x/.36);
            let repeated=1.-abs(fract(u*copies*.5)*2.-1.);
            st.x+=(repeated-u)*.18/.61*select(-728.,1648.,t.y<.61621)/2048.;
        }
        let c=textureSampleLevel(surface,linear_sampler,st,0.);
        // An overhead lamp stays fixed in world space as the cabinet turns.
        // Work in approximate linear light. The atlas includes baked occlusion.
        let albedo=mix(vec3(.025),c.rgb,c.a);
        let n=normalize(in.normal);
        let ray=vec3(-.36,-.78,.56)-in.world;
        let l=normalize(ray);
        let diffuse=max(dot(n,l),0.);
        let highlight=pow(max(0.,dot(n,normalize(l+vec3(0.,-1.,0.)))),28.);
        let power=scene.lamp.w/(.26+dot(ray,ray));
        let tint=scene.lamp.rgb*scene.lamp.rgb;
        let bounce=vec3(.135,.16,.21)+scene.lamp.w*(.47+.22*tint);
        rgb=sqrt(albedo*albedo*(bounce+power*diffuse*(.35+1.5*tint))+.028*tint*power*highlight);
    } else {
        // Sample the decoder's texture only on the original faceplate.
        let edge=abs(in.local.xz-vec2(-.065402,.030781))/vec2(.18,.135);
        if max(edge.x,edge.y)>1.003 {discard;}
        let uv=t;
        let sig=textureSampleLevel(program,linear_sampler,clamp(uv,vec2(0.),vec2(1.)),0.).rgb;
        let inside=all(uv>=vec2(0.)) && all(uv<=vec2(1.));
        let n=normalize(in.normal);
        let r=reflect(vec3(0.,1.,0.),n);
        let highlight=(r.xz-vec2(-.20,.29))/vec2(.36,.116);
        let fresnel=.043+.957*pow(1.-clamp(-n.y,0.,1.),5.);
        let reflection=fresnel*(vec3(.052,.063,.08)+scene.lamp.rgb*scene.lamp.w*(.13+3.4*exp(-dot(highlight,highlight))));
        let q=max(.00001,cycles*3.14159265);
        let beam=.2182*sin(q)/q*(1.-smoothstep(.40,.59,cycles));
        let light=pow(max(.01,(1.-beam*cos(phase*6.2831853))/(1.+beam)),1./2.2);
        let vignette=1.-mix(.06,.34,scene.optics.w)*smoothstep(.42,.69,length(t-.5));
        let emission=select(vec3(.017,.024,.025),sig,inside)*mix(1.,light,scene.field.w);
        rgb=emission*vignette*(1.-fresnel)+reflection*scene.optics.w;
    }
    if scene.optics.z>0. { rgb=pow(max(rgb,vec3(0.)),vec3(2.2)); }
    return vec4(rgb,1.);
}

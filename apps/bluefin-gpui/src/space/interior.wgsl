// Same metre-scale geometry and camera as the WebGL / XR path.
struct Scene {
    project: mat4x4f, view: mat4x4f, eye: vec4f, lamp: vec4f, feet: vec4f,
    media: vec4f, effects: vec4f, visitors: array<vec4f,5>,aperture:vec4f,sky:vec4f,
}
@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var linearSampler: sampler;
@group(0) @binding(2) var atlas: texture_2d<f32>;
@group(0) @binding(3) var painting: texture_2d<f32>;
@group(0) @binding(4) var chassis: texture_2d<f32>;
@group(0) @binding(5) var album: texture_2d<f32>;
@group(0) @binding(6) var movie: texture_2d<f32>;
@group(0) @binding(7) var plate: texture_2d<f32>;
@group(0) @binding(8) var lightmap: texture_2d<f32>;
@group(0) @binding(9) var timber: texture_2d<f32>;
@group(0) @binding(10) var hardware: texture_2d<f32>;
@group(0) @binding(11) var transferMap: texture_2d<f32>;
@group(0) @binding(12) var waterfront:texture_2d<f32>;
@group(0) @binding(13) var stillLife:texture_2d<f32>;
struct Vertex {
    @builtin(position) pos:vec4f,
    @location(0) p:vec3f, @location(1) n:vec3f, @location(2) uv:vec2f,
    @location(3) @interpolate(flat) m:i32, @location(4) base:vec3f,
    @location(5) @interpolate(flat) batch:u32,
    @location(6) edgeLight:vec3f,
    @location(13) transport:vec4f,
    @location(7) @interpolate(flat) cell0:vec3f,
    @location(8) @interpolate(flat) cell1:vec3f,
    @location(9) @interpolate(flat) cell2:vec3f,
    @location(10) @interpolate(flat) cell3:vec3f,
    @location(11) @interpolate(flat) cell4:vec3f,
    @location(12) @interpolate(flat) cell5:vec3f,
}
@vertex fn vs(@location(0) point:vec3f, @location(1) n:vec3f, @location(2) uv:vec2f,
    @location(3) material:f32, @location(4) base:vec3f, @location(5) transport:vec4f, @builtin(instance_index) batch:u32)->Vertex {
    var angle=0.; var off=vec3f(0.); var tint=base;
    if batch==1u {angle=scene.eye.w;off=vec3f(0.,.722,-1.59);}
    if batch>=2u {
        let guest=scene.visitors[batch-2u];
        angle=-guest.z;off=vec3f(guest.x,0.,guest.y);
        if material==35. {
            let colors=array(vec3f(.95,.63,.29),vec3f(.39,.77,.85),vec3f(.69,.58,.99),vec3f(.39,.82,.55),vec3f(.99,.46,.51));
            tint=colors[batch-2u];
        }
    }
    let c=cos(angle);let s=sin(angle);
    let turn=mat3x3f(vec3f(c,0.,-s),vec3f(0.,1.,0.),vec3f(s,0.,c));
    let p=turn*point+off;
    var clip=scene.project*scene.view*vec4f(p-scene.eye.xyz,1.);
    clip.z=(clip.z+clip.w)*.5;
    var edgeLight=vec3f(0.);
    if material==52. && scene.media.w>.5 && scene.media.y>.5 && scene.aperture.x>0. {
        edgeLight=perimeterColor(p-select(select(vec3f(0.,1.211,.714),vec3f(0.,1.278,.13),scene.media.x==10.),vec3f(0.,1.54,.48),scene.media.x==9.));
    }
    var patches:array<vec3f,6>;
    if material==52. && scene.media.y>.5 {
        if scene.media.x!=10. {
            let mean=.5*(radiance(vec2f(1.,0.))+radiance(vec2f(1.,1.)));
            for(var index=0;index<6;index++){patches[index]=mean;}
        } else {
            for(var index=0;index<6;index++){
                patches[index]=radiance(vec2f(f32(index%3),f32(index/3)));
            }
        }
    }
    return Vertex(clip,p,turn*n,uv,i32(material+.5),tint,batch,edgeLight,transport,
        patches[0],patches[1],patches[2],patches[3],patches[4],patches[5]);
}
fn tex(t:texture_2d<f32>,q:vec2f)->vec3f {
    return textureSampleLevel(t,linearSampler,q,0.).rgb;
}
// Use the same six area emitters as the offline integrator. Samples
// never leave the GPU. Squaring approximates the video transfer curve.
fn radiance(cell:vec2f)->vec3f {
    var sum=vec3f(0.);
    for(var j=0;j<2;j++){
        for(var k=0;k<2;k++){
            let q=(cell+(vec2f(f32(k),f32(j))+.5)/2.)/vec2f(3.,2.);
            let rgb=tex(movie,q);
            sum+=rgb*rgb;
        }
    }
    return sum/4.;
}
fn blob(q:vec2f)->f32 {return 1./(1.+dot(q,q));}
fn grain(x:vec2f)->f32 {
    var a=fract(x.xyx*vec3f(.1031,.103,.0973));
    a+=dot(a,a.yzx+33.33);
    return fract((a.x+a.y)*a.z);
}
// Diffuse and normalized GGX response from a finite area emitter.
fn lamp(delta:vec3f,n:vec3f,v:vec3f,r:f32)->vec2f {
    let l=normalize(delta);let h=normalize(l+v);
    let nl=max(0.,dot(n,l));let nv=max(.001,dot(n,v));let nh=max(0.,dot(n,h));
    let a2=max(.016,r*r*r*r);
    let d=1.-nh*nh*(1.-a2);
    let k=(r+1.)*(r+1.)*.125;
    let g=1./((nl*(1.-k)+k)*(nv*(1.-k)+k));
    let spec=a2*g/(12.56637*d*d);
    return vec2f(.09+nl,nl*spec)/(.42+dot(delta,delta));
}
fn strip(q:vec2f,inset:vec2f)->vec3f{
    let pos=clamp(q,vec2f(.027),vec2f(.973));
    let rim=tex(movie,pos);
    let inside=tex(movie,pos+inset);
    return mix(rim*rim,inside*inside,.21+.61*(1.-smoothstep(.0,.09,max(rim.r,max(rim.g,rim.b)))));
}
// The panorama is 1774 x 887. These masks stay registered to the room
// when the camera rotates. The glazing is self-luminous, with cutouts
// for the reading lamp, the table and the foreground plant.
fn footprint(p:vec2f,centre:vec2f,r:vec2f)->f32 {
    let q=(p-centre)/r;
    return dot(q,q);
}
fn pool(p:vec2f,centre:vec2f,r:vec2f)->f32 {
    let q=1.+footprint(p,centre,r);
    return 1./(q*q);
}
// In the seat projection a light can strike an object on the table,
// the polished stone below it, or the console behind it. Separate these
// layers before adding the reflected image and the grazing strip light.
fn softOval(p:vec2f,centre:vec2f,r:vec2f)->f32 {
    return 1.-smoothstep(.77,1.12,footprint(p,centre,r));
}
fn cutGlass(p:vec2f)->vec3f {
    let vase=softOval(p,vec2f(841.,622.),vec2f(23.,27.));
    let tumbler=(1.-smoothstep(16.,19.,abs(p.x-894.)))*(1.-smoothstep(17.,21.,abs(p.y-658.)));
    let neck=(1.-smoothstep(10.,14.,abs(p.x-999.)))*(1.-smoothstep(13.,17.,abs(p.y-589.)));
    let body=(1.-smoothstep(20.,26.,abs(p.x-999.)))*(1.-smoothstep(21.,26.,abs(p.y-625.)));
    return vec3f(vase,tumbler,max(neck,body));
}
fn petals(p:vec2f)->f32 {
    let peach=softOval(p,vec2f(811.,584.),vec2f(31.,31.));
    let ivory=softOval(p,vec2f(856.,558.),vec2f(37.,24.));
    let pink=softOval(p,vec2f(905.,581.),vec2f(19.,23.));
    return max(max(peach,ivory),max(pink,softOval(p,vec2f(841.,585.),vec2f(36.,22.))));
}
fn highlights(detail:vec2f,p:vec2f,photo:vec3f,left:vec3f,right:vec3f,glass:vec3f,bloom:f32)->vec3f {
    // Retain the cut facets and petal veins from the photograph. Derive
    // the local slope in texture space so glints track the object on zoom.
    let dx=tex(stillLife,detail+vec2f(.00064,0.)).g-tex(stillLife,detail-vec2f(.00064,0.)).g;
    let dy=tex(stillLife,detail+vec2f(0.,.00119)).g-tex(stillLife,detail-vec2f(0.,.00119)).g;
    let slope=clamp(length(vec2f(dx,dy))*2.27,0.,1.);
    let axis=dot(glass,(vec3f(p.x)-vec3f(841.,895.,1001.))/vec3f(21.,18.,24.));
    let rim=pow(min(1.,abs(axis)),4.);
    let facing=clamp(.5+.39*axis+dx*.71,.025,.975);
    let source=mix(left,right,facing);
    let shine=smoothstep(.12,.77,photo.g);
    let crystal=max(max(glass.x,glass.y),glass.z);
    let facet=shine*(.113+.37*slope)+slope*slope*.061;
    let thickness=smoothstep(.16,.52,photo.r);
    let fresnel=.041+.62*rim*rim;
    let transmission=vec3f(.95,.89,.78)*(.007+.036*thickness)*(.43+fresnel);
    let glint=source*(vec3f(facet*(.47+.46*fresnel))+transmission)*crystal;
    // Thin petals scatter transmitted light, with the brightest response
    // at their edges. The opaque centre stays shaded.
    let scatter=mix(left,right,clamp(.46+(p.x-840.)*.004+dx*.89,.16,.84));
    let paper=photo*photo*(.096+.121*thickness)+photo*(.018+.040*slope);
    return glint+scatter*paper*bloom;
}
fn fixtures(p:vec2f,photo:vec3f,level:f32,balance:vec3f)->vec3f {
    // Pools from the standing lamps, the votives and the ceiling cans.
    // Preserve the baked contact shadows and falloff in the materials.
    let left=pool(p,vec2f(313.,469.),vec2f(64.,90.));
    let right=pool(p,vec2f(1460.,516.),vec2f(115.,84.));
    let candle=pool(p,vec2f(1050.,630.),vec2f(108.,47.));
    let wash=pool(p,vec2f(754.,319.),vec2f(143.,221.))+pool(p,vec2f(1020.,319.),vec2f(143.,221.));
    let table=pool(p,vec2f(877.,615.),vec2f(350.,112.));
    var direct=0.;
    if p.y<255. {
        let a=abs(p.x-887.);
        direct=pool(vec2f(a,p.y),vec2f(141.,186.),vec2f(19.,12.))
            +pool(vec2f(a,p.y),vec2f(500.,199.),vec2f(22.,14.))
            +pool(vec2f(a,p.y),vec2f(860.,106.),vec2f(31.,16.));
    }
    let bulbs=direct+pool(p,vec2f(313.,431.),vec2f(33.,6.))
        +pool(p,vec2f(1460.,486.),vec2f(40.,7.))+pool(p,vec2f(1049.,619.),vec2f(21.,19.))
        +pool(p,vec2f(299.,526.),vec2f(12.,13.));
    let local=left+right+candle;
    let diffuse=photo*photo;
    let cold=vec3f(.36,.58,.96)*(.009+.043*pool(p,vec2f(347.,569.),vec2f(205.,91.)));
    let residual=min(diffuse,vec3f(.105))*cold*(1.-smoothstep(.02,.4,bulbs));
    let warm=mix(vec3f(1.,.92,.82),balance,vec3f(.38));
    let bounce=1.38+.79*wash+.99*local+.67*table;
    let glow=vec3f(1.,.63,.31)*(.028*local+(.043+diffuse.r*2.8)*bulbs);
    return residual+level*(diffuse*warm*bounce+glow);
}
// Trace a ray from the centre of the actual video rectangle through
// this point on the dome. The Infinity norm intersects the four edges.
// Sampling at vertices amortizes the work across pixels at high DPI.
fn perimeterColor(ray:vec3f)->vec3f {
    let d=ray.xy*scene.aperture.xy+(scene.aperture.zw-.5)*max(0.,-ray.z);
    let radius=max(.00001,max(abs(d.x),abs(d.y)));
    let edge=0.5+0.5*d/radius;
    let side=abs(d.x)>abs(d.y);
    let axis=select(vec2f(.027,0.),vec2f(0.,.046),side);
    let inset=(.5-edge)*.216;
    let mid=strip(edge,inset);
    let nearPair=strip(edge+axis,inset)+strip(edge-axis,inset);
    let farPair=strip(edge+2.*axis,inset)+strip(edge-2.*axis,inset);
    return (mid*4.+nearPair*2.+farPair)*.1;
}
@fragment fn fs(i:Vertex)->@location(0) vec4f {
    let p=i.p;let uv=i.uv;let m=i.m;
    var n=normalize(i.n);let v=normalize(scene.eye.xyz-p);
    let tint=scene.lamp.rgb*scene.lamp.rgb;let level=scene.lamp.w;
    let cinema=scene.effects.z>.5;
    let hasPicture=scene.media.y>.5;
    let era=i32(scene.media.x);
    var a=i.base;var rough=.61;var shine=.046;
    var emission=vec3f(0.);
    let pitch=max(.00001,length(vec2f(dpdx(uv.y),dpdy(uv.y))));
    let pixelWidth=max(length(dpdx(p)),length(dpdy(p)));
    let widthUV=max(length(dpdx(uv)),length(dpdy(uv)));
    if m==53 {
        let view=tex(waterfront,uv);
        // High transmission head-on and increasing Fresnel loss at grazing angles.
        let mu=clamp(max(abs(v.x),abs(v.z))*.86+.14,0.,1.);
        let f=.044+.956*pow(1.-mu,5.);
        // Night imagery contains its own emissive windows and reflections.
        // Reconstruct a daylight plate without carrying those hot pixels
        // into the sunlit facade. Stagger the transition by window bank.
        let day=scene.sky.x;
        let group=grain(floor(uv*vec2f(195.,140.)));
        let lamps=1.-smoothstep(.045+.29*group,.45+.41*group,day);
        let peak=max(view.r,max(view.g,view.b));
        let emission=smoothstep(.19,.54,peak);
        let night=view*vec3f(.89,.92,.97)*(1.-emission*(1.-lamps));
        let contrast=dot(min(view,vec3f(.28)),vec3f(.22,.62,.16));
        let haze=smoothstep(2.,12.,abs(p.x));
        let facade=vec3f(.21,.263,.318)*(.64+.21*abs(n.x)+.45*haze);
        var sunlit=facade+contrast*.39+vec3f(.029,.051,.078)*group;
        if i.base.r<.2 {
            let cloud=clamp(view.b*3.7,0.,1.);
            sunlit=mix(vec3f(.235,.482,.735),vec3f(.866,.908,.958),cloud);
        }else if i.base.r<.8 {
            sunlit=vec3f(.145,.288,.424)+contrast*vec3f(.49,.57,.71);
        }
        let skyline=mix(night,sunlit,smoothstep(.08,.95,day))*(1.-f*.64);
        return vec4f(skyline+f*vec3f(.018,.026,.04),1.);
    }
    if m==52 {
        var photo=tex(plate,uv);
        let seam=min(uv.x,1.-uv.x);
        if seam<.022 && uv.x>=0. && uv.x<=1. {photo=mix(photo,tex(plate,vec2f(1.-uv.x,uv.y)),.5*(1.-smoothstep(0.,.022,seam)));}
        let ray=p-select(select(vec3f(0.,1.211,.714),vec3f(0.,1.278,.13),scene.media.x==10.),vec3f(0.,1.54,.48),era==9);
        let viewRay=p-scene.eye.xyz;
        var contact=1.;
        if abs(p.y-.722)<.002 && scene.feet.x>0. {
            let floorHit=p.xz-vec2f(0.,-1.59);
            let c=cos(scene.eye.w);let s=sin(scene.eye.w);
            let pos=abs(mat2x2f(vec2f(c,s),vec2f(-s,c))*floorHit-vec2f(0.,scene.feet.y));
            let toe=max(vec2f(abs(pos.x-scene.feet.x)-scene.feet.z,pos.y-scene.feet.w),vec2f(0.));
            let hull=max(pos-vec2f(scene.feet.x+scene.feet.z,scene.feet.w),vec2f(0.));
            contact=(1.-.68*blob(hull*12.))*(1.-.92*blob(toe*74.));
        }
        // Nyquist fade for baked yarn and cane. UV measures material repeats.
        let yarn=abs(i.base.b-.235)<.002;
        let cane=abs(i.base.b-.196)<.002;
        if yarn || cane {
            let q=fract(uv);
            let y=select(.5,0.,yarn);
            let footprintUV=clamp(widthUV*.28,.001,.065);
            var fibre=vec3f(0.);
            for(var j=0;j<4;j++){
                let d=vec2f(f32(j%2)-.5,f32(j/2)-.5)*2.*footprintUV;
                fibre+=tex(painting,vec2f(.001,.001+y)+fract(q+d)*vec2f(.998,.498))*.25;
            }
            // Use the worn surfaces for colour. The high resolution bake
            // supplies small-scale relief only while the fibres are resolved.
            let size=vec2f(1774.,887.);
            if yarn {
                let along=abs(fract(uv.x*.206)*2.-1.);
                let across=abs(fract(uv.y*.296+.14)*2.-1.);
                let swatch=vec2f(1278.+across*56.-along*20.,464.+along*45.);
                let relief=.24*(1.-smoothstep(.03,.15,widthUV));
                photo=tex(plate,swatch/size)*(1.+relief*(fibre.r-.55));
                photo*=.84+.17*abs(dot(n,normalize(vec3f(-.21,.70,.68))));
            }else{
                let panel=clamp(uv/vec2f(8.,7.5),vec2f(0.),vec2f(1.));
                let slot=706.+124.*step(-.33,p.x)+131.*step(.33,p.x);
                let source=(vec2f(slot,541.)+vec2f(99.)*panel)/size;
                let border=min(panel,1.-panel);
                let inset=smoothstep(0.,.07,min(border.x,border.y));
                let relief=.16*(1.-smoothstep(.015,.065,widthUV));
                photo=tex(plate,source)*(.68+.32*inset)*(1.+relief*(fibre.r-.39));
            }
        }
        // Feather the wallpaper repairs behind the two freestanding lamps.
        if abs(i.base.b-.671)<.002 {
            let low=mix(vec2f(289.,93.),vec2f(219.,114.),step(6.5,f32(era)));
            let span=mix(vec2f(23.,40.),vec2f(46.,48.),step(6.5,f32(era)));
            let local=(uv*vec2f(630.,315.)-low)/span;
            let border=min(local,1.-local);
            let start=mix(vec2f(229.,88.),vec2f(218.,65.),step(6.5,f32(era)));
            let extent=mix(vec2f(24.,43.),vec2f(48.,49.),step(6.5,f32(era)));
            let behind=tex(plate,(start+local*extent)/vec2f(630.,315.));
            photo=mix(behind,photo,smoothstep(.018,.19,min(border.x,border.y)));
        }
        // Reconstruct the backing behind free-standing furniture from the
        // neighbouring wall finish. Avoid a second lamp or palm at a distance.
        if era==6 && abs(p.z+2.68)<.001 && p.x< -1.18 {
            let paper=abs(fract(p.xy*vec2f(.76,.67))*2.-1.);
            let pattern=tex(plate,(vec2f(307.,114.)+paper*vec2f(22.,24.))/vec2f(630.,315.));
            let fade=(1.-smoothstep(2.21,2.55,p.y))*(1.-smoothstep(-1.44,-1.18,p.x));
            photo=mix(photo,pattern*(.54+.39*smoothstep(0.,2.,p.y)),fade);
        }
        if era==7 && abs(p.x-3.05)<.001 && uv.x<.873 {
            let wallChart=uv*vec2f(630.,315.);
            let u=466.+abs(fract((wallChart.x-480.)/38.)*2.-1.)*17.;
            let glazing=tex(plate,vec2f(u,clamp(wallChart.y,84.,177.))/vec2f(630.,315.));
            let cladding=tex(plate,vec2f(u,183.+.35*clamp(wallChart.y-176.,0.,36.))/vec2f(630.,315.));
            let band=smoothstep(83.,90.,wallChart.y)*(1.-smoothstep(166.,171.,wallChart.y));
            photo=mix(photo,mix(cladding,glazing,band),1.-smoothstep(538.,550.,wallChart.x));
        }
        let weave=abs(i.base.b-.412)<.004;
        let rug=abs(i.base.b-.224)<.004;
        // A square patch is sampled in metres on the horizontal plane.
        // Mirror the repeat and rotate the second layer to conceal joins.
        if rug {
            let q=abs(fract(p.xz*1.18)*2.-1.);
            let diag=vec2f(p.x+p.z,p.x-p.z);
            let r=abs(fract(diag*.694+.21)*2.-1.);
            var chart=vec4f(227.,245.,248.,266.);
            if era==6 {chart=vec4f(292.,254.,309.,271.);}
            if era==7 {chart=vec4f(228.,252.,246.,270.);}
            if era==8 {chart=vec4f(179.,230.,198.,249.);}
            if era==9 {chart=vec4f(303.,254.,321.,272.);}
            if era==10 {chart=vec4f(185.,219.,205.,239.);}
            let scale=vec2f(630.,315.);
            let coarse=tex(plate,mix(chart.xy,chart.zw,q)/scale);
            let fine=tex(plate,mix(chart.xy,chart.zw,r)/scale);
            let pile=grain(floor(p.xz*259.));
            photo=(coarse*.55+fine*.45)*(1.+.33*(pile-.5)*(1.-smoothstep(.003,.01,pixelWidth)));
            if era==5 {
                let radius=length((p.xz-vec2f(0.,-.12))/vec2f(1.59,.892));
                let base=vec3f(.435,.297,.204)*(.66+.87*photo.g);
                photo=mix(photo*vec3f(.94,.93,.86),base,smoothstep(.974,1.009,radius+.009*(pile-.5)));
                photo*=1.-.41*exp(-abs(radius-1.009)*69.);
                let gap=max(abs(vec2f(abs(p.x)-2.30,p.z+1.43))-vec2f(.414,.347),vec2f(0.));
                photo*=1.-.67*blob(gap*10.);
            }
        }
        if abs(i.base.b-.494)<.002 {
            let fold=dot(n,normalize(vec3f(-.392,.163,.91)));
            let cotton=grain(floor(p.xy*380.));
            photo*=.75+.26*fold+.064*(cotton-.5);
        }
        if weave || rug {
            let fibre=grain(floor((p.xz+p.y*vec2f(.47,1.))*660.));
            photo*=1.+.23*(fibre-.5)*(1.-smoothstep(.0006,.003,pixelWidth));
            if weave {
                let edge=1.-abs(dot(n,v));
                let thread=cos(1560.*(p.x+p.z)+p.y*74.)*(1.-smoothstep(.001,.004,pixelWidth));
                let cloth=select(photo,mix(photo,vec3f(.131,.143,.188),.41),era==10);
                photo=cloth*(.73+.27*max(n.y,0.)+.057*thread)+.069*edge*edge;
            }
            if rug && era==10 {
                let foot=vec2f(abs(p.x),p.z)-vec2f(1.246,-1.497);
                let shadow=blob(foot*vec2f(5.,5.));
                let table=blob((p.xz-vec2f(0.,-.776))*vec2f(2.,4.));
                photo*=.89-.51*shadow-.38*table;
            }
        }
        // The low chair and the armchair share the same soft ribbed pile.
        // The fabric axes are measured in metres over the rounded corners.
        if era==5 && p.z< -.82 && abs(p.x)>1.73 && p.y<1.46 && uv.y>.83 && (weave || (p.x< -1.8 && p.y<.54 && p.z> -1.98 && p.z< -1.07 && !rug)) {
            let cord=cos(789.*(p.x+.88*p.z)+sin(p.y*8.));
            let rib=.094*cord*(1.-smoothstep(.002,.006,pixelWidth));
            let nap=1.-abs(dot(n,v));
            let textile=vec3f(.365,.217,.105)*(.76+.93*photo.g+rib);
            photo=textile*(.88+.29*max(0.,n.y))+.048*nap*nap;
        }
        let paths=i.transport*i.transport;
        var indirect=paths/max(vec4f(.02),1.-paths);
        var brightness=clamp(.59+1.06*paths.x,.55,1.27);
        // Cycles camera uses a 2.6-wide frustum. Project metres, independent
        // of device orientation, zoom, screen shape and current gaze.
        let lens=ray.xy*vec2f(1.,-12./7.)/max(.001,-ray.z*2.6);
        let weight=(1.-smoothstep(.44,.5,max(abs(lens.x),abs(lens.y))))*
            (1.-smoothstep(0.,.12,length(viewRay-ray)))*step(.001,-ray.z);
        if weight>0. {
            let tile=vec2f(f32((era-5)%2),f32((era-5)/2));
            let field=tex(lightmap,(tile+clamp(.5+lens,vec2f(.002),vec2f(.998)))/vec2f(2.,3.));
            let flux=field*field;
            brightness=mix(brightness,.22+1.8*field.r,weight*.78);
            indirect.y=mix(indirect.y,flux.g*1.8,weight);
            indirect.z=mix(indirect.z,flux.b*1.7,weight);
        }
        // Dedicated speaker materials. No colour or reflections are copied
        // from the photographed baffle. All source vectors are world-space.
        let finish=i32(i.base.b*255.+.5);
        if finish>=208 && finish<=212 {
            // RGB represents linear diffuse reflectance, roughness and F0.
            var surface=vec3f(.016,.345,.041);
            if finish==209 {surface=vec3f(.068,.49,.052);}
            if finish==210 {surface=vec3f(.012,.78,.023);}
            if finish==211 {surface=vec3f(.023,.29,.51);}
            if finish==212 {surface=vec3f(.032,.51,.046);}
            let r=surface.y;
            let f0=surface.z;
            let fleck=(grain(floor((p.xy+p.z*vec2f(.4,.82))*920.))-.5)*(1.-smoothstep(.0004,.002,pixelWidth));
            let albedo=surface.x*vec3f(.97,.98,1.)*(1.+.11*fleck);
            let shine=mix(vec3f(f0),vec3f(1.),pow(1.-clamp(dot(n,v),0.,1.),5.));
            let spot=lamp(vec3f(-.69,1.977,-.64)-p,n,v,r)+lamp(vec3f(.69,1.977,-.64)-p,n,v,r);
            let local=lamp(vec3f(1.56,1.11,-.996)-p,n,v,r)+lamp(vec3f(-1.485,.956,-.98)-p,n,v,r);
            let key=.48*spot+.078*local;
            let warm=mix(vec3f(1.),scene.lamp.rgb,.48)*level;
            let ambient=mix(vec3f(.029,.055,.13),vec3f(.73,.824,.974),scene.sky.x);
            let windowLight=lamp(vec3f(-1.755,1.29,-.44)-p,n,v,max(.48,r));
            var result=warm*(albedo*(.16+.68*brightness+key.x)+shine*min(1.4,key.y));
            result+=ambient*(albedo*(.024+min(1.4,indirect.y))+shine*windowLight.y*.19);
            if hasPicture {
                let screen=mix((i.cell0+i.cell3)*.5,(i.cell2+i.cell5)*.5,step(0.,p.x));
                let tv=lamp(vec3f(sign(p.x)*.71,1.278,-1.572)-p,n,v,max(.45,r));
                result+=screen*(albedo*(min(indirect.z,1.)+.13*tv.x)+shine*.19*tv.y);
                if scene.media.w>.5 {
                    let ledLight=lamp(vec3f(sign(p.x)*1.54,1.12,-1.669)-p,n,v,max(.39,r));
                    result+=i.edgeLight*(albedo*(min(indirect.w,1.)+.11*ledLight.x)+shine*.17*ledLight.y);
                }
            }
            // The dark baffle reflects broad bands of the room at grazing
            // angles. A bright ceiling is visible low in each concave cone.
            let refl=reflect(-v,n);
            let ceiling=smoothstep(.18,.93,refl.y);
            let rim=1.-smoothstep(.0003,.0031,abs(abs(p.x)-1.246)-.112);
            let bevel=(1.-rim)*step(-1.351,p.z)*step(.534,p.y);
            let occlusion=1.-.41*smoothstep(.54,.78,uv.x);
            let cabinet=1.-step(.5,abs(i.base.b*255.-208.));
            let accent=1.-step(.5,abs(i.base.b*255.-211.));
            let diaphragm=1.-step(.5,abs(i.base.b*255.-209.));
            let cavity=mix(1.,.44+.56*occlusion,diaphragm);
            let indirectSpec=warm*(.038+.57*ceiling+.18*max(0.,refl.y));
            result*=cavity*(1.-.34*diaphragm);
            result+=shine*indirectSpec*(.61+.39*diaphragm);
            result+=warm*(.048*bevel*cabinet+.046*accent);
            result+=ambient*.038*shine*smoothstep(.23,.93,abs(refl.x));
            return vec4f(sqrt(result/(1.+result*.2)),1.);
        }
        // Continuous surface coordinates across the three wall panels.
        // No scene.media.w>.5 masks, plant shadows or city pixels from the old panorama
        // belong on the window mullions or on the plaster behind the seats.
        if finish==220 || finish==221 {
            let aggregate=grain(floor(vec2f(p.x+p.z,p.y)*397.));
            let grainScale=1.-smoothstep(.002,.008,pixelWidth);
            let frame=1.-step(.5,abs(i.base.b*255.-220.));
            let top=max(0.,2.035-p.y);
            let pigment=mix(vec3f(.202,.168,.151),vec3f(.088,.091,.096),frame);
            let finishColor=pigment*pigment*(1.+.14*grainScale*(aggregate-.5));
            let outside=mix(vec3f(.021,.038,.078),vec3f(.75,.83,1.),scene.sky.x);
            let lamps=mix(vec3f(1.),scene.lamp.rgb,.57)*(.16+brightness);
            var result=finishColor*(outside*(.072+indirect.y)+level*lamps);
            let fresnel=pow(1.-clamp(abs(dot(n,v)),0.,1.),4.);
            result+=frame*(.003+.026*fresnel)*(level*lamps+outside*.32);
            if hasPicture {
                let film=mix((i.cell0+i.cell3)*.5,(i.cell2+i.cell5)*.5,smoothstep(-1.5,1.5,p.x));
                result+=finishColor*film*(.087+indirect.z);
                if scene.media.w>.5 {
                    let strip=exp(-235.*abs(top-.039));
                    let wash=exp(-10.*top);
                    result+=i.edgeLight*(.37*strip+.076*wash+.033*min(1.,indirect.w))*(1.-.73*frame);
                }
            }
            return vec4f(sqrt(result/(1.+result*.2)),1.);
        }
        if finish==219 {
            // The atlas records are tilted in the photograph. Pick the ink
            // from the same spine at a fixed height to avoid a second tilt.
            let refY=mix(.482,.364,step(6.5,f32(era)));
            let paper=grain(floor(vec2f(p.x+p.z,p.y)*275.));
            let ink=tex(plate,vec2f(uv.x,refY));
            photo=mix(ink,photo,.24)*(.93+.13*paper);
        }
        let energy=(.022+1.55*level*brightness)*mix(vec3f(1.),scene.lamp.rgb,vec3f(.41));
        var room=photo*photo*contact*energy;
        let facing=clamp(abs(dot(n,v)),0.,1.);
        let shade=.82+.18*max(n.y,max(0.,n.z));
        let grazing=pow(1.-facing,4.)*select(.09,.58,finish==255 || finish==217);
        room=room*shade+level*grazing*vec3f(.041,.032,.025);
        // Relight the inlaid strips and their existing indirect spill.
        // The side masks isolate the photographed teal and magenta light
        // from the grooves, cones and wood. The ledge faces the bottom edge.
        if era==10 && finish!=222 && finish!=218 && finish!=216 && finish!=188 {
            var pixel=uv*vec2f(1774.,887.);
            var visibility=1.;
            // Project one continuous, higher-resolution material over the
            // table, bouquet, reflected stems, contact shadows and carpet.
            // The reference view looks down 0.55556 radians from the seat.
            let depth=-.5274154*ray.y-.8496076*ray.z;
            var detail=.5+vec2f(.7858782*ray.x,1.4647192*(.5274154*ray.z-.8496076*ray.y))/max(.001,depth);
            let porcelain=abs(i.base.b-.608)<.003;
            if porcelain {
                detail=uv;
                pixel=vec2f(887.,649.)+vec2f(p.x*475.,(.73-p.y)*500.);
            }
            let bounds=abs(detail-vec2f(.5,.482));
            let feather=(1.-smoothstep(.374,.494,bounds.x))*(1.-smoothstep(.282,.358,bounds.y));
            if (porcelain || abs(i.base.b-.569)<.003) && depth>.001 && feather>.001 && textureDimensions(stillLife,0).x>1u {
                let stepSize=clamp(pitch*1.23,.00016,.0042);
                let du=vec2f(.29,.17)*stepSize;
                let dv=vec2f(-.09,.54)*stepSize;
                let still=.25*(tex(stillLife,detail+du)+tex(stillLife,detail-du)
                     +tex(stillLife,detail+dv)+tex(stillLife,detail-dv));
                visibility=.25*(textureSampleLevel(stillLife,linearSampler,detail+du,0.).a+textureSampleLevel(stillLife,linearSampler,detail-du,0.).a
                    +textureSampleLevel(stillLife,linearSampler,detail+dv,0.).a+textureSampleLevel(stillLife,linearSampler,detail-dv,0.).a);
                photo=mix(photo,still*vec3f(.962,.997,1.046),feather);
            }
            room=fixtures(pixel,photo,level,scene.lamp.rgb)*shade*brightness+level*grazing*vec3f(.041,.032,.025);
            // RGB channels hold left, middle, right transfer. Rows encode
            // the upper and lower halves of the display respectively.
            if hasPicture {
                let sample=vec2f(i.base.x,clamp(i.base.y*.5,.001,.499));
                let high=tex(transferMap,sample);
                let low=tex(transferMap,sample+vec2f(0.,.5));
                let scale=1.702*1.702/max(.001,-scene.aperture.x*scene.aperture.y*1.67*.94);
                let incident=(mat3x3f(i.cell0,i.cell1,i.cell2)*(high*high)
                             +mat3x3f(i.cell3,i.cell4,i.cell5)*(low*low))*(scale/3.);
                let reflectance=min(vec3f(.81),.013+.018+photo*.28+photo*photo*1.88);
                room+=incident*reflectance*1.76;
                if pixel.y>529. && pixel.y<708. && abs(pixel.x-887.)<241. {
                    let glass=cutGlass(pixel);
                    let bloom=petals(pixel);
                    let crystal=max(glass.x,max(glass.y,glass.z));
                    let coaster=softOval(pixel,vec2f(894.,677.),vec2f(26.,8.));
                    let tray=softOval(pixel,vec2f(1014.,642.),vec2f(84.,23.));
                    let books=softOval(pixel,vec2f(760.,643.),vec2f(87.,38.));
                    let wax=softOval(pixel,vec2f(1049.,628.),vec2f(21.,24.));
                    let bare=1.-max(max(crystal,bloom),max(max(coaster,tray),max(books,wax)));
                    let left=(i.cell0*.39+i.cell3*.38+i.cell1*.13+i.cell4*.1)*scale;
                    let right=(i.cell2*.39+i.cell5*.38+i.cell1*.13+i.cell4*.1)*scale;
                    if max(bloom,crystal)>.001 {
                        room+=highlights(detail,pixel,photo,left,right,glass,bloom*(1.-visibility));
                    }
                    // Short pools of transmitted colour at the three contact
                    // points. A small displaced reflection falls on the stone.
                    let caustic=.064*pool(pixel,vec2f(846.,645.),vec2f(24.,4.))
                        +.15*pool(pixel,vec2f(894.,677.),vec2f(16.,3.))
                        +.128*pool(pixel,vec2f(997.,650.),vec2f(26.,4.));
                    let light=mix(left,right,clamp((pixel.x-757.)/300.,0.,1.));
                    room+=light*caustic*vec3f(1.,.79,.53)*(.17+photo.r);
                    // Warm, short secondary reflections are attenuated on
                    // the stone and partly hidden by the base of each object.
                    let mirrored=.035*pool(pixel,vec2f(845.,656.),vec2f(26.,15.))
                        +.029*pool(pixel,vec2f(895.,687.),vec2f(19.,11.))
                        +.018*pool(pixel,vec2f(996.,665.),vec2f(27.,13.));
                    room+=light*mirrored*photo.g*2.7;
                    let marble=bare*(1.-smoothstep(.91,1.03,footprint(pixel,vec2f(887.,651.),vec2f(233.,51.))));
                    if marble>.001 && viewRay.y<-.01 && abs(p.y-.731)<.003 {
                        let samplePoint=p;
                        let reflected=vec3f(viewRay.x,-viewRay.y,viewRay.z);
                        let t=(samplePoint.z+1.572)/max(.001,-reflected.z);
                        let pos=samplePoint+reflected*t-vec3f(0.,1.278,-1.572);
                        let st=.5+pos.xy*scene.aperture.xy/1.702;
                        let r=abs(st-.5);
                        let lobe=(1.-smoothstep(.33,.62,max(r.x,r.y)))*marble;
                        if lobe>.001 {
                            let dx=vec2f(.038,.017);
                            let dy=vec2f(.013,-.057);
                            let c=.25*(tex(movie,st-dx)+tex(movie,st+dx)+tex(movie,st-dy)+tex(movie,st+dy));
                            let fresnel=.045+.955*pow(1.-abs(v.y),5.);
                            let shadow=1.-.79*pool(pixel,vec2f(842.,659.),vec2f(35.,19.))
                                -.58*pool(pixel,vec2f(891.,682.),vec2f(25.,12.));
                            room+=c*c*lobe*fresnel*(.24+photo.g*.85)*max(.08,shadow);
                        }
                    }
                }
            }
            let panel=abs(uv.x-.5);
            let overhead=1.-smoothstep(.235,.324,uv.y);
            let side=smoothstep(.136,.174,panel)*(1.-smoothstep(.32,.395,panel)*(1.-overhead));
            let chroma=select(min(photo.b,photo.r)-photo.g,min(photo.g,photo.b)-photo.r,uv.x<.5);
            let luminous=side*smoothstep(.012,.105,chroma);
            let trim=(1.-smoothstep(.134,.157,panel))*visibility;
            let consoleGlow=trim*exp(-abs(uv.y-.590)*51.);
            let cove=side*exp(-abs(uv.y-.251-(panel-.15)*.54)*15.);
            let wallGlow=side*exp(-abs(panel-.208)*31.)*(1.-smoothstep(.59,.72,uv.y))*smoothstep(.16,.32,uv.y);
            let floorStrip=trim*exp(-abs(uv.y-.644)*172.);
            let reflection=trim*exp(-abs(uv.y-.66)*42.)*smoothstep(.035,.19,photo.r);
            let mask=max(luminous,consoleGlow);
            let value=max(photo.r,max(photo.g,photo.b));
            room=mix(room,vec3f(.003+.045*value*value)*energy,mask);
            let strength=mask*value*value*1.35+.051*cove+.028*wallGlow+.14*consoleGlow+.18*floorStrip+.067*reflection;
            if scene.media.w>.5 && strength>.001 {
                room+=strength*select(scene.lamp.rgb*level*.4,i.edgeLight,hasPicture);
            }
        }
        // Warm self-emission at the actual shade and stair-light surfaces.
        if abs(i.base.b-.737)<.003 {room+=photo*photo*level*vec3f(1.12,.96,.76);}
        if abs(i.base.b-.608)<.003 {room*=.58+.63*abs(dot(n,normalize(vec3f(-.42,.83,.32))));}
        // These coefficients are in world space. Fixture and exterior
        // terms are independent of the decoder and the viewer direction.
        let diffuse=photo*photo*.92+vec3f(.017);
        let sky=mix(vec3f(.034,.057,.105),vec3f(.73,.824,.974),scene.sky.x);
        room+=diffuse*sky*min(indirect.y,1.3);
        if finish==218 {
            // Light penetrates the thin blade near the margin. Keep the
            // back of the leaf darker, with a soft waxy lobe on the face.
            let face=abs(dot(n,v));
            let green=mix(photo*vec3f(.55,.93,.48),vec3f(.165,.232,.077),.48);
            let rim=pow(1.-clamp(face,0.,1.),3.);
            let glow=green*green*(.16+1.53*brightness+rim*.47);
            room=glow*scene.lamp.rgb*level+green*green*sky*indirect.y;
            room+=scene.lamp.rgb*level*rim*.006;
            photo=green;
        }
        if era==7 && ((p.x>1.43 && p.z< -2.665 && p.y>1.1) || (abs(p.x-3.05)<.001 && uv.x<.855 && uv.y>.282 && uv.y<.526)) {
            let pane=photo*vec3f(.91,.94,1.);
            let skyTint=vec3f(.287,.451,.624)*(1.-smoothstep(1.65,3.2,p.y)*.22);
            let daylight=mix(pane,skyTint+min(photo,vec3f(.35))*.33,scene.sky.x);
            room=daylight*daylight;
        }
        // Use the calibrated practicals for varnish, aged brass and glaze.
        // Woven cane has a much broader and weaker lobe than the lacquer.
        if finish==255 || finish==216 || finish==217 || cane {
            var source=vec3f(1.955,1.627,-2.048);
            var overhead=vec3f(0.,3.02,-.33);
            if era==6 {source=vec3f(-1.59,2.73,-2.23);overhead=vec3f(0.,2.81,.02);}
            if era==7 {source=vec3f(-1.28,2.265,-1.911);overhead=vec3f(2.32,1.68,-1.53);}
            if era==8 {source=vec3f(sign(p.x)*1.66,2.12,-2.25);overhead=vec3f(0.,2.98,.12);}
            if era==9 {source=vec3f(sign(p.x)*3.99,2.5,-1.99);overhead=vec3f(0.,4.21,.51);}
            if era==10 {source=vec3f(-.69,1.977,-.64);overhead=vec3f(.69,1.977,-.64);}
            var properties=vec3f(.47,.035,.046);
            if cane {properties=vec3f(.81,.012,.009);}
            if finish==216 {properties=vec3f(.35,.32,.22);}
            if finish==217 {properties=vec3f(.27,.055,.17);}
            let key=lamp(source-p,n,v,properties.x)+lamp(overhead-p,n,v,properties.x);
            let specTint=mix(vec3f(1.),vec3f(1.,.68,.32),1.-step(.5,abs(i.base.b*255.-216.)));
            room+=specTint*scene.lamp.rgb*level*min(properties.z,key.y*properties.y);
        }
        if hasPicture {
            let panel=(i.cell0+i.cell1+i.cell2+i.cell3+i.cell4+i.cell5)/6.;
            let area=clamp(1.84/max(.01,-scene.aperture.x*scene.aperture.y),.18,2.2);
            room+=diffuse*panel*min(indirect.z,1.)*area*select(1.4,.41,era==10);
            if scene.media.w>.5 {room+=diffuse*i.edgeLight*min(indirect.w,2.)*.8;}
        }
        if p.z < -1.62 && scene.media.w>.5 && scene.aperture.x>0. && abs(scene.eye.w)<.14 {
            let st=ray.xy/(-ray.z)*scene.aperture.xy+scene.aperture.zw;
            let edge=clamp(st,vec2f(0.),vec2f(1.));
            let ratio=-scene.aperture.y/scene.aperture.x;
            let distance=length((st-edge)*vec2f(ratio,1.));
            // Lambertian diffuse reflection of a finite strip just behind the bezel.
            var falloff=1./(1.+107.*distance*distance);
            if era==10 {
                let limits=abs(uv-vec2f(.5,.42));
                let plaster=(1.-smoothstep(.14,.158,limits.x))*(1.-smoothstep(.151,.178,limits.y));
                falloff*=plaster;
                room*=1.-.45*exp(-distance*49.)*plaster;
            }else if era==8 {
                falloff*=(1.-smoothstep(.106,.14,abs(uv.x-.5)))*(1.-smoothstep(.568,.597,uv.y));
            }
            if distance<.47 && distance>.0 && falloff>.0001 {
                if hasPicture {
                    let spill=i.edgeLight;
                    room+=spill*falloff*(.38+photo*.42)*(1.-smoothstep(.27,.47,distance));
                }else if scene.media.z>.5 {
                    let through=.62*falloff*(1.-smoothstep(.12,.28,distance));
                    return vec4f(sqrt(room)*(1.-through*.48),1.-through);
                }
            }
        }
        return vec4f(sqrt(room/(1.+room*.2)),1.);
    }
    if m==20 || m==26 {
        var t=uv;
        if m==26 && scene.effects.x>.5 {
            let q=t*2.-1.;t+=q*(dot(q,q)-1.)*.041;
        }
        var shade=1.;
        if m==26 && scene.effects.y>.5 {
            shade=1.-.12*(1.+cos(t.y*min(240.,.30/pitch)*6.2831853));
        }
        let hl=(uv-vec2f(.19,.086))*vec2f(2.7,10.);
        let glint=.07*level*exp(-dot(hl,hl));
        if scene.media.z>.5 {return vec4f(glint*scene.lamp.rgb,1.-shade+glint);}
        var signal=vec3f(.045,.061,.085);
        if hasPicture {signal=tex(movie,t);}
        if any(abs(t-.5)>vec2f(.5)){signal=vec3f(0.);}
        return vec4f(signal*shade+scene.lamp.rgb*glint,1.);
    }
    if m<16 {
        var q=uv;if m==14 {q.y=.134+.866*q.y;}
        a=tex(atlas,(vec2f(f32(m-12),0.)+clamp(q,vec2f(.003),vec2f(.997)))/vec2f(3.,1.));
        if m==8 || m==9 || m==12 || m==13 || m==15 {rough=.31;shine=.28;}
        if m==10 {emission=level*tint*2.7;}
    }
    if m==30 {a=tex(chassis,uv);rough=.36;}
    if m==17 || m==25 || (m==32 && a.r>a.g+.1) {
        var st=select(vec2f(p.x+p.z,p.y),p.xz,abs(n.y)>.6);
        if m==32 {st=st.yx;}
        let tile=(.003+.994*fract(st*vec2f(.65,1.26)))/vec2f(1.,3.);
        let slope=tex(timber,tile+vec2f(0.,1./3.)).xy*2.-1.;
        let tangent=select(vec3f(1.,0.,0.),vec3f(0.,0.,1.),abs(n.x)>.7);
        n=normalize(n+.56*(slope.x*tangent+slope.y*cross(n,tangent)));
        rough=tex(timber,tile+vec2f(0.,2./3.)).r;
        a*=mix(vec3f(.76),tex(timber,tile)*vec3f(2.8,3.7,4.3),.65);
        if m==25 {a*=1.-.4*smoothstep(.475,.5,abs(fract(st.y*6.)-.5));}
    }
    if m==32 {a*=.64+.36*smoothstep(.04,.57,min(p.y,3.17-p.y));}
    if m==18 || m==24 {a*=.85+.12*cos(uv.y*600.)*cos(uv.x*430.);}
    if m==19 {a=tex(painting,uv);emission=a*a*.24;}
    if m==21 {a=tex(album,uv);emission=a*a*.23;}
    if m==31 {
        let d=uv-.5;let r=length(d);if r>.5 {discard;}
        a=vec3f(.071+.017*sin(r*670.)+.15*pow(abs(dot(normalize(d),vec2f(.85,.527))),21.));
    }
    if m==22 || m==38 {rough=.29;shine=.48;a*=.94+.06*grain(floor(uv*450.));}
    if m==23 {emission=tint*level*2.;}
    if m==27 {
        let tick=step(.87,fract(uv.x*66.))*step(.32,uv.y);a=vec3f(.12,.105,.09);
        emission=(.1+.64*tick)*scene.lamp.rgb*(.12+level)+vec3f(1.,.18,.03)*step(abs(uv.x-.416),.005);
    }
    if m==33 {
        let phi=atan2(fract(uv.x*2.)-.5,1.07-uv.y);
        let arc=step(.12,uv.y)*step(uv.y,.34)*step(.84,fract(phi*17.));
        let needle=step(abs(phi-(scene.effects.w-.5)*.60-.04*step(.5,uv.x)),.013)*step(.19,uv.y);
        let mask=(1.-needle)*(1.-arc)*step(.02,fract(uv.x*2.));
        emission=scene.lamp.rgb*mask*(.041+.85*level)*(.85-.42*uv.y);
        a=vec3f(.31,.255,.166)*mask;
    }
    if m==36 {a*=.86+.19*grain(floor(p.xy*420.));a+=vec3f(.19,.052,.025)*pow(max(0.,1.-abs(dot(v,n))),3.);}
    if m==37 {emission=a*vec3f(1.,.75,.36)*(.18+3.8*level);}
    if m==39 {emission=a*(.23+level*1.9);}
    if m>=40 && m<52 {
        let tile=m-40;
        a=tex(hardware,(vec2f(f32(tile%3),f32(tile/3))+clamp(uv,vec2f(.004),vec2f(.996)))/vec2f(3.,4.));
        emission=a*a*(.18+level*.55);shine=.12;rough=.35;
    }
    let side=lamp(vec3f(-1.25,2.21,-2.03)-p,n,v,rough)+lamp(vec3f(1.25,2.21,-2.03)-p,n,v,rough)*.82;
    let key=lamp(vec3f(-.76,2.9,.56)-p,n,v,rough)*3.1;
    let l=side+key+lamp(vec3f(-1.68,1.32,1.83)-p,n,v,rough)*.75;
    var incident=vec3f(.031,.04,.065)+level*(vec3f(.17,.13,.095)+(.22+tint)*l.x*1.44);
    if !cinema {
        let pool=blob(vec2f(abs(p.x)-1.25,p.y-2.14)*vec2f(3.,2.))*smoothstep(1.76,2.49,-p.z);
        incident+=tint*level*pool*2.8;
    }else{
        let dist=abs(fract((p.z+1.98)/1.02+.5)-.5);
        let glow=blob(vec2f(dist*5.,(p.y-1.78)*1.8))*smoothstep(2.24,2.97,abs(p.x));
        incident=vec3f(.055,.048,.06)+level*vec3f(.30,.19,.15)*(.42+.8*max(0.,n.y))+tint*(.05+level)*glow*1.3;
        if hasPicture && m==36 {
            let reflected=tex(movie,vec2f(clamp(p.x*.2+.5,0.,1.),.76));
            incident+=reflected*reflected*(.26+.48*max(0.,n.y-n.z));
        }
        if era==4 && i.batch==0u && p.z<.45 && (p.z< -2.06 || p.y>2.85 || abs(p.x)>2.88) {
            let st=vec2f(.5)+vec2f(p.x,(1.54-p.y)/2.25)*(.479/max(.01,.48-p.z));
            let mask=(1.-smoothstep(.47,.507,abs(st.x-.5)))*(1.-smoothstep(.47,.5,abs(st.y-.5)))*(1.-smoothstep(.579,.6,st.y));
            let film=tex(plate,st);
            a*=1.-mask*.74;
            emission+=film*film*(.08+level*vec3f(1.56,1.46,1.35))*(.75+.45*scene.lamp.rgb)*mask;
        }
    }
    if scene.media.w>.5 && hasPicture && i.batch==0u {
        let q=select(vec2f(p.x*.56+.5,1.-(p.y-.715)*1.21),vec2f(p.x/4.4+.5,.5-(p.y-1.54)/2.2),cinema);
        let edge=clamp(q,vec2f(.04),vec2f(.96));
        let glow=tex(movie,edge);
        incident+=3.7*glow*glow*blob((q-edge)*4.)*blob(vec2f(p.z+2.,0.)*2.4);
    }
    let lit=(a*a*incident+shine*l.y*level*tint)+emission;
    return vec4f(sqrt(lit/(1.+.37*lit)),1.);
}

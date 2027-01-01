// Same metre-scale geometry and camera as the WebGL / XR path.
struct Scene {
    rasterScale:vec4f,
    project: mat4x4f, view: mat4x4f, eye: vec4f, lamp: vec4f, feet: vec4f,
    media: vec4f, effects: vec4f, visitors: array<vec4f,5>,aperture:vec4f,sky:vec4f,panelBox:vec4f,stripBox:vec4f,
    phosphor:array<vec4f,12>,solar:vec4f,luna:vec4f,westAxis:vec4f,upAxis:vec4f,northAxis:vec4f,harbor:vec4f,
    solarFlux:vec4f,lunarFlux:vec4f,incidenceMoon:vec4f,optics:vec4f,
    lunarX:vec4f,lunarY:vec4f,lunarZ:vec4f,earthShadow:vec4f,wick:vec4f,wax:vec4f,celestial:vec4f,
    fleet:array<vec4f,10>,navigation:array<vec4f,10>,
    bulbs:array<vec4f,97>, receiver:vec4f, rack:vec4f, transport:vec4f,
    sourceDiscs:array<vec4f,30>, sourcePower:array<vec4f,30>,
    pendantShare:array<vec4f,24>,
}
@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var linearSampler: sampler;
@group(0) @binding(2) var atlas: texture_2d<f32>;
@group(0) @binding(3) var painting: texture_2d<f32>;
@group(0) @binding(4) var chassis: texture_2d<f32>;
@group(0) @binding(5) var album: texture_2d<f32>;
@group(0) @binding(6) var movie: texture_2d<f32>;
@group(0) @binding(7) var plate: texture_2d<f32>;
@group(0) @binding(9) var timber: texture_2d<f32>;
@group(0) @binding(10) var hardware: texture_2d<f32>;
@group(0) @binding(11) var waterfront:texture_2d<f32>;
@group(0) @binding(12) var stillLife:texture_2d<f32>;
@group(0) @binding(13) var zones:texture_2d<f32>;
@group(0) @binding(14) var screenMap:texture_2d<f32>;
@group(0) @binding(15) var roomProbe:texture_2d<f32>;
struct Vertex {
    // Depth and color must agree even when the fragment entry points differ.
    @builtin(position) @invariant pos:vec4f,
    @location(0) p:vec4f, @location(1) n:vec4f, @location(2) uv:vec4f,
    @location(3) @interpolate(flat, either) materialBatch:vec2i, @location(4) base:vec3f,
    @location(14) ledFlux:vec4f,
    @location(5) screenFlux:vec4f,
    @location(6) edgeLight:vec3f,
    @location(13) transport:vec4f,
    @location(7) @interpolate(flat, either) cell0:vec3f,
    @location(8) @interpolate(flat, either) cell1:vec3f,
    @location(9) @interpolate(flat, either) cell2:vec3f,
    @location(10) @interpolate(flat, either) cell3:vec3f,
    @location(11) @interpolate(flat, either) cell4:vec3f,
    @location(12) @interpolate(flat, either) cell5:vec3f,
}
// The Penthouse uses an OLED. Let the fragment compiler discard the other
// room bounds, fixture layouts and tube lighting, including in probe helpers.
// The shared vertex stage and generic pipelines still read the live room.
override PENTHOUSE:bool=false;
fn hasPhosphor()->bool {return !PENTHOUSE && scene.phosphor[1].w>0.;}
fn roomEra()->f32 {return select(scene.media.x,10.,PENTHOUSE);}
fn cabinetZ()->f32 {return select(-1.59,-2.118,roomEra()==5.);}
@vertex fn vs(@location(0) point:vec3f, @location(1) n:vec3f, @location(2) uv:vec2f,
    @location(3) material:f32, @location(4) base:vec3f, @location(5) transport:vec4f,
    @location(6) distribution:vec4f, @location(7) remaining:vec4f, @location(8) pathTint:vec4f, @builtin(instance_index) instance:u32)->Vertex {
    let batch=instance&7u;
    var angle=0.; var off=vec3f(0.); var tint=base;
    if batch==1u {angle=select(scene.eye.w,0.,material==56. || material>=84.);off=vec3f(0.,.722,cabinetZ());}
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
    var p=turn*point+off;
    var normal=turn*n;
    if(material==52. && scene.media.x==10. && abs(base.b*255.-166.5)<.75){
        p.y-=scene.wax.x;
    }
    if(material==52. && scene.media.x==10. && abs(base.b*255.-167.)<.5){
        // Keep the base pinned to the wick. The tip follows the draught.
        let t:f32=uv.y;
        p+=vec3f(scene.wick.x*t*t,.018*t*(scene.wick.z-1.),scene.wick.y*t*t);
    }
    if material==54. {
        let travel=scene.feet.x*(scene.panelBox.w*.5+.012);
        p.x+=sign(point.x)*(travel*(1.-uv.x)-.002);
        normal=normalize(vec3f(n.x*2.96/(3.333-travel),0.,1.));
    }
    if(material==53. && base.r>.3 && base.r<.7){
        // Long gravity waves. Phase is shared with hull motion and normals.
        let t=max(0.,scene.harbor.x)*.006135923;
        p.y+=.0026*sin(dot(p.xz,vec2f(8.,-5.))-t*138.)+
             .0014*cos(dot(p.xz,vec2f(3.,12.))-t*160.);
    }
    // Navigation lights move with their wheelhouse, even as the
    // hull pitches. Use the water phase under the keel in world units.
    if(material>=64. && material<=83.){
        let vessel:i32=(i32(material)-64)%10;
        let pose:vec4f=scene.fleet[vessel];
        let signZ:f32=sign(pose.z);
        let t:f32=max(0.,scene.harbor.x)*.006135923;
        let x:f32=pose.x*.0076;
        let z:f32=.13+pose.y*.0076;
        let sway:f32=clamp(27./abs(pose.z),.22,1.);
        let roll:f32=.029*sin(t*105.+x)*sway;
        let pitch:f32=.013*sin(t*132.+z*.56)*sway;
        let hull:vec3f=point*.0076;
        let heave:f32=.0026*sin(8.*x-5.*z-t*138.)+.0014*cos(3.*x+12.*z-t*160.);
        p=vec3f(x,.82+heave*sway,z)+vec3f(signZ*(hull.x-roll*hull.y),
               hull.y+roll*hull.x-pitch*hull.z,signZ*(hull.z+pitch*hull.y));
        normal=vec3f(signZ*n.x,n.y,signZ*n.z);
    }
    // Exterior geometry uses one scene unit per 131.58 m. Translate
    // around the eye so a metre walked indoors is also a metre outdoors.
    if(material==53. || (material>=58. && material<=83.)){
        p+=(scene.eye.xyz-vec3f(0.,1.278,.13))*(1.-.0076);
    }
    // A finite angular footprint keeps distant point lights legible.
    // Depth testing at the fixture hides lights behind nearer roofs.
    if(material==63. || (material>=74. && material<=83.)){
        let ray:vec3f=normalize(p-scene.eye.xyz);
        let right:vec3f=normalize(cross(ray,vec3f(0.,1.,0.)));
        p+=length(p-scene.eye.xyz)*.00317*(uv.x*right+uv.y*cross(right,ray));
    }
    if material==57. {
        // Apply the two catalogue proper motions before Earth's rotation.
        // Refraction acts on altitude, leaving true azimuth unchanged.
        let equatorial:vec3f=normalize(n+(point-vec3f(31.,34.,62.))*scene.harbor.w);
        let geometric:vec3f=vec3f(dot(scene.westAxis.xyz,equatorial),dot(scene.upAxis.xyz,equatorial),dot(scene.northAxis.xyz,equatorial));
        let h:f32=max(-1.,degrees(asin(clamp(geometric.y,-1.,1.))));
        let lift:f32=max(0.,.00029464/tan(radians(h+10.3/(h+5.11))));
        let star:vec3f=normalize(geometric+lift*normalize(vec3f(0.,1.,0.)-geometric*geometric.y));
        let right=normalize(cross(star,vec3f(0.,1.,0.)));
        p=scene.eye.xyz+30.*(star+.004*(uv.x*right+uv.y*cross(right,star)));
    }
    // Reflect only the projected position. Shading still uses the actual
    // object, light sources and normals, seen from a reflected eye.
    var imaged=p;
    var projectiveScale=1.;
    if(instance>=8u){
        if(scene.media.x==10.){
            let plane=.731+.004*step(.133,p.x);
            let height=max(0.,p.y-plane);
            let above=max(.005,scene.eye.y-plane);
            imaged.y=plane-height;
            // Preserve XY and perspective interpolation. Compress only the
            // depth of the virtual objects, back to front, just above stone.
            projectiveScale=(above+height)/(above-.00083+.0023*height);
        }else{imaged.x=2.*(-7.621)-p.x;}
    }
    var clip=scene.project*scene.view*vec4f(imaged-scene.eye.xyz,projectiveScale);
    clip.z=(clip.z+clip.w)*.5;
    // Retain precision indoors. Beyond 30 units extend the depth
    // interval continuously out to the hills beyond the bridges.
    if (material==62. || material==63. || material==53. || material==59.) && clip.w>30. {
        clip.z=clip.w-.015015*(1.-(clip.w-30.)/160.);
    }
    // Celestial geometry sits behind the river, buildings and glazing.
    if material==53. && base.r<.2 {clip.z=.999999*clip.w;}
    if material==57. {clip.z=.999994*clip.w;}
    var edgeLight=vec3f(0.);
    var ledFlux=vec3f(0.);
    if material==52. && scene.media.w>.5 && scene.media.y>.5 && scene.aperture.x>0. {
        let tube=scene.media.x<=6. || (scene.media.x==7. && scene.stripBox.y<-.14);
        if !tube && scene.media.x!=9. {
            let finish=i32(base.b*255.+.5);
            let spread=scene.stripBox.z>0. && (finish==0 || (finish>=195 && finish<=200) ||
                finish==220 || finish==221 || finish==234 || finish==235);
            let bank=ledBank(p,n,spread);
            ledFlux=bank[0];
            if scene.media.x==10. && p.z< -1.38 && p.y<.67 && finish==255 {
                // Console lacquer reflects the covered strip along the shelf.
                edgeLight=diffuser(1.,.5+p.x/2.17);
            }
            else if spread {edgeLight=bank[1];}
            else {edgeLight=perimeterColor(p-select(vec3f(0.,1.211,.714),vec3f(0.,1.278,.13),scene.media.x==10.));}
        }
    }
    ledFlux=ledColor(ledFlux);
    edgeLight=ledColor(edgeLight);
    // Two neighbouring skyline bearings yield a continuous shadow as
    // the sun clears the roof. Occlusion is interpolated up the wall.
    if(material==53. && base.r>.9){
        let bearing:f32=8.+atan2(scene.solar.z,scene.solar.x)*1.27323954;
        let j:i32=i32(bearing)%8;
        let a:i32=j%4;
        let b:i32=(j+1)%4;
        var left:f32=transport[a];
        var rightEdge:f32=transport[b];
        if(j>=4){left=distribution[a];}
        if(j>=3 && j<7){rightEdge=distribution[b];}
        ledFlux=vec3f(mix(left,rightEdge,fract(bearing)),remaining.x,remaining.y*510.);
    }
    var patches:array<vec3f,6>;
    // Separate candle transport survives a black or unavailable picture,
    // a closed dimmer and LED brightness changes.
    if material==52. && scene.media.x==10. {
        let flame=remaining.w*remaining.w;
        tint.r=flame/max(.025,1.-flame);
    }
    var screenFlux=vec4f(0.);
    if (material==52. || material==54. || material==55.) && scene.media.y>.5 {
        for(var index=0;index<6;index++){
            patches[index]=radiance(vec2f(f32(index%3),f32(index/3)));
        }
        let avg=(patches[0]+patches[1]+patches[2]+patches[3]+patches[4]+patches[5])/6.;
        let adaption=1.+1.88/(1.+28.*dot(avg,vec3f(.213,.715,.072))+5.*scene.lamp.w);
        for(var index=0;index<6;index++){patches[index]*=adaption;}
        // Interpolate irradiance, never a quantized profile index or
        // nonlinear gain. The Den's direct rays follow the moving tube.
        let source=distribution.x*patches[0]+distribution.y*patches[1]+distribution.z*patches[2]
                  +distribution.w*patches[3]+remaining.x*patches[4]+remaining.y*patches[5];
        let coeff=select(transport.z,transport.w,scene.media.x==5.);
        let e=coeff*coeff;
        let strength=e/max(.02,1.-e);
        // RGB transfer includes neutral direct paths and the colour
        // absorbed at diffuse intersections on indirect paths.
        screenFlux=vec4f(source*strength*pathTint.rgb*(255./96.),remaining.z);
    }
    // Rigid TV and stereo surfaces carry their own transfer. Interpolate
    // energy, preserving the independent dimmer colour at each vertex.
    if((material>=84. || material==30. || material==29. || material==22. || (material>=12. && material<=16.)) && pathTint.w>0.){
        ledFlux=vec3f(1.,remaining.w*remaining.w/128.,0.);
        screenFlux=transport*transport*vec4f(2.,1.,.125,.03125);
    }
    // Reuse spare components of the existing 15 interpolators on Apple.
    // Interpolate energy (not palette indices or gamma-encoded RGB).
    let profile = min(u32(pathTint.w*255.+.5),96u);
    let bulb = scene.bulbs[profile];
    var share=0.;
    if(scene.media.x==5. && profile>0u){
        let id=profile-1u;
        share=scene.pendantShare[id/4u][id%4u];
    }
    let flux = bulb.rgb * bulb.rgb * bulb.a;
    return Vertex(clip,vec4f(p,flux.r),vec4f(normal,flux.g),vec4f(uv,flux.b,bulb.a),vec2i(i32(material+.5),i32(instance)),tint,vec4f(ledFlux,share),screenFlux,edgeLight,transport,
        patches[0],patches[1],patches[2],patches[3],patches[4],patches[5]);
}
fn ledColor(c:vec3f)->vec3f {
    return max(vec3f(0.),c*1.11-vec3f(.11*dot(c,vec3f(.213,.715,.072))))*scene.effects.w;
}
fn tex(t:texture_2d<f32>,q:vec2f)->vec3f {
    return textureSampleLevel(t,linearSampler,q,0.).rgb;
}
// Light receivers only see integrated emitter colours, never picture UVs.
fn zone(row:f32,u:f32)->vec3f {
    let count=select(12.,8.,row>1.5);
    return tex(zones,vec2f(clamp(u*count,.5,count-.5)/12.,(row+.5)/5.));
}
// Opal covers scatter neighbouring LED output along the extrusion.
// A normalized 1:4:6:4:1 kernel in linear light, folded into three
// bilinear taps. Clamp within this row at the end caps.
fn diffuser(row:f32,u:f32)->vec3f {
    let pitch=select(1./12.,1./8.,row>1.5);
    let centre=clamp(u,.5*pitch,1.-.5*pitch);
    let delta=1.2*pitch;
    return .375*zone(row,centre)+.3125*(zone(row,centre-delta)+zone(row,centre+delta));
}
fn rimLight(q:vec2f)->vec3f {
    let d=abs(q-.5);
    let side=smoothstep(-.08,.08,d.x-d.y);
    return mix(diffuser(step(.5,q.y),q.x),diffuser(2.+step(.5,q.x),q.y),side);
}
// The wall behind the panel is a second, broad emitter. Evaluate its
// nearest illuminated point in cabinet space. Light reflected by the
// plaster reaches the ceiling and returns in front of the LED plane,
// even though those faces cannot see the rear-facing diodes directly.
// RGB is integrated edge power. Alpha carries the matching footprint
// for browser-composited video. Never project picture UVs on the wall.
fn wallBounce(p:vec3f,n:vec3f,cs:f32,sn:f32,readable:bool,edge:vec3f)->vec4f {
    let d=p-vec3f(0.,.722,cabinetZ());
    let mount=scene.stripBox;
    let pos=vec3f(cs*d.x-sn*d.z,d.y,sn*d.x+cs*d.z)-vec3f(0.,mount.x,mount.y);
    let halfPanel=mount.zw*.5;
    let drift=abs(pos.xy)-halfPanel;
    let spill=max(drift,vec2f(0.));
    let depth=pos.z+.085;
    let range2=dot(spill,spill)+depth*depth;
    let localN=vec3f(cs*n.x-sn*n.z,n.y,sn*n.x+cs*n.z);
    let toward=vec3f(clamp(pos.xy,-halfPanel,halfPanel)-pos.xy,-depth);
    let cosine=max(0.,dot(localN,toward)*inverseSqrt(.014+range2));
    let plaster=max(0.,localN.z)/(1.+54.*depth*depth);
    let gain=(.055+.88*cosine+.93*plaster)/(1.+5.8*range2);
    if !readable {return vec4f(0.,0.,0.,gain);}
    return vec4f(edge*gain,0.);
}
fn radiance(cell:vec2f)->vec3f {
    let encoded=tex(zones,vec2f((cell.x+3.*cell.y+.5)/12.,.9));
    return encoded*encoded;
}
// Short-range diffuse visibility traced against the installed static furniture.
// The alpha of legacy RGB probes is one, which leaves the original transfer intact.
fn accessibility(p:vec3f,n:vec3f,era:i32,finish:i32)->f32 {
    var bounds:vec4f=vec4f(-3.05,3.05,-2.68,2.63);
    var floorY:f32=0.;
    var height:f32=3.2;
    if(era==5){bounds=vec4f(-7.70,7.02,-2.68,3.44);}
    if(era==7){bounds.x=-6.67;}
    if(era==8){bounds.z=-5.64;}
    if(era==9){bounds=vec4f(-4.55,4.55,-2.48,4.);height=4.55;}
    if(era==10){bounds=vec4f(-1.78,1.78,-1.8,1.25);floorY=.425;height=1.61;}
    let u:f32=(p.x-bounds.x)/(bounds.y-bounds.x);
    var y:f32=-1.;
    if(finish==57 || finish==241 || finish==172 || finish==173 || finish==181 || finish==226){
        if((era!=9 && abs(p.y-floorY)>.061) || (era==9 && abs(n.y)<.9)){return 1.;}
        y=clamp(410.*(p.z-bounds.z)/(bounds.w-bounds.z),.5,409.5);
    }else if(abs(n.z)>.99){
        var front:f32=bounds.z;
        if(era==10){front=-1.772;}
        let h:f32=clamp(205.*(1.-(p.y-floorY)/height),.5,204.5);
        if(abs(p.z-front)<.0035){y=410.+h;}
        if(abs(p.z-bounds.w)<.0035){y=615.+h;}
    }
    if(y<0. || u<0. || u>1. || textureDimensions(roomProbe,0).x!=976u){return 1.;}
    let vis:f32=textureSampleLevel(roomProbe,linearSampler,vec2f(u,y/820.),0.).a;
    return .23+.77*vis;
}

fn blob(q:vec2f)->f32 {return 1./(1.+dot(q,q));}
fn grain(x:vec2f)->f32 {
    var a=fract(x.xyx*vec3f(.1031,.103,.0973));
    a+=dot(a,a.yzx+33.33);
    return fract((a.x+a.y)*a.z);
}
fn ripples(v:vec2f)->f32 {
    let i=floor(v);
    let a=fract(v);
    let f=a*a*(3.-2.*a);
    return mix(mix(grain(i),grain(i+vec2f(1.,0.)),f.x),mix(grain(i+vec2f(0.,1.)),grain(i+1.),f.x),f.y);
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
// Glossy surfaces resolve the reflected part of the screen. Broader
// lobes approach the same six integrated sources as the diffuse bake.
fn screenEnergy(uv:vec2f)->vec3f {
    let encoded=tex(screenMap,uv);
    return encoded*encoded;
}
fn displayRay(i:Vertex,pos:vec3f,dir:vec3f,center:vec3f,size:vec2f,rough:f32)->vec3f {
    if(dir.z>=-.001 || pos.z<=center.z){return vec3f(0.);}
    var travel=(center.z-pos.z)/dir.z;
    var q=(pos.xy+dir.xy*travel-center.xy)/size;
    var radius=vec2f(.012)+rough*travel/size;
    var mask=vec2f(1.)-smoothstep(vec2f(.5)-radius,vec2f(.5)+radius,abs(q));
    var st=clamp(vec2f(q.x*3.,.5-2.*q.y),vec2f(-1.,0.),vec2f(1.));
    var left=mix(i.cell0,i.cell3,st.y);
    var mid=mix(i.cell1,i.cell4,st.y);
    var right=mix(i.cell2,i.cell5,st.y);
    var source=mid+max(0.,st.x)*(right-mid)+max(0.,-st.x)*(left-mid);
    let detailWeight=1.-smoothstep(.075,.32,max(radius.x,radius.y));
    if(detailWeight*mask.x*mask.y>.001){
        let uv=vec2f(.5+q.x,.5-q.y);
        let dx=vec2f(radius.x*.58,0.);
        let dy=vec2f(0.,radius.y*.58);
        let fine=(screenEnergy(uv)*2.+screenEnergy(uv-dx)+screenEnergy(uv+dx)
                  +screenEnergy(uv-dy)+screenEnergy(uv+dy))/6.;
        source=mix(source,fine,detailWeight);
    }
    return source*(mask.x*mask.y)/(1.+dot(radius,radius));
}
// Blurred image of a finite emitter. The angular radius includes the
// surface roughness and grows as the source approaches the receiver.
fn glint(ray:vec3f,delta:vec3f,radius:f32,roughness:f32)->f32 {
    var d=max(.000001,dot(delta,delta));
    var miss=ray-delta*inverseSqrt(d);
    var area=radius*radius/d;
    var width=roughness*roughness+area;
    var tail=width/(width+dot(miss,miss));
    return (area/width)*tail*tail;
}
// The Unreal bake stores linear, independently illuminated circuits.
// Each tile has two guard texels. Interpolate GGX levels in linear energy.
fn probeSample(st:vec2f, row:f32, band:f32)->vec3f {
    let origin=vec2f(step(.5,band)*324.,row*164.+84.*step(1.5,band));
    let coord=origin+2.+vec2f(320.,160.)*st*exp2(-band);
    let encoded=textureSampleLevel(roomProbe,linearSampler,coord/vec2f(976.,820.),0.).rgb;
    return (exp2(8.*encoded)-1.)*.0625;
}
fn probeEnergy(st:vec2f, row:f32, rough:f32)->vec3f {
    let band=clamp((rough-.12)*4.55,0.,2.);
    let lo=min(1.,floor(band));
    return mix(probeSample(st,row,lo),probeSample(st,row,lo+1.),band-lo);
}
fn probeDirection(ray:vec3f)->vec2f {
    return vec2f(.5+.159154943*atan2(ray.x,-ray.z),.5-.318309886*asin(clamp(ray.y,-1.,1.)));
}

// Blend spatially, never on a seat toggle. A given tabletop point has the
// same irradiance for every eye. The eye affects only the reflected ray.
fn rackWeight(at:vec3f)->f32 {
    let era=roomEra();
    if(era==5.){return smoothstep(.46,2.88,at.x)*smoothstep(-1.26,1.31,at.z);}
    if(era==7.){return smoothstep(.43,2.42,at.x)*smoothstep(-.78,1.3,at.z);}
    if(era==8.){return smoothstep(.43,2.42,-at.x)*smoothstep(-.78,1.3,at.z);}
    if(era==10.){return smoothstep(.035,1.34,at.x)*smoothstep(-1.7,-.61,at.z);}
    return 0.;
}
fn fieldSample(coord:vec2f)->vec3f {
    let logRGB:vec3f=textureSampleLevel(roomProbe,linearSampler,coord/vec2f(976.,820.),0.).rgb;
    return (exp2(8.*logRGB)-1.)*.0625;
}

// The views of a nearby wall move across a bottle or a screen as the
// observer moves. Trace to the room shell in metres and sample the local
// Unreal capture in the direction of that hit. Use the unprojected ray
// for points outside the shell, including the adjoining hallway.
fn localOrigin()->vec3f {
    let high:vec3f=textureLoad(roomProbe,vec2i(652,160),0).rgb;
    let low:vec3f=textureLoad(roomProbe,vec2i(653,160),0).rgb;
    return (high*256.+low)*(255./8192.)-4.;
}
fn proximity(at:vec3f,anchor:vec3f)->f32 {
    let d:vec3f=at-anchor;
    return 1.-smoothstep(.24,4.74,dot(d,d));
}
fn parallaxUV(at:vec3f,anchor:vec3f,st:vec2f)->vec2f {
    let era=roomEra();
    var lower:vec3f=vec3f(-3.,0.,-2.66);
    var upper:vec3f=vec3f(3.,3.35,2.66);
    if(era==5.){lower.x=-4.1;upper=vec3f(6.98,3.19,3.38);}
    if(era==9.){lower=vec3f(-4.34,0.,-2.4);upper=vec3f(4.34,4.49,3.92);}
    if(era==10.){lower=vec3f(-1.755,0.,-1.8);upper=vec3f(1.755,2.09,1.26);}
    let theta:f32=(st.x-.5)*6.2831853;
    let phi:f32=(.5-st.y)*3.14159265;
    let ray:vec3f=vec3f(sin(theta)*cos(phi),sin(phi),-cos(theta)*cos(phi));
    let plane:vec3f=mix(lower,upper,step(vec3f(0.),ray));
    let hit:vec3f=(plane-at)*sign(ray)/max(vec3f(.00001),abs(ray));
    let len:f32=min(hit.x,min(hit.y,hit.z));
    if(len<=.001){return st;}
    return probeDirection(normalize(at-anchor+ray*len));
}
fn reflectedField(at:vec3f,st:vec2f,row:f32,rough:f32)->vec3f {
    let anchor:vec3f=localOrigin();
    let factor:f32=proximity(at,anchor);
    var closeField:vec3f=vec3f(0.);
    if(factor>.001){
        let q:vec2f=parallaxUV(at,anchor,st);
        let top:f32=2.+row*164.;
        let mid:vec3f=fieldSample(vec2f(866.,top)+vec2f(108.,54.)*q);
        if(rough<.23){
            let sharp:vec3f=fieldSample(vec2f(654.,top)+vec2f(208.,104.)*q);
            closeField=4.*mix(sharp,mid,smoothstep(.052,.23,rough));
        }else{
            let broad:vec3f=fieldSample(vec2f(866.,top+58.)+vec2f(108.,54.)*q);
            closeField=4.*mix(mid,broad,smoothstep(.23,.49,rough));
        }
        if(factor>.999){return closeField;}
    }
    let influence:f32=rackWeight(at);
    var roomField:vec3f=probeEnergy(st,row,rough);
    if(influence>.001){
        let start:vec2f=vec2f(490.,2.+164.*row);
        let detail:vec3f=fieldSample(start+vec2f(160.,80.)*st);
        let broad:vec3f=fieldSample(start+vec2f(0.,84.)+vec2f(80.,40.)*st);
        roomField=mix(roomField,mix(detail,broad,smoothstep(.12,.43,rough)),influence);
    }
    return mix(roomField,closeField,factor);
}
// Finite area practicals have distinct directions and colours. The EXR
// pass excludes direct light shapes. Evaluate their images here once.
fn fixtureImage(at:vec3f,ray:vec3f,rough:f32)->vec3f {
    var energy:vec3f=vec3f(0.);
    if(scene.lamp.w<.001){return energy;}
    let width:f32=max(.017,rough*rough);
    for(var j:i32=0;j<30;j++){
        let bulb:vec4f=scene.sourceDiscs[j];
        if(bulb.w<=0.){break;}
        let delta:vec3f=bulb.xyz-at;
        if(dot(ray,delta)>0. && dot(delta,delta)>bulb.w*bulb.w){
            energy+=scene.sourcePower[j].rgb*glint(ray,delta,bulb.w,width);
        }
    }
    return energy;
}
// Trace the transom, sill and vertical members of the two Penthouse windows.
fn glassDay(at:vec3f,ray:vec3f)->vec3f {
    if(abs(ray.x)<.001){return vec3f(0.);}
    let q:vec3f=at+ray*((sign(ray.x)*1.755-at.x)/ray.x);
    var range:vec2f=vec2f(-1.7725,1.2225);
    if(ray.x>0.){range=vec2f(.324,1.224);}
    let gap:f32=min(min(q.y-.45,2.01-q.y),min(q.z-range.x,range.y-q.z));
    let bar:f32=abs(fract((q.z-range.x)*4./(range.y-range.x)+.5)-.5);
    let glazing:f32=smoothstep(-.038,.038,gap)*smoothstep(.004,.033,bar);
    return glazing*mix(vec3f(.08,.095,.12),vec3f(2.1,2.46,2.99),smoothstep(-.1,.23,ray.y));
}
// Integrate UE indirect colour over the receiver hemisphere. Visibility
// and changes in lamp power still come from the traced per-vertex paths.
fn fieldDiffuse(at:vec3f,dir:vec3f,row:f32)->vec3f {
    let st:vec2f=probeDirection(dir);
    let uvLight:vec2f=vec2f(410.,86.+164.*row)+vec2f(76.,38.)*st;
    let influence:f32=rackWeight(at);
    let energy:vec3f=mix(fieldSample(uvLight),fieldSample(uvLight+vec2f(164.,0.)),influence);
    let nearField:vec3f=4.*fieldSample(vec2f(654.,110.+164.*row)+vec2f(76.,38.)*st);
    return min(vec3f(2.3),mix(energy,nearField,proximity(at,localOrigin())));
}
// Volumetric veins run through the top and cut edge in object space.
fn nero(pos:vec3f)->vec3f {
    let x:vec2f=pos.xz+pos.y*vec2f(.21,.61);
    let w:f32=ripples(x*9.4)+.41*ripples(x*33.)+.113*ripples(x*112.);
    let r:f32=abs(fract(dot(x,vec2f(3.2,-6.3))+.65*w)-.5);
    let q:f32=abs(fract(dot(x,vec2f(4.7,2.6))+.73*w)-.5);
    let vein:f32=exp(-r*92.)+.52*exp(-q*147.);
    let tone:f32=.58+.38*w+.22*ripples(x*74.);
    return vec3f(.022,.015,.012)*tone+vec3f(.18,.147,.121)*vein*(.26+.74*ripples(x*18.));
}
fn shadowOnStone(x:vec2f)->f32 {
    let z:vec2f=x-vec2f(-.263,-.707);
    let cover:vec2f=abs(vec2f(dot(z,vec2f(.878,.479)),dot(z,vec2f(-.479,.878))))-vec2f(.119,.074);
    let bound:f32=length(max(cover,vec2f(0.)));
    let glass:f32=min(length(x-vec2f(.014,-.596))-.031,length(x-vec2f(-.1,-.781))-.038);
    let crystal:f32=min(length(x-vec2f(.362,-.762))-.034,length(x-vec2f(.242,-.728))-.049);
    let tray:f32=length(x-vec2f(.268,-.757))-.157;
    let dist:f32=min(min(max(0.,glass),bound),min(abs(tray),max(0.,crystal)));
    return 1.-.85*exp(-dist*125.);
}
fn localBulb(i:Vertex)->vec4f {
    let energy=vec3f(i.p.w,i.n.w,i.uv.z);
    return vec4f(sqrt(max(vec3f(0.),energy)/max(1.e-7,i.uv.w)),i.uv.w);
}

// Only the small envelope around the wick incurs volume integration.
// Use the same frame of reference for the direct and reflected eye.
fn flameRay(pos:vec3f,eyeDir:vec3f)->vec3f {
    let axis:vec2f=scene.wick.xy+vec2f(.0024,0.);
    let start:vec3f=pos-vec3f(.362,.780-scene.wax.x,-.762);
    let height:f32=max(.0001,.018*scene.wick.z);
    let stride:f32=.001/max(.51,length(eyeDir.xz));
    var light:vec3f=vec3f(0.);
    var trans:f32=1.;
    for(var k:i32=0;k<14;k++){
        let ray:vec3f=start-eyeDir*((f32(k)+.28)*stride);
        let h:f32=clamp(ray.y/height,0.,1.);
        let r:f32=length(ray.xz-axis*h*h);
        let radius:f32=.0043*pow(max(0.,sin(h*3.141593)),.61)*(1.46-1.28*h);
        let shell:f32=r/max(.00005,radius);
        let plume:f32=(1.-smoothstep(.82,1.06,shell))*smoothstep(.001,.08,h)*(1.-smoothstep(.92,1.,h));
        let soot:f32=smoothstep(.23,.51,h+.11*shell);
        let blue:vec3f=vec3f(.062,.158,.529)*smoothstep(.31,.89,shell);
        let amber:vec3f=mix(vec3f(10.4,5.83,1.42),vec3f(5.3,1.65,.107),smoothstep(.44,1.,max(h,shell)));
        let absorb:f32=1.-exp(-plume*stride*(98.+299.*soot)*(.067+.933*smoothstep(.33,.85,shell+.72*h)));
        light+=trans*absorb*mix(blue,amber,soot);
        trans*=1.-absorb;
        // Carbon interrupts the view of the luminous mantle behind it.
        let wickRadius=.00116-.00035*h;
        let charcoal=(1.-smoothstep(wickRadius*.66,wickRadius*1.18,length(ray.xz)))*(1.-smoothstep(.008,.009,ray.y));
        light+=trans*charcoal*vec3f(.43,.046,.002)*smoothstep(.004,.008,ray.y);
        trans*=1.-charcoal;
    }
    return (light+trans*vec3f(.09,.033,.012))*scene.wax.yzw*scene.wick.w;
}

// Intersect the light ray with the pressed glass and the brass diamond
// sleeve. The same spacing determines transmission on the tray and jar.
fn sleeve(d:vec3f,blur:f32)->f32 {
    let a:f32=13.*atan2(d.x,d.z);
    let grid:f32=min(abs(cos(a+d.y*386.)),abs(cos(a-d.y*386.)));
    return 1.-smoothstep(.12,.39+blur,grid);
}
fn jarTransmission(pos:vec3f,toFire:vec3f)->f32 {
    let delta:vec3f=pos-vec3f(.362,.768,-.762);
    let radial:f32=length(delta.xz);
    if(radial<.035){return 1.;}
    let pane:vec3f=delta+toFire*(1.-.035/radial);
    let over:f32=smoothstep(.021,.028,pane.y);
    let latticeShadow:f32=sleeve(pane,.21);
    let penumbra:f32=smoothstep(.037,.131,radial);
    return mix(.68*(1.-.79*mix(latticeShadow,.32,penumbra)),1.,over);
}

// Finite display apertures in the plane of the installed receiver.
// Coordinates match the glass in stereo.rs, independent of the camera.
fn dialLight(p:vec3f,n:vec3f,v:vec3f)->vec3f {
    let era=roomEra();
    let offset:vec3f=p-scene.rack.xyz;
    if(scene.rack.w<=0. || dot(offset,offset)>.81){return vec3f(0.);}
    var front:vec3f=vec3f(0.,0.,-1.);
    var aperture:vec2f=vec2f(.300,.0813);
    var tint:vec3f=vec3f(1.,.51,.137);
    if(era==6.){front.z=1.;aperture=vec2f(.094,.146);}
    if(era==7.){aperture=vec2f(.240,.0787);}
    if(era==8.){aperture=vec2f(.250,.0705);}
    if(era==10.){front=vec3f(-1.,0.,0.);aperture=vec2f(.224,.058);}
    let digital:bool=era==7. || era==10.;
    if(digital){tint=vec3f(.38,.8,.98);}
    var projection:f32=.002;
    if(era==6.){projection=.015;}
    let depth:f32=dot(offset,front)-projection;
    if(depth<=0.){return vec3f(0.);}
    let centre:vec3f=front*projection+vec3f(0.,aperture.y,0.)-offset;
    let lateral:vec3f=vec3f(front.z,0.,-front.x);
    let reflected:vec3f=reflect(-v,n);
    var power:f32=0.;
    for(var j:i32=0;j<8;j++){
        let u:f32=(f32(j)+.5)/8.;
        let delta:vec3f=centre+lateral*((u-.5)*aperture.x);
        let d2:f32=dot(delta,delta)+.00065;
        var intensity:f32=.83;
        if(digital){
            let meter:f32=mix(scene.receiver.x,scene.receiver.y,step(.5,u));
            intensity=.065+.55*smoothstep(fract(u*2.)-.16,fract(u*2.)+.14,meter);
        }
        let spec:f32=glint(reflected,delta,.017,.15);
        power+=intensity*(.00021*depth*max(0.,dot(n,delta))/(d2*d2)+spec*.46);
    }
    return tint*power*scene.transport.y*(1.-smoothstep(.36,.81,dot(offset,offset)));
}
// Cycles integrates transmission, occlusion and the cut-glass caustics for
// four independent unit illuminants. Project the actual hit point into the
// nearest baked bundle, never the pixel location on the player's screen.
// Disocclusions, the wick, the moving flame and off-axis eyes use live rays.
fn opticsLayer(at:vec2f)->vec3f {
    let encoded:vec3f=textureSampleLevel(stillLife,linearSampler,at/vec2f(1952.,2048.),0.).rgb;
    return max(vec3f(0.),exp2(12.*encoded)-1.)/128.;
}
fn tableOptics(i:Vertex,p:vec3f,view:vec3f,n:vec3f,finish:i32,live:vec3f,skyLight:vec3f,directSun:vec3f)->vec3f {
    if(finish==166 || finish==167 || finish==160 || textureDimensions(stillLife,0).x!=1952u){return live;}
    var origin:vec3f=vec3f(0.,1.224581,.5052477);
    var gaze:vec3f=vec3f(0.,.8,-.76);
    var frustum:vec4f=vec4f(.787,.308,0.,-.031);
    var chart:vec3f=vec3f(0.,0.,306.);
    if(scene.eye.x>.31) {
        origin=vec3f(.5715255,1.0112702,-.5654154);
        gaze=vec3f(0.,.772,-.765);
        frustum=vec4f(.902,.902,.07,-.132);
        chart=vec3f(976.,0.,512.);
    }
    let f:vec3f=normalize(gaze-origin);
    let r:vec3f=normalize(cross(f,vec3f(0.,1.,0.)));
    let u:vec3f=cross(r,f);
    let ray:vec3f=p-origin;
    let z:f32=dot(ray,f);
    let uvRay:vec2f=vec2f(.5)+vec2f(1.,-1.)*((vec2f(dot(ray,r),dot(ray,u))/max(.01,z)-frustum.zw)/frustum.xy);
    let edge:f32=min(min(uvRay.x,uvRay.y),min(1.-uvRay.x,1.-uvRay.y));
    if(z<=.0 || edge<=.002){return live;}
    let at:vec2f=chart.xy+uvRay*vec2f(976.,chart.z);
    let dist:f32=textureLoad(stillLife,vec2i(floor(at)),0).a*(255./143.);
    let same:f32=1.-smoothstep(.005,.014,abs(z-dist));
    let alignment:f32=smoothstep(.912,.991,dot(-normalize(ray),view));
    let weight:f32=same*alignment*smoothstep(.002,.051,edge);
    if(weight<.002){return live;}
    let stepY:vec2f=vec2f(0.,chart.z);
    let practical:vec4f=localBulb(i);
    let bulb:vec3f=practical.xyz*practical.w;
    let lighting:vec3f=opticsLayer(at)*bulb*1.23;
    let apertureLight:vec3f=opticsLayer(at+stepY)*(.74*skyLight+.57*directSun);
    // The source is the current scene-linear display. Retain per-fragment
    // direction and analytic highlights instead of painting a still reflection.
    let center:vec3f=scene.panelBox.xyz+vec3f(0.,.722,cabinetZ());
    let size:vec2f=vec2f(scene.panelBox.w,-scene.panelBox.w*scene.aperture.x/min(-.001,scene.aperture.y));
    let broad:vec3f=displayRay(i,p,normalize(center-p),center,size,.36);
    let spec:vec3f=displayRay(i,p,reflect(-view,n),center,size,.064);
    let gloss:f32=1.-step(.5,abs(f32(finish)-159.));
    // The bevel in the baked TV response bends the reflected ray into
    // the side of the slab. Use the flat face's Fresnel response on the
    // exposed rim. Retain contact shadows, veining and object reflections.
    var unitTV=opticsLayer(at+2.*stepY);
    if(finish==159 && n.y>.99){
        let radial=length((p.xz-vec2f(0.,-.765))/vec2f(.496,.2735));
        let exposed=smoothstep(.81,.91,radial)*smoothstep(.276,.332,abs(p.x))*smoothstep(.161,.186,length(p.xz-vec2f(.268,-.757)));
        let incidence=clamp(-normalize(ray).y,0.,1.);
        let planar=4.*(.049+.951*pow(1.-incidence,5.));
        unitTV=mix(unitTV,vec3f(planar),exposed);
    }
    let display:vec3f=unitTV*mix(broad,spec,.44*gloss)*scene.effects.w*.93;
    let fire:vec3f=opticsLayer(at+3.*stepY)*scene.wick.w*scene.wax.yzw;
    var traced:vec3f=lighting+apertureLight+display+fire;
    var contribution:f32=.79;
    if(finish>=151 && finish<=154){contribution=.86;}
    if(finish==155 || finish==156 || finish==157){
        traced+=.56*fire+.28*lighting;
        contribution=.90;
    }
    if(finish==159 || finish==168){contribution=.86;}
    if(finish==165){
        // Let a moving warm pool shine through the sides between the wires.
        let rel:vec3f=p-vec3f(.362,.768,-.762);
        let hot:f32=1.-smoothstep(.012,.041,abs(rel.y-.011));
        let open:f32=1.-sleeve(rel,.038);
        let vessel:f32=smoothstep(.03,.034,length(rel.xz));
        traced+=vec3f(.64,.25,.044)*hot*open*vessel*scene.wick.w*scene.wax.yzw;
        // Wax scatters the flame. Keep its surface dimmer than the core.
        traced*=mix(.108,1.,vessel);
        contribution=.88;
    }
    return mix(live,traced,weight*contribution);
}

fn stillTable(i:Vertex,pos:vec3f,eyeDir:vec3f,normal:vec3f,st:vec2f,finish:i32,outside:vec3f,sunlit:vec3f,widthPx:f32)->vec3f {
    var center=scene.panelBox.xyz+vec3f(0.,.722,cabinetZ());
    var size=vec2f(scene.panelBox.w,-scene.panelBox.w*scene.aperture.x/min(-.001,scene.aperture.y));
    var toFire=vec3f(.3626,.789,-.762)+vec3f(scene.wick.x*.25,.009*(scene.wick.z-1.)-scene.wax.x,scene.wick.y*.25)-pos;
    var fire=vec3f(1.,.394,.092)*scene.wick.w*scene.wax.yzw;
    let practical=localBulb(i);
    var lampLight=practical.rgb*practical.w;
    var coeff=i.transport*i.transport;
    var energy=coeff/max(vec4f(.02),1.-coeff);
    var windowLight=outside*min(1.7,energy.y)+sunlit*2.1;
    var back=displayRay(i,pos,normalize(center-pos),center,size,.32)*scene.effects.w;
    var picture=i.screenFlux.rgb*scene.effects.w*(9.3-4.6*i.screenFlux.a)*min(1.2,size.x*size.y/1.57);
    var candle=fire*jarTransmission(pos,toFire)*min(4.,i.base.r);
    var fill=vec3f(.002)+lampLight*(.17+1.32*min(2.,energy.x))+windowLight+picture+candle;
    let normalLight:vec3f=fieldDiffuse(pos,normal,0.);
    fill*=vec3f(.74)+.96*normalLight;
    var mirror=reflect(-eyeDir,normal);
    var grazing=pow(1.-clamp(abs(dot(eyeDir,normal)),0.,1.),5.);
    var reflection=displayRay(i,pos,mirror,center,size,.067)*scene.effects.w;
    if(finish==167){return flameRay(pos,eyeDir);}

    if(finish>=151 && finish<=153){
        var root:vec3f=vec3f(.84,.21,.064);
        var edge:vec3f=vec3f(1.,.665,.42);
        if(finish==152){root=vec3f(.958,.49,.218);edge=vec3f(1.,.876,.706);}
        if(finish==153){root=vec3f(.81,.256,.272);edge=vec3f(.991,.583,.572);}
        let veil:f32=smoothstep(.25,.97,st.y);
        let petal:vec3f=mix(root,edge,veil)*st.x;
        let rim:f32=pow(1.-clamp(abs(dot(normal,eyeDir)),0.,1.),3.);
        let fibre:f32=ripples(pos.xy*vec2f(390.,53.)+pos.z*252.);
        let silk:f32=.9+.12*fibre+.09*ripples(pos.xz*814.);
        let lambert:f32=.59+.36*max(0.,normal.y)+.23*abs(normal.x);
        let scatter:vec3f=petal*(fill*(1.45*lambert)+.43*back);
        // Thin outer petals transmit more of the light behind them.
        let through:vec3f=.54*outside*fieldDiffuse(pos,-normal,1.)+.35*lampLight*fieldDiffuse(pos,-normal,0.);
        let tissue:f32=veil*(.76+.24*fibre)+.31*rim;
        let transmission:vec3f=petal*(through+windowLight*.32+picture*.23+.14*fill);
        return silk*(scatter*(.52+.84*veil)+transmission*tissue)+rim*fill*.083;
    }
    if(finish==154){
        let stem:f32=smoothstep(.74,.81,pos.y);
        return mix(vec3f(.057,.094,.009),vec3f(.022,.059,.005),stem)*fill+
            vec3f(.017,.044,.007)*windowLight*(1.-abs(dot(normal,eyeDir)));
    }
    if(finish==166){return vec3f(.021,.007,.002);}
    if(finish==159 || finish==160 || finish==168){
        var stone:vec3f=nero(pos);
        var fresnel:vec3f=vec3f(.049+.951*grazing);
        if(finish==160){stone=vec3f(.024,.014,.011);fresnel*=.21;}
        if(finish==168){
            let spun:f32=1.+.051*cos(length(pos.xz-vec2f(.268,-.757))*4500.);
            stone=vec3f(.061,.026,.009)*spun;
            fresnel=mix(vec3f(.31,.152,.047),vec3f(1.),grazing);
        }
        let cosine:f32=max(.0,dot(normal,normalize(toFire)));
        let warmth:vec3f=fire*jarTransmission(pos,toFire)*(.0042*cosine/(.0015+dot(toFire,toFire)));
        let reflectionUV:vec2f=probeDirection(mirror);
        let env:vec3f=reflectedField(pos,reflectionUV,0.,.17)*lampLight*.69+
            reflectedField(pos,reflectionUV,1.,.17)*outside*.82+
            fixtureImage(pos,mirror,.17)*min(1.,energy.x*3.)+.34*glassDay(pos,mirror)*outside;
        let contact:f32=shadowOnStone(pos.xz);
        let flick:f32=glint(mirror,toFire,.009,.083);
        return contact*(stone*(fill+warmth)+fresnel*(.84*reflection+env+fire*(2.12*flick)));
    }
    if(finish>=161 && finish<=164){
        var paper=vec3f(.112,.077,.055);
        if(finish==162){paper=vec3f(.067,.038,.027);}
        if(finish==164){paper=vec3f(.64,.43,.304);}
        return paper*fill*(.88+.21*ripples(pos.xz*558.))+reflection*(.009+.022*grazing);
    }
    if(finish==165){
        let d:vec3f=pos-vec3f(.362,.768,-.762);
        let r:f32=length(d.xz);
        let side:f32=smoothstep(.027,.032,r);
        let bevel:f32=1.-smoothstep(.00045,.00155,abs(pos.y-.793));
        let grid:f32=sleeve(d,min(.46,widthPx*49.));
        let lattice:f32=max(grid,bevel);
        let hot:f32=1./(.00025+dot(toFire,toFire));
        let radial:vec3f=vec3f(d.x,0.,d.z)/max(.001,r);
        let facing:f32=clamp(dot(eyeDir,radial),0.,1.);
        let through:f32=pow(facing,4.)*smoothstep(-.030,.013,d.y);
        let chrome:vec3f=normalize(radial+vec3f(.0,.45+.31*bevel,.0));
        let shine:f32=side*glint(reflect(-eyeDir,chrome),toFire,.0038,.052);

        // Light scatters through the wax pool. The brass lattice and the
        // clear gaps respond separately, with a hot inner lip at the wick.
        let flux:f32=hot*(.00048+.0101*through);
        let wall:vec3f=fire*flux*(1.-.932*lattice);
        let rimRay:vec3f=reflect(-eyeDir,normalize(radial+vec3f(0.,.14+.86*bevel,0.)));
        let gleam:vec3f=fixtureImage(pos,rimRay,.24)+outside*glassDay(pos,rimRay);
        let metal:vec3f=vec3f(.49,.243,.061)*lattice*(.13*fill+.15*lampLight+.054*outside+.084*flux*fire+.25*gleam);
        let pool:f32=smoothstep(.004,.024,r);
        let bath:f32=exp(-.5*r*r/.00013);
        let glow:vec3f=mix(vec3f(1.,.874,.566),vec3f(.66,.332,.108),pool);
        let waxLight:vec3f=glow*(fire*(.043+.00029*hot+.27*bath)+.092*fill);
        let rim:vec3f=fire*(4.1*shine+.46*bevel*(.09+facing));
        return mix(waxLight,wall+metal,side)+rim+reflection*(.046+.39*grazing);

    }
    // The live reflection uses the instantaneous view and the facet normals.
    // For newly revealed glass, follow the eye ray through both interfaces.
    var origin=vec3f(.242,.8045,-.728);
    var radius=.052;
    var halfH=.0695;
    var liquid=.794;
    var water=finish==156 || finish==169;
    if(water){origin=vec3f(-.1,.764,-.781);radius=.044;halfH=.033;liquid=.769;}
    if(finish==157 || finish==158){origin=vec3f(.014,.762,-.596);radius=.034;halfH=.031;liquid=.759;}
    var offset=pos-origin;
    var height=offset.y/halfH;
    var azimuth=atan2(offset.z+.00001,offset.x);
    var around=azimuth*12.;
    var rise=(pos.y-.742)*202.;
    var fine=1.-smoothstep(.002,.007,widthPx);
    var fresnel=.0426+.9574*grazing;
    var pattern=0.;
    if(finish==155){pattern=smoothstep(-.86,-.74,height)*(1.-smoothstep(.04,.10,height));}
    if(water){pattern=1.-smoothstep(-.42,-.21,height);}
    var facetDir=vec3f(-sin(azimuth),0.,cos(azimuth));

    // Two opposing wheels cut a lattice into the crystal. Differentiate
    // the V grooves in cylindrical coordinates, including the facet faces
    // between the cuts. Both the exit path and the reflected ray use them.
    let groove:vec2f=fract(vec2f(around+rise,around-rise)*.318309886)-.5;
    let chisel:vec2f=sign(groove)*(.055+.38*(1.-smoothstep(vec2f(.018),vec2f(.142),abs(groove))));
    let radialSlope:vec3f=facetDir*(chisel.x+chisel.y)+vec3f(0.,.87*(chisel.x-chisel.y),0.);
    let etched:f32=pattern*fine*(1.-smoothstep(.52,.94,abs(normal.y)));
    var bevel:vec3f=normalize(normal+etched*radialSlope);
    if(dot(eyeDir,bevel)<0.){bevel=-bevel;}
    let cosView:f32=clamp(dot(eyeDir,bevel),0.,1.);
    fresnel=.0426+.9574*pow(1.-cosView,5.);
    var specRay=reflect(-eyeDir,bevel);
    var tv=displayRay(i,pos,specRay,center,size,.047)*scene.effects.w;
    // Trace the curved entrance, a 3 mm wall, the liquid chord and
    // the far interface. The two fill heights use separate absorption.
    var inGlass=refract(-eyeDir,bevel,1./1.52);
    var start=pos+.003*inGlass;
    var filled=1.-smoothstep(liquid-.002,liquid+.002,start.y);
    var index=mix(1.,1.36,filled);
    if(water){index=mix(1.,1.333,filled);}
    var ray=refract(inGlass,bevel,1.52/index);
    var slope=max(.00001,dot(ray.xz,ray.xz));
    var b=dot(start.xz-origin.xz,ray.xz);
    var c=dot(start.xz-origin.xz,start.xz-origin.xz)-(radius-.003)*(radius-.003);
    var side=max(0.,(-b+sqrt(max(0.,b*b-slope*c)))/slope);
    var cap=(halfH-sign(ray.y)*(start.y-origin.y))/max(.00001,abs(ray.y));
    var path=clamp(min(side,cap),0.,radius*2.3);
    var farPoint=start+ray*path;
    var inward=vec3f(0.,-sign(ray.y),0.);
    if(side<cap){inward=normalize(vec3f(origin.x-farPoint.x,.00001,origin.z-farPoint.z));}
    // Resolve both faces of the far wall. Never illuminate through
    // a ray lost to total internal reflection at either interface.
    let returnGlass:vec3f=refract(ray,inward,index/1.52);
    let exitRay:vec3f=refract(returnGlass,inward,1.52);
    let interfaceRatio:f32=(1.52-index)/(1.52+index);
    let internalF:f32=interfaceRatio*interfaceRatio;
    let innerPass:f32=(1.-internalF)*(1.-pow(1.-clamp(abs(dot(inGlass,bevel)),0.,1.),5.));
    let farPass:f32=(1.-internalF)*(1.-pow(1.-clamp(abs(dot(ray,inward)),0.,1.),5.));
    let escape:f32=.9574*(1.-pow(1.-clamp(abs(dot(exitRay,inward)),0.,1.),5.));
    let valid:f32=step(.5,dot(exitRay,exitRay))*step(.5,dot(ray,ray));
    var slopeY=max(.00001,abs(start.y-farPoint.y));
    var column=path*clamp((liquid-min(start.y,farPoint.y))/slopeY,0.,1.);
    var extinction=vec3f(5.2,27.,67.);
    if(water){extinction=vec3f(.37,.185,.115);}
    var absorption=exp(-column*extinction);
    var through=(1.-fresnel)*innerPass*farPass*escape*valid;
    var refracted=displayRay(i,farPoint,exitRay,center,size,.082)*scene.effects.w;
    var transmitted=absorption*through*(refracted*.34+.062*back+.038*lampLight+.19*candle);
    var line=1.-smoothstep(.00045,.0025+widthPx*.55,abs(pos.y-liquid));
    var facets=pattern*fine*(1.-smoothstep(.036,.185+widthPx*48.,min(abs(cos(around+rise)),abs(cos(around-rise)))));
    let lip:f32=1.-smoothstep(.0006,.002+widthPx*.5,abs(abs(offset.y)-halfH));
    var glimmer=glint(specRay,toFire,.0046,.037);
    var flash=fire*jarTransmission(pos,toFire)*glimmer*27.+tv*(.055+.37*grazing);
    // Resolve the receiver at the end of the transmitted ray. Looking
    // down through a tumbler shows the tray or marble beneath the liquid.
    let hit:vec3f=farPoint+exitRay*max(0.,farPoint.y-.731)/max(.0001,-exitRay.y);
    let stoneHit:f32=step(.0001,-exitRay.y)*step(length((hit.xz-vec2f(0.,-.765))/vec2f(.495,.273)),1.);
    let brass:f32=1.-smoothstep(.152,.158,length(hit.xz-vec2f(.268,-.757)));
    let substrate:vec3f=mix(nero(hit),vec3f(.164,.075,.022),brass);
    let direction:vec2f=probeDirection(exitRay+vec3f(.0,.00001,.0));
    let skyExit:vec3f=reflectedField(pos,direction,0.,.04)*lampLight+
        reflectedField(pos,direction,1.,.035)*outside;
    let lightExit:vec3f=mix(skyExit,substrate*(.77*fill+.34*outside),stoneHit);
    let sparkle:vec3f=fire*(4.2*glint(exitRay,toFire+pos-farPoint,.005,.045)+1.8*glint(ray,toFire,.005,.043));
    let cutDir:vec2f=probeDirection(specRay);
    let cutLight:vec3f=reflectedField(pos,cutDir,0.,.036)*lampLight+
        reflectedField(pos,cutDir,1.,.032)*outside;
    // The bevels collect the flame over a wider angle than the polished body.
    // Evaluate the incident hemisphere of each cut, including the jar shadow.
    let cutFacing:f32=max(0.,dot(bevel,normalize(toFire)));
    let rimPower:f32=.021*jarTransmission(pos,toFire)/(.002+dot(toFire,toFire));
    let facetPower:f32=rimPower*(.03+.79*cutFacing+.9*glint(specRay,toFire,.018,.21));

    let direct:vec3f=fixtureImage(pos,specRay,.095)*min(1.,energy.x*4.);
    let windows:vec3f=glassDay(pos,specRay)*outside;
    let bounceDir:vec3f=reflect(ray,inward);
    let returnUV:vec2f=probeDirection(bounceDir);
    let bounceLight:vec3f=reflectedField(pos,returnUV,0.,.11)*lampLight+
        (reflectedField(pos,returnUV,1.,.095)+glassDay(farPoint,bounceDir))*outside;
    let totalReflection:f32=(1.-valid)*step(.5,dot(ray,ray));
    let bounced:vec3f=bounceLight*absorption*absorption*(.027+.14*totalReflection);
    let farWindow:vec3f=glassDay(farPoint,exitRay)*outside;
    let caustic:vec3f=fire*jarTransmission(pos,toFire)*glint(specRay,toFire,.009,.095)*32.;
    let edgeLight:vec3f=(.17*facets+.32*lip+.15*line)*((.03+facetPower)*fire+.27*back+.26*lampLight+cutLight+.66*windows);
    let foot:f32=smoothstep(-1.,-.71,height);
    let under:f32=smoothstep(.731,.756,pos.y);
    let edgeCaustic:vec3f=fire*(.013+.14*rimPower)*jarTransmission(pos,toFire)*lip;
    var spirit:vec3f=vec3f(0.);
    if(!water){
        let amber:vec3f=vec3f(.286,.041,.003);
        spirit=amber*filled*(.18+.81*foot)*(.51*fill+.44*back+.26*fire*rimPower);
    }
    let rays:vec3f=through*absorption*((.26+.58*under)*lightExit+sparkle+.31*farWindow*(1.-stoneHit)*foot);
    return edgeLight+edgeCaustic+spirit+transmitted+flash+rays+bounced*(.31+.69*under)+
        (direct+windows+cutLight+caustic)*fresnel;

}
// Individually sampled perimeter LEDs. Integrate in cabinet coordinates,
// with emitter cosine, receiver cosine, finite die size and inverse square
// falloff. This runs on the room vertices only. The transport bake supplies
// visibility and indirect light. Separate strip UVs drive the wall inlays.
fn ledBank(p:vec3f,n:vec3f,spread:bool)->mat2x3f {
    let panel=scene.panelBox;
    let mount=scene.stripBox;
    let calibrated=mount.z==0.;
    let size=select(mount.zw,vec2f(panel.w,-panel.w*scene.aperture.x/scene.aperture.y)*.957,calibrated);
    let pos=p-vec3f(0.,.722,cabinetZ());
    let c=cos(scene.eye.w);let s=sin(scene.eye.w);
    let local=mat3x3f(vec3f(c,0.,s),vec3f(0.,1.,0.),vec3f(-s,0.,c));
    let center=select(vec3f(0.,mount.x,mount.y),panel.xyz-vec3f(0.,0.,.055),calibrated);
    let d=local*pos-center;
    if d.z>=0. && !spread {return mat2x3f(vec3f(0.),vec3f(0.));}
    var indirect=vec4f(0.);
    let normal=local*n;
    var incident=vec3f(0.);
    for(var j=0;j<40;j++){
        let u=(f32(j%12)+.5)/12.;
        let v=(f32(j%8)+.5)/8.;
        let edge=select(vec2f(u,f32(j/12)),vec2f(f32((j-24)/8),v),j>=24);
        let width=select(size.x/12.,size.y/8.,j>=24)/select(1.,.957,calibrated);
        let l=(edge-.5)*size*vec2f(1.,-1.);
        let delta=vec3f(l,0.)-d;
        let r2=dot(delta,delta)+.32*width*width;
        let row=select(f32(j/12),2.+floor(f32(j-24)/8.),j>=24);
        let power=zone(row,select(u,v,j>=24));
        // Resolve individual dies close to the wall. Farther away the
        // opal extrusion is subpixel and the integral collapses to one tap.
        var count:i32=1;
        if(r2<9.*width*width){count=6;}
        var pitch:vec3f=vec3f(width,0.,0.);
        if(j>=24){pitch=vec3f(0.,width,0.);}
        let stepWidth:f32=width/f32(count);
        for(var k:i32=0;k<count;k++){
            let ray:vec3f=delta+pitch*((f32(k)+.5)/f32(count)-.5);
            let range2:f32=dot(ray,ray)+.32*stepWidth*stepWidth;
            let weight:f32=stepWidth*max(0.,dot(normal,ray))*ray.z/(range2*range2);
            incident+=power*max(0.,weight);
        }
        // Integrate overlapping footprints of the reflected strip in
        // linear light. The footprint widens naturally with distance.
        let footprint=r2+.028;
        indirect+=vec4f(power,1.)*(width/(footprint*footprint));
    }
    return mat2x3f(incident*.148,indirect.rgb/max(.00001,indirect.a));
}
fn perimeterColor(ray:vec3f)->vec3f {
    let d=ray.xy*scene.aperture.xy+(scene.aperture.zw-.5)*max(0.,-ray.z);
    let radius=max(.00001,max(abs(d.x),abs(d.y)));
    let edge=0.5+0.5*d/radius;
    return rimLight(edge);
}
// Transmission from the phosphor through the pressed faceplate. Use
// the refracted path length in glass (n=1.52) for absorption and the
// external angle for the reciprocal Fresnel term, for eye and room rays.
fn glassThrough(cosine:f32)->f32 {
    let c=clamp(cosine,0.,1.);
    let r=1.-c;
    let glassCos=sqrt(1.-.4328255*(1.-c*c));
    return (.9574-.9574*r*r*r*r*r)*exp(-.048/glassCos);
}
fn coveColor(p:vec3f)->vec3f {
    // One arc length follows each short front return to its side.
    // Crossfade to the bottom edge samples as it turns behind the sofa.
    let front=.16*clamp((abs(p.x)-1.144)/.569,0.,1.);
    let run=.84*clamp((p.z+1.627)/2.87,0.,1.);
    let rear=smoothstep(-.145,.145,(p.z-1.243)-(abs(p.x)-1.713));
    let side=diffuser(2.+step(0.,p.x),front+run);
    return mix(side,diffuser(1.,.5+p.x/3.426),rear);
}
fn coveDistance(p:vec3f)->f32 {
    let front=length(vec2f(max(0.,1.144-abs(p.x)),p.z+1.627));
    let side=length(vec2f(abs(p.x)-1.713,max(0.,-1.627-p.z)));
    return length(vec2f(min(front,min(side,abs(p.z-1.243))),p.y-2.027));
}
fn cityMap(q:vec2f)->vec3f{return tex(waterfront,q);}
fn facadeMap(q:vec2f,lod:f32)->vec3f{
    // Three offline area-filtered scales keep fine windows stable as
    // their footprint changes without generating mipmaps during playback.
    let middle=cityMap(vec2f((2.+q.x)/3.,.5*q.y));
    if(lod<1.){return mix(cityMap(vec2f(q.x*2./3.,q.y)),middle,lod);}
    return mix(middle,cityMap(vec2f((4.+q.x)/6.,.5+.25*q.y)),lod-1.);
}
// Trace a finite disc back through the actual two banks of glazing.
// The penumbra widens with the distance from the frame.
fn apertureLight(p:vec3f,n:vec3f,ray:vec3f,radius:f32)->f32 {
    if(abs(ray.x)<.018){return 0.;}
    let bank:f32=sign(ray.x);
    let span:f32=(1.755*bank-p.x)/ray.x;
    if(span<=0.){return 0.;}
    let hit:vec3f=p+ray*span;
    let east:f32=step(.0,bank);
    let left:f32=mix(-1.786,.312,east);
    let pitchZ:f32=mix(.6044,.462,east);
    let gap:f32=min(min(hit.z-left,1.236-hit.z),min(hit.y-.449,2.011-hit.y));
    let frame:f32=abs(fract((hit.z-left)/pitchZ+.5)-.5)*pitchZ;
    let blur:f32=.002+radius*span;
    let beam:f32=smoothstep(-blur,blur,gap)*smoothstep(.014-blur,.014+blur,frame);
    let pane:f32=.92*(1.-pow(1.-abs(ray.x),5.));
    return pane*beam*max(0.,dot(n,ray));
}

// Unpolarized dielectric Fresnel reflectance at the air/water interface.
fn waterF(cosine:f32)->f32 {
    let c:f32=clamp(cosine,0.,1.);
    let eta:f32=1.333;
    let ct:f32=sqrt(1.-(1.-c*c)/(eta*eta));
    let rs:f32=(c-eta*ct)/(c+eta*ct);
    let rp:f32=(eta*c-ct)/(eta*c+ct);
    return .5*(rs*rs+rp*rp);
}
// The resolved swell and wakes tilt the local mean normal. Integrate
// the remaining wind ripples with a Gaussian slope distribution.
fn glintPath(eyeRay:vec3f,source:vec4f,slope:vec3f)->f32 {
    if(source.y< -source.w){return 0.;}
    let h:vec3f=eyeRay+source.xyz;
    let c:f32=max(.04,dot(slope,h)*inverseSqrt(max(1e-9,dot(h,h))));
    let c2:f32=c*c;
    let variance:f32=.003+.00512*1.1+source.w*source.w*.25;
    return exp((c2-1.)/(variance*c2))/(c2*c2);
}

// The reflected cone arrives from below, through the same apertures.
// Bound the specular footprint to the visible harbour grid at sea level.
// Integrate the wave slopes here so a still room does not shimmer.
fn throughGlass(p:vec3f,n:vec3f,source:vec4f,power:vec4f,waterOpen:f32)->vec3f {
    if(source.y< -.01 || power.g<=.00001){return vec3f(0.);}
    let direct:f32=power.w*apertureLight(p,n,source.xyz,source.w);
    let fromBay:vec3f=source.xyz*vec3f(1.,-1.,1.);
    let rangeX:f32=.458*abs(source.x)/max(.001,source.y);
    let bay:f32=smoothstep(1.54,2.1,rangeX)*(1.-smoothstep(22.,31.,rangeX));
    let fresnel:f32=waterF(source.y);
    let bounce:f32=waterOpen*bay*fresnel*apertureLight(p,n,fromBay,.047);
    return power.rgb*(direct+.39*bounce);
}

// Inverse vertical compression of the disc by differential refraction.
fn discOffset(ray:vec3f,axis:vec3f,flatten:f32)->vec3f {
    let top:vec3f=vec3f(0.,1.,0.)-axis*axis.y;
    let q:vec3f=ray-axis;
    return q+top*((flatten-1.)*q.y/max(.000001,dot(top,top)));
}

// LROC relative reflectance and LOLA relief in the Moon's rotating
// mean Earth frame. Only fragments inside the apparent disc visit here.
fn lunarGrid(uv:vec2f,w:f32)->vec2f {
    let size:vec2f=vec2f(w,.5*w);
    let pixel:vec2f=clamp(uv*size,vec2f(.5),size-.5);
    return cityMap((vec2f(1284.,388.-w)+pixel)/vec2f(1536.,512.)).rg*255.;
}
fn lunarSurface(offset:vec3f,pixelAngle:f32)->vec3f {
    // Exact nearest intersection in lunar radii. Subtracting two
    // squared astronomical distances would lose the entire limb in f32.
    let axis:vec3f=scene.luna.xyz;
    let sight:vec3f=normalize(axis+offset);
    let tangent:vec3f=(sight*dot(sight,axis)-axis)/sin(scene.luna.w);
    let sphere:vec3f=normalize(tangent-sight*sqrt(max(0.,1.-dot(tangent,tangent))));
    let q:vec3f=vec3f(dot(sphere,scene.lunarX.xyz),dot(sphere,scene.lunarY.xyz),dot(sphere,scene.lunarZ.xyz));
    let uv:vec2f=vec2f(.5+atan2(q.y,q.x)*.15915494,.5-asin(clamp(q.z,-1.,1.))*.31830989);
    let w:f32=exp2(clamp(floor(.5+log2(6.2831853*scene.luna.w/pixelAngle)),4.,7.));
    let grid:vec2f=lunarGrid(uv,w);
    let impact:vec3f=tangent/(1.+(grid.g-128.)*(.08/1737.4));
    let surface:vec3f=normalize(impact-sight*sqrt(max(0.,1.-dot(impact,impact))));
    let dx:vec2f=vec2f(1./w,0.);
    let dy:vec2f=vec2f(0.,2./w);
    let dh:vec2f=vec2f(lunarGrid(uv+dx,w).g-lunarGrid(uv-dx,w).g,
                        lunarGrid(uv-dy,w).g-lunarGrid(uv+dy,w).g)*(.08*w/(12.56637*1737.4));
    let latCos:f32=max(.12,length(q.xy));
    let east:vec3f=(q.x*scene.lunarY.xyz-q.y*scene.lunarX.xyz)/latCos;
    let north:vec3f=(scene.lunarZ.xyz-q.z*sphere)/latCos;
    let face:vec3f=normalize(surface-east*(dh.x/latCos)-north*dh.y);
    let sunDir:vec3f=scene.incidenceMoon.xyz;
    let lit:f32=max(0.,dot(face,sunDir));
    let seen:f32=max(0.,dot(face,-sight));
    let ls:f32=2.*lit/max(.001,lit+seen);
    var shade:vec3f=vec3f(1.,.964,.884);
    let pen:f32=scene.earthShadow.w;
    if(pen>0.){
        let miss:f32=length(surface-sunDir*dot(surface,sunDir)-scene.earthShadow.xyz);
        let uncovered:f32=smoothstep(3.671-pen,3.671+pen,miss);
        // Only sunlight transmitted through the atmospheric limb can
        // reach the central shadow. Approximate its red-biased spectrum.
        shade*=mix(exp(-vec3f(.086,.155,.305)*76.),vec3f(1.),uncovered);
    }
    // Both incident paths are reflected. The near-aligned Earth and
    // observer see almost the same hemisphere at every phase.
    let earth:vec3f=scene.lunarY.w*vec3f(.79,.9,1.)*seen;
    return (scene.celestial.z*grid.r/128.)*(shade*ls*scene.lunarX.w+earth);
}

// Surface radiance in units of the mean solar photosphere. Apply a
// common exposure and display curve only after atmospheric extinction.
fn exposeBody(energy:vec3f,night:f32)->vec3f {
    let exposed:vec3f=energy*mix(15000.,640000.,night);
    return sqrt(exposed/(1.+exposed));
}

// Relative optical path through the atmosphere. The horizon is finite
// because a grazing ray leaves Earth's curved shell.
fn airMass(height:f32)->f32 {
    let h:f32=clamp(height,0.,1.);
    return 1./(h+.50572*pow(6.07995+degrees(asin(h)),-1.6364));
}
// The diagonal tiles hold the crochet and chair upholstery.
fn swatch(st:vec2f,tile:vec2f)->f32{
    let q:vec2f=(tile+.002+.996*fract(st))*.5;
    return tex(stillLife,q).r;
}
// These material islands come from flat areas of the original Den.
// Only the prints use a complete chart. All furnishing coordinates are
// in object or room space and remain fixed when the camera moves.
fn denSample(origin:vec2f,span:vec2f,q:vec2f)->vec3f {
    let st0:vec2f=(origin+span*clamp(q,vec2f(0.),vec2f(1.)))/vec2f(512.,1024.);
    return tex(plate,st0);
}
fn denRepeat(origin:vec2f,span:vec2f,q:vec2f)->vec3f {
    return denSample(origin,span,abs(2.*fract(q*.5)-1.));
}
// A square centimetre-scale light field for each room plane. Keep
// sampling inside the half-texel margins of the selected chart.
fn denDirect(p:vec3f,finish0:i32)->f32 {
    let floor0:vec2f=vec2f((p.x+3.8)/7.6,(p.z+2.68)/6.12);
    var lightPixel:vec2f=vec2f(-1.);
    if((finish0==57 || finish0==241) && p.y<.059){
        lightPixel=vec2f(.5,384.5)+floor0*vec2f(255.,223.);
        if(p.x< -3.8){
            lightPixel=vec2f(256.5,864.5)+vec2f((p.x+7.70)/3.9,(p.z+.2)/1.72)*vec2f(255.,159.);
        }
        if(p.x>3.8){
            lightPixel=vec2f(.5,864.5)+vec2f((p.x-3.8)/3.22,(p.z+2.68)/6.12)*vec2f(255.,159.);
        }
    }else if(finish0==195 && p.y>3.18 && abs(p.x)<3.8){
        lightPixel=vec2f(256.5,384.5)+floor0*vec2f(255.,223.);
    }else if(finish0==240 && p.x>= -3.801 && p.x<=7.021 && p.z>= -2.681 && p.z<=3.441){
        if(abs(p.z+2.68)<.005 || abs(p.z-3.44)<.005){
            lightPixel=vec2f(.5+256.*step(0.,p.z),608.5)+vec2f((p.x+3.8)/10.82,p.y/3.2)*vec2f(255.,127.);
        }else if(p.x< -3.799 || p.x>7.019){
            lightPixel=vec2f(.5+256.*step(0.,p.x),736.5)+vec2f(floor0.y,p.y/3.2)*vec2f(255.,127.);
        }
    }
    if(lightPixel.x<0.){return -1.;}
    let st0:vec2f=lightPixel/vec2f(512.,1024.);
    let exposure0:f32=tex(plate,st0).r;
    let power0:f32=exposure0*exposure0;
    return 1.23*power0/max(.042,1.-power0);
}
// Hand-cut opalescent sheets. Heights follow the revolved profile.
// The same cut pattern filters the rays leaving the shade.
fn cameo(q:vec2f,blur:f32)->vec4f {
    let section:f32=q.x*16.;
    let rib:f32=abs(fract(section)-.5);
    let join:f32=.5-rib;
    let cusp:f32=.119+.146*(1.-4.*rib*rib);
    let gem:f32=abs(q.y-.578)+rib*.22;
    let band:f32=min(abs(q.y-.461),abs(q.y-.695));
    let sill:f32=.020*(1.+cos(6.2831853*section));
    let edge:f32=min(min(q.y-sill,1.-q.y),abs(q.y-.315));
    let radius:f32=sqrt(max(.016,1.-q.y*q.y));
    let seam:f32=min(min(abs(gem-.095),band),min(join*.437*radius,min(edge,abs(q.y-cusp))));
    let aa:f32=max(.002,blur);
    let lead:f32=1.-smoothstep(.009-aa,.009+aa,seam);
    let roll:f32=.5+.5*cos(floor(section)*2.39+step(.69,q.y)*1.57);
    let opal:vec3f=mix(vec3f(.863,.469,.169),vec3f(.944,.763,.485),roll);
    let ruby:vec3f=mix(vec3f(.317,.064,.015),vec3f(.561,.111,.019),roll);
    let caramel:vec3f=mix(vec3f(.655,.219,.044),vec3f(.881,.42,.088),roll);
    let arch:vec3f=mix(caramel,ruby,smoothstep(cusp-aa,cusp+aa,q.y));
    let sheets:vec3f=mix(arch,opal,smoothstep(.315-aa,.315+aa,q.y));
    return vec4f(mix(ruby,sheets,smoothstep(.094-aa,.094+aa,gem)),lead);
}
// The fourth Den emitter is the pendant. The bulb palette indexes
// baked mixtures, so recover this lamp's colour from its own area light.
// The emitter radiance is flux divided by (disc area * pi).
fn pendantPower()->vec3f {
    let r=scene.sourceDiscs[3].w;
    return scene.sourcePower[3].rgb*(r*r*9.8696044/2.29);
}
fn pendant(p0:vec3f,normal0:vec3f,eyeRay:vec3f,st:vec2f,pitch0:f32,sky:vec3f,screen:vec3f,finish0:i32)->vec4f {
    let ray=reflect(-eyeRay,normal0);
    let direction=probeDirection(ray);
    let lampPower=pendantPower();
    // Gather exterior light independently of the switch. Include soft
    // transmission through the far side and sharper reflections on this side.
    var roomLight=sky*(.085+.075*abs(normal0.y))+screen*.68;
    var reflections=sky*(.15+reflectedField(p0,direction,1.,.15))+
        screen*(.35+reflectedField(p0,direction,2.,.18));
    for(var j=0;j<12;j++){
        if(j==3){continue;}
        let disc=scene.sourceDiscs[j];
        let delta=disc.xyz-p0;
        let area=disc.w*disc.w;
        let power=scene.sourcePower[j].rgb;
        // Disc radiance times its approximate solid angle at the pane.
        let incident=3.141593*area/(.08+dot(delta,delta));
        roomLight+=power*incident*(.31+.69*abs(dot(normal0,normalize(delta))));
        reflections+=power*glint(ray,delta,disc.w,.04);
    }
    if(finish0==194){
        let globe=lampPower*(3.8+2.6*abs(dot(normal0,eyeRay)))+.63*roomLight+.05*reflections;
        return vec4f(sqrt(globe/(1.+globe*.73)),1.);
    }
    if(finish0==250){
        let brass=vec3f(.32,.18,.073)*(roomLight+.22*lampPower+.45*reflections);
        return vec4f(sqrt(brass/(1.+brass*.69)),1.);
    }
    let cosine:f32=clamp(abs(dot(normal0,eyeRay)),0.,1.);
    let pane:vec4f=cameo(st,min(.026,pitch0*1.88));
    let sector:f32=floor(st.x*16.);
    let vein:vec2f=vec2f(st.x*83.+sin(st.y*9.+sector)*.49,st.y*1.8+sector*13.);
    let swirl:f32=ripples(vein*vec2f(1.81,1.47))-.5;
    let streak:f32=ripples(vein*vec2f(5.,1.7)+swirl*1.9)-.5;
    let milk:f32=clamp(.22+.46*swirl+.22*streak,.01,.5);
    let pigment:vec3f=mix(pane.rgb,vec3f(.957,.826,.61),milk*sqrt(pane.g));
    let optical:f32=(.99-.38*swirl-.16*streak)/sqrt(.567+.433*cosine*cosine);
    let trans:vec3f=exp(log(pigment)*optical);
    let bulb:vec3f=vec3f(5.35,1.881,1.03)-p0;
    let energy=lampPower*.41*abs(dot(normal0,normalize(bulb)))/(.022+dot(bulb,bulb));
    let sheen=.042+.72*pow(1.-cosine,5.);
    let flux=trans*(energy+roomLight)*(1.-sheen)+sheen*reflections;
    let solder=vec3f(.108,.066,.044)*(roomLight+.055*energy)+.075*reflections;
    let result=mix(flux,solder,pane.a);
    return vec4f(sqrt(result/(1.+result*.69)),1.);
}
// Intersect a ray from the bulb with the revolved shade profile. Each
// interval is a truncated cone. Below the lip, light escapes untinted.
fn pendantBeam(p0:vec3f)->vec3f {
    let ray0:vec3f=p0-vec3f(5.35,1.881,1.03);
    let slope0:f32=ray0.y/max(.001,length(ray0.xz));
    let azimuth:f32=fract(atan2(ray0.x,ray0.z+.000001)/6.2831853+1.);
    var r0:f32=1.;var r1:f32=.995;var h0:f32=0.;var h1:f32=.17;
    if(slope0>-.188){h0=.17;h1=.38;r0=.995;r1=.953;}
    if(slope0>.0042){h0=.38;h1=.58;r0=.953;r1=.85;}
    if(slope0>.219){h0=.58;h1=.78;r0=.85;r1=.64;}
    if(slope0>.574){h0=.78;h1=.93;r0=.64;r1=.38;}
    if(slope0>1.327){h0=.93;h1=1.;r0=.38;r1=.09;}
    let t0:f32=clamp((.121+slope0*.354*r0-.322*h0)/max(.001,.322*(h1-h0)-slope0*.354*(r1-r0)),0.,1.);
    let height:f32=mix(h0,h1,t0);
    let radial:f32=mix(r0,r1,t0)*.354;
    let lip:f32=.020*(1.+cos(100.530965*azimuth));
    if(length(ray0.xz)<radial && ray0.y<.201){return vec3f(1.);}
    let pane:vec4f=cameo(vec2f(azimuth,height),.026);
    let normal2:vec2f=normalize(vec2f(.322*(h1-h0),.354*(r0-r1)));
    let cosine:f32=clamp(dot(normal2,normalize(vec2f(1.,slope0))),0.,1.);
    // Absorption along the refracted ray. Two air/glass interfaces and
    // opaque solder leave an unfiltered cone below the scalloped lip.
    let optical:f32=1./sqrt(.567+.433*cosine*cosine);
    let loss:f32=.042+.958*pow(1.-cosine,5.);
    let through:vec3f=exp(log(pane.rgb)*optical)*(1.-loss)*(1.-loss)*(1.-pane.a);
    let edge:f32=(.322*lip-.121)/.354;
    return mix(vec3f(1.),through,smoothstep(edge-.052,edge+.052,slope0))*(1.-smoothstep(5.8,6.4,slope0));
}
// Filter only this lamp's share of the precomputed incoming energy.
// Never subtract light supplied by other fixtures, daylight or the screen.
fn filterFixture(pos:vec3f,linear:vec3f,fraction:f32)->vec3f {
    let incident:vec3f=min(linear,pendantPower()*fraction);
    if(max(max(incident.r,incident.g),incident.b)<.00001){return linear;}
    return linear-incident*(1.-pendantBeam(pos));
}
// RGB is reflectance at normal incidence in linear light. Alpha is
// perceptual roughness, shared by the picture, fixtures and probe lobes.
fn roomFinish(id:i32)->vec4f {
    if(id==216 || id==244 || id==250){return vec4f(.68,.40,.16,.33);} // aged brass
    if(id==255 || id==217){return vec4f(.046,.046,.046,.27);} // lacquer
    if(id==243 || id==247 || id==197 || id==198){return vec4f(.039,.039,.039,.40);} // sealed timber
    if(id==184 || id==240 || id==191 || id==234 || id==235){return vec4f(.041,.041,.041,.51);}
    if(id==242 || id==248 || id==175 || id==176){return vec4f(.043,.043,.043,.36);} // glazed art
    if(id==188 || id==190){return vec4f(.043,.043,.043,.32);}
    if(id==218){return vec4f(.036,.036,.036,.54);} // leaf cuticle
    if(id==219 || id==193){return vec4f(.026,.026,.026,.62);}
    if(id==245 || id==246 || id==50){return vec4f(.024,.024,.024,.80);}
    if(id==105 || id==223 || id==249 || id==253){return vec4f(.028,.028,.028,.85);}
    if(id==57 || id==60 || id==241){return vec4f(.019,.019,.019,.93);} // yarn and pile
    return vec4f(.04,.04,.04,.71);
}
// The specular share increases at grazing angles. Rough fibres scatter
// the rim over a broader cone. Metals have no dyed diffuse layer.
fn coatReturn(surface:vec4f,cosine:f32)->vec3f {
    let rim:f32=pow(1.-clamp(abs(cosine),0.,1.),5.);
    return mix(surface.rgb,max(surface.rgb,vec3f(1.-surface.a)),rim);
}
fn bodyReturn(surface:vec4f,cosine:f32)->vec3f {
    return (1.-coatReturn(surface,cosine))*(1.-step(.5,surface.r));
}
// Only the Penthouse's solid furnishings and OLED own their entire
// footprint. Leave ink cutouts, the skyline and reflections to fs.
@fragment fn penthouse_depth(@location(3) @interpolate(flat, either) materialBatch:vec2i)->@location(0) vec4f {
    let room=materialBatch.x==52 && materialBatch.y==0;
    let screen=materialBatch.x==20 && materialBatch.y==1;
    if(!room && !screen){discard;}
    return vec4f(0.);
}

@fragment fn fs(i:Vertex)->@location(0) vec4f {
    var houseLamp=localBulb(i);
    if(roomEra()==5. && i.ledFlux.w>0. && houseLamp.w>0.){
        let linear=filterFixture(i.p.xyz,vec3f(i.p.w,i.n.w,i.uv.z),i.ledFlux.w);
        houseLamp=vec4f(sqrt(max(vec3f(0.),linear)/max(.0000001,houseLamp.w)),houseLamp.w);
    }
    let p=i.p.xyz;let uv=i.uv.xy;let m=i.materialBatch.x;let batchId=u32(i.materialBatch.y);
    let polished=batchId>=8u && roomEra()==10.;
    let lookingGlass=batchId>=8u && !polished;
    var observer=scene.eye.xyz;
    let mirrorY=.731+.004*step(.133,p.x);
    if(polished){observer.y=2.*mirrorY-observer.y;}
    if(lookingGlass){observer.x=2.*(-7.621)-observer.x;}
    var n=normalize(i.n.xyz);let v=normalize(observer-p);
    let tint=houseLamp.rgb*houseLamp.rgb;let level=houseLamp.w;
    let crt=hasPhosphor();
    let cinema=!PENTHOUSE && scene.effects.z>.5;
    let hasPicture=scene.media.y>.5;
    let era=i32(roomEra());
    var a=i.base;var rough=.61;var shine=.046;
    var emission=vec3f(0.);
    let pitch=max(.00001,length(vec2f(dpdx(uv.y),dpdy(uv.y))));
    let pixelWidth=max(length(dpdx(p)),length(dpdy(p)));
    let du=dpdx(uv);let dv=dpdy(uv);
    let widthUV=max(length(du),length(dv));
    let cityPlane=cross(dpdx(p),dpdy(p));
    // Intersect the eye ray with the silver, in metres. Remove backing
    // only through the aperture. Ordinary depth then occludes the reflected
    // image at the moulding, lamp, table and both sides of the passage.
    if(lookingGlass || (era==5 && p.x<= -7.6209)){
        let distanceX=observer.x-p.x;
        let tGlass=(observer.x+7.621)/distanceX;
        let pane=abs(observer.yz+tGlass*(p.yz-observer.yz)-vec2f(1.546,.66));
        let within=pane.x<=.384 && pane.y<=.247;
        if(lookingGlass){
            if(p.x<= -7.6209 || !within){discard;}
        }else if(within){discard;}
    }
    var source=vec3f(1.641,1.627,-2.228);
    var overhead=vec3f(0.,3.036,-1.48);
    if era==6 {source=vec3f(-1.59,2.73,-2.23);overhead=vec3f(0.,2.81,.02);}
    if era==7 {source=vec3f(-1.28,2.265,-1.911);overhead=vec3f(2.32,1.68,-1.53);}
    if era==8 {source=vec3f(sign(p.x)*1.66,2.12,-2.25);overhead=vec3f(0.,2.98,.12);}
    if era==9 {source=vec3f(sign(p.x)*3.99,2.5,-1.99);overhead=vec3f(0.,4.21,.51);}
    if era==10 {source=vec3f(-.69,1.977,-.64);overhead=vec3f(.69,1.977,-.64);}
    // Direct light follows solar altitude. The two banks receive different
    // amounts of low sun as the light moves from east to west.
    let sunSide=clamp(.53+.47*scene.sky.w*clamp(p.x*.66,-1.,1.),0.,1.);
    let gold=scene.sky.y*(.39+.61*sunSide);
    let twilight=vec3f(.053,.083,.19)*scene.sky.z;
    let horizon=mix(vec3f(.034,.057,.105),vec3f(.73,.824,.974),scene.sky.x);
    var skylight=horizon*vec3f(1.,1.-.24*gold,1.-.56*gold)+vec3f(.46,.086,.012)*gold+twilight;
    let lunarAltitude:f32=smoothstep(-.009,.013,scene.luna.y);
    let night:f32=1.-smoothstep(-.205,-.035,scene.solar.y);
    let silver:vec3f=vec3f(.68,.798,1.);
    // Night adaptation after evaluating physical irradiances.
    let adaptedMoon:vec4f=vec4f(scene.lunarFlux.rgb*scene.lunarZ.w,scene.lunarFlux.w);
    let moonlight:f32=adaptedMoon.g*night;
    var windowSun:vec3f=vec3f(0.);
    if(era==10){
        // Exposure adapts after sunset. Diffuse skylight still reaches
        // the far wall when the directional source is behind a building.
        let reflected:vec3f=adaptedMoon.rgb*silver*night;
        skylight+=reflected*.088;
        if(m==52){
            windowSun=throughGlass(p,n,scene.solar,scene.solarFlux,scene.celestial.x)
                +silver*(.145*night)*throughGlass(p,n,scene.luna,adaptedMoon,scene.celestial.y);
        }
    }
    // The Den drapes are closed. They transmit diffuse sky through the
    // traced window field only. No unoccluded solar disc reaches the floor.
    if((era==6 || era==7) && scene.solar.y>0.){
        let sun=vec3f(-scene.solar.x,scene.solar.y,-scene.solar.z);
        let loftRoom=1.-step(.5,abs(f32(era)-7.));
        let span=max(0.,(p.z+2.61)/max(.045,-sun.z));
        let hit=p.xy+sun.xy*span;
        let centre=2.13+.11*loftRoom;
        let size=vec2f(.555+.175*loftRoom,1.01-.2*loftRoom);
        let gap=size-abs(hit-vec2f(centre,1.68+.13*loftRoom));
        let blur=.062+span*(.23-.19*loftRoom);
        let apertureMask=smoothstep(-blur,blur,min(gap.x,gap.y))*smoothstep(.0,.22,-sun.z);
        let sunshine=scene.solarFlux.rgb;
        let incidence=max(0.,dot(n,sun));
        windowSun=sunshine*apertureMask*incidence*(.126+.47*loftRoom)*smoothstep(.0,.135,sun.y);
    }
    // Virtual phosphor sits behind the pressed glass. Refract the eye ray
    // into the slab (index 1.52) and intersect its inner tangent plane.
    // Project the lateral path in cabinet coordinates, including rotation.
    let sn=sin(scene.eye.w);
    let cs=cos(scene.eye.w);
    let inside=refract(-v,n,.65789474);
    let shift=inside/max(.2,-dot(inside,n))+n;
    let ratio=vec2f(max(.01,scene.aperture.x),max(.01,-scene.aperture.y));
    let path=vec2f(shift.x*cs-shift.z*sn,-shift.y)*.031*ratio/max(ratio.x,ratio.y);
    let beamUV=select(uv,i.base.rg+path,m==26 && scene.effects.x>.5);
    let beamDx=dpdx(beamUV);let beamDy=dpdy(beamUV);
    let fieldPitch=length(vec2f(beamDx.y,beamDy.y));
    // The light guides stay fixed to the console top and the two upper returns.
    if (m==56 || (era==10 && m==52 && i32(i.base.b*255.+.5)==233)) {
        if (scene.media.w<.5) {return vec4f(.035,.038,.041,1.);}
        if (!hasPicture) {
            var transmit=min(.98,.83*sqrt(scene.effects.w));
            return vec4f(vec3f(.105*sqrt(scene.effects.w)),1.-transmit);
        }
        var milk=vec3f(0.);
        if(m==56){milk=diffuser(1.,.5+p.x/2.17);}else{milk=coveColor(p);}
        let cover=.87+.13*abs(dot(n,v));
        let emissionRGB=1.55*scene.effects.w*milk*cover;
        return vec4f(sqrt(emissionRGB/(1.+.55*emissionRGB)),1.);
    }
    if (cinema && (m==52 || m==54 || m==55)) {
        // The room sees the front of a large diffuse screen. There are
        // no perimeter LEDs or illuminated borders behind a projection.
        var finish=i32(i.base.b*255.+.5);
        var lens=vec3f(0.,3.27,3.596);
        var centre=vec3f(0.,1.79,-2.31);
        var halfSize=scene.stripBox.zw*.5;
        var opening=scene.feet.x;
        var shutter=scene.feet.y;
        let aisle=scene.feet.z;
        var film=vec3f(.3,.33,.37);
        if (hasPicture) {
            film=mix(mix(i.cell0,i.cell3,.5),mix(i.cell2,i.cell5,.5),smoothstep(-2.5,2.5,p.x))*.56+(i.cell1+i.cell4)*.22;
        }
        // Each material receives its own baked occlusion and direct irradiance.
        var energy=i.transport*i.transport;
        energy=energy/max(vec4f(.025),1.-energy);
        var patternNoise=grain(floor((p.xy+p.z*vec2f(.33,.76))*864.));
        var sheen=pow(1.-abs(clamp(dot(n,v),-1.,1.)),3.);
        var pigment=vec3f(.137,.083,.068);
        var selfLight=vec3f(0.);
        var metal=0.;
        if (finish==224) {
            let mohair=tex(plate,vec2f(.507,.005)+uv*vec2f(.486,.489));
            // On the crown use the cloth's horizontal grain. Front UVs
            // become nearly edge-on here and would smear the fabric.
            let pile=tex(plate,vec2f(.62,.22)+fract((p.xz+p.y*vec2f(.1,.45))*.96)*.18);
            pigment=mix(mohair,pile*1.21,smoothstep(.28,.87,abs(n.y)))*(.98+.16*patternNoise+.32*sheen);
        } else if (finish==238 || finish==239) {
            pigment=tex(plate,vec2f(.704,.115)+uv*.117)*.67;
            metal=.09;
        } else if (finish==236) {
            pigment=tex(plate,vec2f(.004,.506)+.488*vec2f(fract(uv.x*8.),1.-uv.y));
            metal=.23* pigment.r;
        } else if (finish==237) {
            let drape=tex(plate,vec2f(.01,.05)+vec2f(uv.y*.27,uv.x*.381));
            pigment=drape*(.54+.68*max(0.,n.z));
        } else if (finish==225) {
            let gilt=vec2f(.008+.48*fract((p.y+p.z+p.x*.27)*.7),.507+.014*fract(p.x*5.));
            let patina=tex(plate,gilt);
            let edge=pow(1.-abs(clamp(dot(n,v),-1.,1.)),2.);
            pigment=mix(vec3f(.64,.382,.149),patina,.41)*(.78+.46*edge+.18*patternNoise);
            metal=.46;
        } else if (finish==226) {
            var weave=cos((p.x+p.z)*48.)*cos((p.x-p.z)*48.);
            pigment=vec3f(.23,.065,.053)*(.73+.16*weave+.21*patternNoise);
        } else if (finish==227) {
            pigment=vec3f(.024,.018,.022);
        } else if (finish==228) {
            let along=p.x+p.z;
            let wallGrid=vec2f(fract(along*.643),clamp(1.-p.y/4.6,0.,1.));
            pigment=tex(plate,vec2f(.504,.505)+wallGrid*.49)*.81;
            metal=.22*smoothstep(.18,.55,pigment.g);
        } else if (finish==232) {
            let moulding=vec2f(fract((p.x+p.z)*.93),fract(p.y*.54+p.z*.62));
            let walnut=tex(plate,vec2f(.504,.505)+vec2f(.016,.48)*moulding);
            pigment=mix(walnut*.81,vec3f(.215,.147,.119),smoothstep(4.38,4.50,p.y));
        } else if (finish==229) {
            let opal=abs(dot(n,v));
            let pilot=(1.-smoothstep(3.,4.,p.y))*(.051+.19*opal*opal);
            selfLight=vec3f(1.,.56,.216)*(pilot+houseLamp.w*(1.62+.75*opal));
        } else if (finish==230) {
            selfLight=vec3f(.31,.093,.013)*(1.+2.4*aisle);
        } else if (finish==231) {
            // The frosted port shows only a broad reversed wash.
            let q=(p.xy-lens.xy)/.154;
            let portColor=mix(film,mix((i.cell2+i.cell5)*.5,(i.cell0+i.cell3)*.5,smoothstep(-1.,1.,q.x)),.5);
            selfLight=(portColor*1.78+.087)*shutter*(1.-.44*dot(q,q));
        }
        var wallLamp=vec3f(sign(p.x)*3.915,1.99,-2.015);
        var ceilingLamp=vec3f(sign(p.x)*.92,4.43,.53);
        // Lens falloff and fabric reflectance are in the traced transfer.
        // Masking, the moving curtain and the douser share the image cue.
        var reception=min(1.8,energy.z);
        var bounce=scene.effects.w*shutter*opening*min(1.,halfSize.x*halfSize.y/2.565);
        var reflectedFilm=i.screenFlux.rgb*bounce;
        if(!hasPicture){reflectedFilm=film*reception*bounce;}
        var auditoriumLight=reflectedFilm*(16.5-8.1*i.screenFlux.a);
        var house=tint*houseLamp.w*(.17+min(2.9,energy.x)*1.5);
        var stage=pigment*pigment*(house+.015+auditoriumLight);
        stage+=metal*(tint*houseLamp.w*(.29*pow(max(0.,dot(reflect(-v,n),normalize(wallLamp-p))),18.)+.15*pow(max(0.,dot(reflect(-v,n),normalize(ceilingLamp-p))),32.))+.12*auditoriumLight);
        if(metal>.04 && hasPicture && i.screenFlux.a>0.){
            var specular=displayRay(i,p,reflect(-v,n),centre,halfSize*2.,.18);
            stage+=specular*(metal*bounce*i.screenFlux.a)*(.067+.29*sheen);
        }
        // Low amber pilot lamps remain on after the main house cue.
        if (finish==225 || finish==236 || finish==228 || finish==232) {
            let trim=exp(-abs(p.y-3.72)*4.2)+.39*exp(-abs(p.y-1.17)*5.);
            let shaft=exp(-abs(abs(p.x)-3.91)*3.2);
            let sideLamp=vec3f(4.34,2.226,.565+clamp(round((p.z-.565)/1.99),-1.,1.)*1.99);
            let rearLamp=vec3f(1.39+2.45*step(2.615,abs(p.x)),2.24,3.89);
            let atWall=vec3f(abs(p.x),p.yz);
            let range=min(distance(wallLamp,p),min(distance(atWall,sideLamp),distance(atWall,rearLamp)));
            let local=.28/(1.+22.*range*range);
            stage+=pigment*pigment*vec3f(1.,.59,.27)*(.045+.17*trim+.17*shaft+local);
            stage+=vec3f(1.,.46,.16)*(.092*local+metal*.09*sheen);
        }
        if (m==54 || finish==237) {
            // Keep the material attached to its moving seam. Falloff is
            // evaluated in metres so the fabric moves through the light.
            let woven=vec2f(.004,.004)+uv*.492;
            let cloth=tex(plate,woven);
            let foot=exp(-1.6*max(0.,p.y-.3));
            let graze=.22+.78*max(0.,n.z-.37*sign(p.x)*n.x);
            let key=.58+.42*cos(4.1*p.x+.2*p.y);
            let fall=.36+.66*foot+.67*key;
            let wash=(.089+houseLamp.w*(.86+.37*(1.-opening)))*vec3f(1.,.75,.59);
            let diffuse=(wash*fall+(.19*film*bounce+.52*auditoriumLight))*(.4+.60*graze);
            if (m==54) {
                stage=cloth*cloth*diffuse+cloth*(.011+.049*sheen);
                let hem=smoothstep(.962,.967,uv.y);
                let edging=1.-smoothstep(.001,.0027,abs(uv.y-.964));
                let piping=1.-smoothstep(.003,.006,abs(uv.x-.012));
                let compression=.71+.29*smoothstep(.0,.072,abs(n.z));
                let pileReturn=vec3f(.26,.038,.022)*pow(1.-abs(clamp(dot(n,v),-1.,1.)),4.);
                stage=stage*compression*(1.-.25*hem)+pileReturn*diffuse*.19;
                stage+=(edging+piping)*vec3f(.52,.207,.045)*diffuse*(.74+.26*patternNoise);
            } else {
                stage=pigment*pigment*diffuse*(.55+.45*max(0.,n.z));
            }
        }
        if (m==55) {stage=vec3f(.00056,.00036,.00046)*(.21+houseLamp.w);}
        // Clip the eye segment against the six planes of the projector
        // frustum. Its length in the haze is the single-scattering weight.
        var extent=centre-lens;
        var ray=p-scene.eye.xyz;
        var rel=scene.eye.xyz-lens;
        var low=0.;
        var high=1.;
        for (var j=0;j<6;j++) {
            var plane=vec3f(0.,0.,-1.);
            var bias=0.;
            if (j==1) {plane.z=1.;bias=-extent.z;}
            if (j>1) {
                var dir=vec2f(1.,0.);
                if (j>=4) {dir=vec2f(0.,1.);}
                var spread=dot(dir,halfSize);
                if (j==3 || j==5) {dir=-dir;}
                plane=vec3f(dir,(spread-dot(dir,extent.xy))/extent.z);
            }
            var dist=dot(plane,rel)+bias;
            var rate=dot(plane,ray);
            if (rate>.00001) {low=max(low,-dist/rate);}
            else if (rate<-.00001) {high=min(high,-dist/rate);}
            else if (dist<0.) {high=-1.;}
        }
        var thickness=max(0.,high-low)*length(ray);
        var aim=max(.0,dot(-v,normalize(lens-scene.eye.xyz)));
        var forward=pow(aim,38.);
        var haze=(film+.002)*shutter*opening*(thickness*(.0048+.036*forward)+.082*pow(aim,125.));
        // A cross-lit nap catches highlights along the top of each seat.
        if (finish==224) {
            var crown=max(0.,n.y-.27*n.z);
            // Grazing reflections from velour remain broad, while the metal
            // above picks up a narrower image of the projection surface.
            var facing=max(0.,dot(reflect(-v,n),normalize(centre-p)));
            stage+=auditoriumLight*(.034+.14*crown*crown+.089*sheen+.055*facing*facing);
        }
        if (finish==238 || finish==239) {
            stage+=vec3f(.073,.023,.024)*(.3+houseLamp.w)*(.16+.94*sheen);
        }
        // The aisle circuit comes up before the house. Light fades
        // across the steps and catches the seat edges nearest the aisles.
        let floorWash=exp(-2.8*max(0.,p.y))*(.19+.81*smoothstep(1.8,3.64,abs(p.x)));
        stage+=aisle*floorWash*(.041+.42*pigment*pigment)*vec3f(1.,.49,.18);
        if (finish==230) {stage+=vec3f(.18,.074,.016)*(1.+1.1*aisle);}
        if (finish==229) {stage+=vec3f(.082,.046,.021)*max(0.,n.y);}
        var radius=length((p.xy-lens.xy)/.154);
        if (p.z>3.56 && radius<2.1) {
            var ring=exp(-abs(radius-1.11)*92.)+.38*exp(-abs(radius-1.31)*64.);
            stage+=(film+.16)*(.082*ring+.024*exp(-radius*radius))*shutter;
        }
        if(finish==226 || finish==228){stage*=mix(1.,accessibility(p,n,era,finish),.86);}
        stage+=selfLight+haze;
        // Compositor-only streams keep the native picture. Admit a faint
        // diffuse wash on nearby seats, away from the screen surround.
        var through=0.;
        if (!hasPicture && scene.media.z>.5 && p.z>-.9 && p.z<scene.eye.xyz.z && finish==224) {
            through=min(.16,.08*reception*bounce);
        }
        if (metal>.001) {
            let rayUV=probeDirection(reflect(-v,n));
            let reflectedFilmEnv=reflectedField(p,rayUV,2.,.29)*reflectedFilm;
            stage+=house*vec3f(.052,.022,.012)*fieldDiffuse(p,n,0.);
            stage+=metal*.2*(reflectedField(p,rayUV,0.,.29)*house+reflectedFilmEnv);
            if(metal>.05){stage+=metal*.085*fixtureImage(p,reflect(-v,n),.29);}
        }
        return vec4f(sqrt(stage/(1.+stage*.67))*(1.-through),1.-through);
    }
    if(m==53 || (m>=57 && m<=83)){
        // Solar altitude sets the sky, and the position of the eye determines
        // the apparent scattering angle. No clock loop or moving sky texture.
        let day=scene.sky.x;
        let altitude=clamp(-v.y,0.,1.);
        let mu=clamp(dot(-v,scene.solar.xyz),-1.,1.);
        let sunlit:f32=smoothstep(-.014,.027,scene.solar.y)*scene.optics.z;
        let rim:f32=1.-smoothstep(.0,.46,altitude);
        let air:vec3f=mix(vec3f(.023,.042,.094),vec3f(.134,.347,.641),sqrt(day));
        let haze:vec3f=mix(vec3f(.099,.121,.194),vec3f(.733,.812,.912),sqrt(day));
        let copper:vec3f=mix(vec3f(1.,.333,.128),vec3f(1.,.68,.373),smoothstep(-.08,.16,scene.solar.y));
        let facingSun:f32=.23+.77*max(0.,mu);
        let tintSky:vec3f=mix(haze,copper,scene.sky.y*facingSun*.86)+scene.sky.z*vec3f(.405,.114,.163)*facingSun;
        let mist:vec3f=mix(air+twilight,tintSky,rim);
        var radiance:vec3f=mist;
        if(m==63 || m>=74){
            let kind:i32=i32(i.base.g*255.+.5);
            let metres:f32=length(p-scene.eye.xyz)/.0076;
            let dark:f32=1.-smoothstep(-.096,.021,scene.solar.y);
            var source:vec3f=vec3f(1.,.966,.886);
            var cd:f32=0.;
            if(m==63){
                // FAA obstacle file lighting class. Use nominal red L-864
                // and white L-865/L-856 intensities, with unsynchronised
                // tower phases. The file does not publish flash epochs.
                let daylightMode:f32=smoothstep(-.015,.075,scene.solar.y);
                var rate:f32=.5;
                var duration:f32=.255;
                if(kind==0 || kind==6 || (kind<3 && dark>.5)){
                    source=vec3f(1.,.049,.016);
                    cd=2000.*dark;
                }else{
                    rate=.6666667;
                    duration=.098;
                    cd=mix(2000.,20000.,1.-dark);
                    if(kind==2 || kind==4){cd=mix(cd,270000.,daylightMode);}
                }
                let beat:f32=abs(fract(scene.harbor.x*rate+i.base.b)-.5)*2.;
                if(scene.harbor.x>=0.){cd*=1.-smoothstep(.52*duration,duration,beat);}
            }else{
                // COLREGS sectors in vessel coordinates. Positive X is
                // port; a vessel seen from astern only shows stern white.
                let pose:vec4f=scene.fleet[m-74];
                let course:vec2f=normalize(v.xz)*sign(pose.z);
                let large:f32=step(50.,abs(pose.z));
                cd=mix(4.3,12.,large);
                if(kind==5){
                    // Shielded deck work lights.
                    source=vec3f(1.,.808,.521);
                    cd=7.;
                }else if(kind==3){
                    if(course.y>=-.38268343){discard;}
                }else if(kind!=4){
                    if(course.y<-.38268343){discard;}
                    if(kind==1){
                        if(course.x<0.){discard;}
                        source=vec3f(1.,.038,.009);
                    }else if(kind==2){
                        if(course.x>0.){discard;}
                        source=vec3f(.013,1.,.236);
                    }else{cd=mix(52.,94.,large);}
                }
                cd*=dark;
            }
            // Point illuminance at the eye (lux), atmospheric extinction
            // and a display-referred lens spread. No luminous facade layer.
            let lux:f32=cd*exp(-.00012*metres)/max(1.,metres*metres);
            let response:f32=1.-exp(-lux*mix(57000.,135.,day));
            let r2:f32=dot(uv,uv);
            let spread:f32=response*(1.4*exp(-7.1*r2)+.117*exp(-2.85*r2));
            if(spread<.084){discard;}
            radiance=source*spread+mist*.14;
        }else if(m==62){
            let portLight:f32=1.-smoothstep(-.107,.031,scene.solar.y);
            // Earth curvature is baked in the survey mesh. Haze increases
            // with optical distance, including across the far harbour.
            let rangeKm=length(p-scene.eye.xyz)/7.6;
            let fog=1.-exp(-rangeKm*mix(.068,.093,day));
            let fogTone=mix(vec3f(.146,.157,.216),tintSky,sqrt(day));
            let terrain=mix(vec3f(.036,.061,.106),vec3f(.124,.209,.237),sqrt(day));
            let station=(p.xz-scene.eye.xz*.9924)*131.579;
            let patternSeed=grain(floor(station*.074));
            let facadeLight=grain(floor(vec2f((station.y+station.x)*.14,uv.x*.29)));
            if(uv.y<.5){
                radiance=terrain*(.83+.29*patternSeed)+portLight*vec3f(.91,.531,.234)*smoothstep(.87,1.,patternSeed)*.33;
            }else if(uv.y<3.5){
                let deck=1.-step(.25,abs(uv.y-1.));
                let cable=step(2.5,uv.y);
                let mark=fract((station.x+station.y)*.036);
                let bulb=smoothstep(.89,1.,mark);
                let lamps=mix(vec3f(1.,.628,.276),vec3f(.829,.925,1.),cable);
                radiance=vec3f(.23,.272,.319)*(.34+.82*day)+lamps*portLight*(.08+(deck+.67*cable)*bulb+.49*(1.-deck-cable));
            }else if(uv.y>4.5){
                // Port equipment rises above the lighter warehouse and container roofs.
                let truss=1.-step(5.5,uv.y);
                let iron=mix(vec3f(.294,.322,.359),vec3f(.453,.228,.135),truss);
                let beacon=truss*smoothstep(57.,68.,uv.x)*smoothstep(.77,.92,facadeLight);
                radiance=iron*(.15+.83*day)*(.81+.32*patternSeed);
                radiance+=portLight*(vec3f(.98,.296,.068)*beacon+vec3f(.864,.591,.284)*smoothstep(.825,.958,facadeLight)*.55);
            }else{
                // Normals recovered from each shared-index plane reveal
                // the different sunlit and shaded sides of distant blocks.
                let wallNormal:vec3f=cityPlane*sign(dot(cityPlane,v))/max(length(cityPlane),.00000001);
                let sunFace:f32=max(0.,dot(wallNormal,scene.solar.xyz));
                let slope:f32=abs(wallNormal.x);
                let block:f32=grain(floor(station*.011));
                let cold:f32=.5+.48*sin(block*17.+wallNormal.z*19.);
                let row:f32=grain(vec2f(floor(uv.x*.26),floor((station.x+station.y)*.044)));
                let glass:vec3f=mix(vec3f(.117,.185,.242),vec3f(.523,.478,.401),slope*.56+.44*block);
                let lamps:vec3f=mix(vec3f(1.,.693,.381),vec3f(.692,.841,1.),cold);
                let occupancy:f32=1.-smoothstep(7.,14.,fract(scene.harbor.z/24.+.5)*24.);
                let elevation:f32=smoothstep(0.,243.,uv.x);
                let rimGlass:vec3f=mix(glass,mist,.29*elevation);
                radiance=rimGlass*(.09+sqrt(day)*(.41+.17*patternSeed+.218*row)+sunlit*.49*sunFace);
                radiance+=portLight*lamps*(.31+.61*occupancy)*(.061+.85*smoothstep(.36,.95,.47*row+.53*facadeLight));
            }
            if(uv.y>4.5){
                let rail:f32=1.-smoothstep(.5,2.1,abs(uv.x-4.4));
                let pools:f32=smoothstep(.57,.91,ripples(station*.022));
                radiance+=portLight*vec3f(.971,.666,.341)*rail*pools*.77;
            }
            radiance=mix(radiance,fogTone,fog*.87);
        }else if(m==61){
            // The copper, granite and Fort Wood are separate receivers.
            // Model grazing floodlights rising from the plinth at night.
            let cloth=step(48.5,uv.x);
            let lawn=1.-step(.25,abs(uv.y-2.));
            let pedestal=mix(i.base,vec3f(.761,.697,.572),1.-step(.5,uv.y));
            let patina=mix(pedestal,i.base,cloth);
            let finish=mix(patina,vec3f(.338,.448,.189),lawn);
            let facing=max(0.,dot(n,scene.solar.xyz));
            let skyLight=mix(vec3f(.621,.73,.83),vec3f(.91,.749,.611),gold);
            let directSun=mix(vec3f(1.,.945,.83),copper,gold);
            let direct=directSun*sunlit*facing*.78+skyLight*(.32+.14*n.y)*sqrt(day);
            let grazing=max(.0,dot(n,normalize(vec3f(-.55,-.82,.29))));
            let wash=mix(vec3f(1.,.772,.534),vec3f(.762,1.,.917),cloth);
            let lamps:f32=(.29+.72*grazing+.44*abs(n.x))*(1.-lawn)*smoothstep(2.,13.,uv.x);
            let flame=smoothstep(91.9,93.8,uv.x)*(1.-step(.5,uv.y));
            radiance=finish*(direct+.083+night*lamps*wash)+flame*vec3f(1.38,.89,.213);
            let local=p-(scene.eye.xyz-vec3f(0.,1.278,.13))*(1.-.0076);
            let site=(local.xz-vec2f(6.2745,1.43472))/.0076;
            let stoneJoint=abs(fract(uv.x*.685)-.5);
            let grit=ripples(site*.83+uv.x*.512);
            // Exposed copper has a cool patina. The gilt torch catches
            // the direct sun differently from the oxidised robe below.
            if(uv.y<.5 && uv.x>48.5){
                let oxide:f32=ripples(site*.47+uv.x*.128);
                let fold:f32=pow(max(.0,dot(reflect(-v,n),scene.solar.xyz)),22.);
                radiance*=mix(vec3f(.876,.95,.95),vec3f(1.145,1.061,.94),oxide);
                radiance+=sunlit*fold*mix(vec3f(.11,.137,.159),vec3f(.982,.759,.311),flame);
            }
            if(uv.y<1.5 && uv.x<49.){
                radiance*=.764+.237*grit+.141*smoothstep(.036,.09,stoneJoint);
                radiance+=vec3f(.09,.08,.075)*smoothstep(3.,25.,uv.x);
            }
            if(lawn>.5){
                let r=length(site);
                let walk=1.-smoothstep(3.,4.,min(abs(r-55.),min(abs(r-49.),abs(site.x)+max(0.,-site.y))));
                let grass=.71+.43*ripples(site*.206)+.12*grit;
                let shade=1.-.55*(1.-smoothstep(39.,58.,r));
                radiance=mix(radiance*grass*shade,vec3f(.645,.585,.493)*(.17+.75*sqrt(day)),walk);
                radiance+=night*vec3f(.355,.228,.074)*exp(-.046*abs(r-42.));
            }
            if(uv.y>3.5){
                let leaf=ripples(site*.62+uv.x*.55);
                let canopy=.48+.34*n.y+.49*leaf;
                radiance=i.base*canopy*(.21+.52*sqrt(day)+.6*facing*sunlit);
                radiance+=vec3f(.086,.071,.037)*night*leaf;
            }
            radiance=mix(radiance,tintSky,.071);
        }else if(m>=64 && m<=73){
            let spec:f32=pow(max(0.,dot(reflect(-v,n),scene.solar.xyz)),57.)*sunlit;
            let facing:f32=max(0.,dot(n,scene.solar.xyz))*sunlit;
            let sheen:vec3f=vec3f(.64,.78,.96)*(.088+.164*sqrt(day))*max(0.,n.y);
            radiance=i.base*(.119+.486*sqrt(day)+.58*facing)+sheen+.215*spec;
            if(distance(i.base,vec3f(40.,71.,99.)/255.)<.002){
                let bay:f32=uv.x*.658;
                let frame:f32=smoothstep(.025,.13,abs(fract(bay)-.5))*smoothstep(.02,.16,min(uv.y,1.-uv.y));
                let cabin:vec3f=vec3f(1.,.772,.442)*(.64+.33*grain(vec2f(floor(bay),f32(m))));
                radiance=mix(radiance,mix(cabin,vec3f(.1,.194,.283)+spec,day),frame);
            }
            if(m==73){
                // Pools of deck light under the gantries of the anchored
                // tanker. Their stations are measured in its local frame.
                let deckPoint:vec3f=(p-(scene.eye.xyz-vec3f(0.,1.278,.13))*.9924-vec3f(0.,.82,.13))/.0076;
                let stem:f32=deckPoint.z-scene.fleet[9].y;
                let bay:f32=clamp(round((stem+34.)/24.),0.,3.);
                let d:vec3f=vec3f(scene.fleet[9].x-deckPoint.x,13.-deckPoint.y,bay*24.-34.-stem);
                let incidence:f32=max(0.,dot(n,normalize(d)));
                radiance+=i.base*vec3f(1.,.81,.516)*night*incidence*(112./(4.+dot(d,d)));
            }
            radiance=mix(radiance,tintSky,.035);
        }else if(m==59){
            if(i.base.r<.22 && uv.y>.52+.47*ripples(vec2f(uv.x*.147,2.))){discard;}
            radiance=i.base*(.18+.74*sqrt(day))*(.71+.43*ripples(uv*vec2f(.22,3.)));
        }else if(i.base.r<.2 && v.y<=0.){
            // Apparent angular radii in radians. Use the actual fragment ray
            // to shade a sphere, so the crescent always faces the Sun.
            let ray:vec3f=-v;
            let offset:vec3f=discOffset(ray,scene.luna.xyz,scene.optics.y);
            let sep:f32=length(offset);
            let pixelAngle:f32=clamp(pixelWidth/max(.01,length(p-scene.eye.xyz)),.000035,.0035);
            let aa:f32=.59*pixelAngle;
            let lunarDisk:f32=1.-smoothstep(scene.luna.w-aa,scene.luna.w+aa,sep);
            let mass:f32=airMass(ray.y);
            let loss:vec3f=exp(-vec3f(.086,.155,.305)*(mass-1.));
            // Beer-Lambert extinction, Rayleigh angular response and
            // forward aerosol scattering (Henyey-Greenstein, g = .76).
            let scatter:vec3f=1.-exp(-vec3f(.045,.108,.265)*mass);
            let rayleigh:vec3f=scatter*(.75+.75*mu*mu);
            let aerosol:f32=.4224*pow(max(.0576,1.5776-1.52*mu),-1.5);
            let forward:vec3f=scene.solarFlux.rgb*(.013+.011*rim)*aerosol*(1.-exp(-.116*mass));
            // Intersect the viewing ray with an 8 km molecular layer and
            // test the solar ray against the limb of the Earth from there.
            // Distances in Earth radii, h = (8 - .060) / 6378.137.
            let layer:f32=sqrt(altitude*altitude+.002491)-altitude;
            let limb:f32=scene.optics.w+layer*mu+.0501;
            let illuminated:f32=smoothstep(-.036,.026,limb);
            let twilightBand:f32=scene.sky.z*pow(max(.0,mu),4.)*exp(-altitude*7.);
            let scattered:vec3f=mist+sqrt(day)*(.355*rayleigh+.023*rim)+forward+twilightBand*vec3f(.39,.136,.025);
            let atmosphere:vec3f=scattered*(1.-.36*scene.sky.z*(1.-illuminated));
            let q:vec2f=ray.xz/(.135+ray.y);
            let drift:vec2f=vec2f(q.x*.71+.71*q.y,q.x*.71-q.y*.71);
            let broad:f32=ripples(drift*vec2f(1.7,2.4));
            let vapour:f32=.51*broad+.29*ripples(drift*vec2f(4.7,8.1)+broad)+.135*ripples(q*18.)+.065*ripples(q*35.);
            let cirrus:f32=smoothstep(.43,.735,vapour)*(.31+.16*rim)*smoothstep(.012,.11,ray.y);
            radiance=mix(atmosphere,mix(vec3f(.65,.762,.893),copper,gold),cirrus*(.1+.9*day+gold*.53));
            let sunOffset:vec3f=discOffset(ray,scene.solar.xyz,scene.optics.x);
            let solarDisk:f32=1.-smoothstep(scene.solar.w-aa,scene.solar.w+aa,length(sunOffset));
            let sunImpact:f32=length(cross(scene.solar.xyz,scene.solar.xyz+sunOffset))/sin(scene.solar.w);
            let photosphere:f32=(.4+.6*sqrt(max(0.,1.-sunImpact*sunImpact)))/.8;
            let fogLoss:f32=1.-cirrus*.54;
            // Soft shoulder on scattered light. Leave headroom for the
            // much brighter solar disc and its narrow forward aureole.
            let core:f32=pow(max(0.,mu),3150.);
            radiance+=scene.solarFlux.rgb*core*.42;
            let excess:vec3f=max(vec3f(0.),radiance-.59);
            radiance=min(radiance,vec3f(.59))+.395*excess/(.395+excess);
            if(solarDisk>0.){
                radiance+=solarDisk*exposeBody(scene.celestial.w*photosphere*loss*fogLoss,night);
            }
            if(m==57){
                let magnitude:f32=i.base.g*5.1-1.5;
                let index:f32=clamp((i.base.b*255.-113.)/98.,0.,1.);
                let white:vec3f=mix(vec3f(.68,.81,1.),vec3f(1.,.72,.49),index);
                let spread:f32=.205+.225*pixelAngle/.002;
                let point:f32=exp(-dot(uv,uv)/(spread*spread));
                let clear:f32=night*fogLoss*(1.-moonlight*(.29+.64*exp(-sep*6.)));
                radiance+=point*white*sqrt(loss)*clear*min(1.62,1.51*exp(-.46*magnitude));
            }
            let halo:f32=exp(-sep*138.)*.88+exp(-sep*28.)*.161+exp(-sep*7.)*.049;
            radiance+=silver*adaptedMoon.rgb*halo*lunarAltitude*fogLoss*(1.-.97*day);
            if(lunarDisk>.0){
                let disc:vec3f=lunarSurface(offset,pixelAngle);
                let veil:vec3f=mist*(.16+.72*day);
                radiance=mix(radiance,veil+exposeBody(disc*loss*fogLoss,night),lunarDisk);
            }
        }else if(i.base.r<.7){
            // Gravity waves and band-limited capillary detail. Reflect into
            // the two banks baked from the same shoreline and tower faces.
            let eyePos=mix(vec3f(0.,1.278,.13),scene.eye.xyz,.0076);
            let distanceToWater=(eyePos.y-.82)/max(.0001,v.y);
            let waterPoint=eyePos-v*min(45.,distanceToWater);
            let t=max(0.,scene.harbor.x)*.006135923;
            let wave=waterPoint.zx*vec2f(19.,47.);
            let clarity=1.-smoothstep(2.3,12.,distanceToWater);
            let swell=ripples(wave*.32+.58*vec2f(sin(t*83.),cos(t*61.)))-.5;
            let chop=swell+.72*clarity*(ripples(wave+vec2f(cos(t*168.),sin(t*153.)))-.5);
            let a=.0026*cos(dot(waterPoint.xz,vec2f(8.,-5.))-t*138.);
            let b=-.0014*sin(dot(waterPoint.xz,vec2f(3.,12.))-t*160.);
            var foam=0.;
            var wake=0.;
            var hullMirror:vec3f=vec3f(0.);
            let watch:vec2f=(eyePos.xz-vec2f(0.,.13))/.0076;
            let at:vec2f=(waterPoint.xz-eyePos.xz)/.0076;
            // Only vessels on this bank can cross the reflected ray.
            // Kelvin arms trail by asin(1/3), with a narrower propeller wash.
            for(var lane:i32=0;lane<5;lane++){
                var k:i32=lane;
                if(lane>=3){k+=3;}
                if(at.x>0.){
                    k=lane+3;
                    if(lane>=3){k+=2;}
                }
                let route:vec4f=scene.fleet[k];
                let stern:f32=(route.y-watch.y-at.y)*sign(route.z)-.46*abs(route.z);
                let beam:f32=route.w;
                let lateral:f32=abs(route.x-watch.x-at.x+chop*beam*.22);
                if(k!=9 && stern>0. && stern<beam*27. && lateral<beam+stern*.41){
                    let offset:f32=lateral-.354*stern-.36*beam;
                    let arm:f32=exp(-abs(offset)/(.19*beam+.025*stern));
                    let churn:f32=exp(-lateral/(.36*beam+.048*stern));
                    let decay:f32=exp(-stern/(beam*8.));
                    wake+=arm*sin(offset*1.65+t*99.)*decay;
                    foam+=(.58*arm+.68*churn)*decay*(.67+.63*chop);
                }
                // Intersect the mirrored sightline with the vessel plane.
                // Break up the returns by surface slope, not by ship time.
                let proj:f32=(route.x-watch.x)/at.x;
                if(proj>.86 && proj<1.92){
                    let dir:f32=sign(route.z);
                    let height:f32=(eyePos.y-.82)/.0076*(proj-1.)+chop*13.;
                    let along:f32=(watch.y+at.y*proj-route.y)*dir+swell*13.;
                    let frac:f32=along/abs(route.z);
                    if(abs(frac)>.64){continue;}
                    let lamp:vec4f=scene.navigation[k];
                    let stripe:f32=.19+.81*smoothstep(-.28,.21,swell+chop*.61);
                    let coverage:f32=1.-smoothstep(.38,.55,abs(frac));
                    let hull:f32=exp(-abs(height-.43*beam)/(.55*beam+2.))*coverage;
                    let course:vec2f=normalize(watch-route.xy)*dir;
                    // Use the same lamp heights and stations as the mesh.
                    // The stern light is only visible in its aft sector.
                    var lights:vec3f=vec3f(0.);
                    if(k==9){
                        let fore:f32=exp(-abs(along-lamp.w)*.22-abs(height-lamp.z)*.093);
                        let aft:f32=exp(-abs(along-lamp.y)*.22-abs(height-lamp.x)*.106);
                        let work:f32=exp(-abs(height-13.)*.11)*exp(-abs(fract((along+46.)/24.)-.5)*6.);
                        lights=vec3f(.501,.488,.454)*(fore+aft)+vec3f(.71,.486,.311)*work*coverage;
                    }else if(course.y>=-.38268343){
                        let side:vec3f=mix(vec3f(.012,.813,.182),vec3f(.988,.035,.008),step(0.,course.x));
                        let atRail:f32=exp(-abs(along-lamp.y)*.31-abs(height-lamp.x)*.153);
                        let atMast:f32=exp(-abs(along-lamp.w)*.29-abs(height-lamp.z)*.107);
                        lights=side*atRail*.63+vec3f(.89,.914,1.)*atMast*.418;
                    }else{
                        lights=vec3f(.773,.756,.686)*exp(-abs(along+.5*abs(route.z))*.32-abs(height-3.76)*.153);
                    }
                    let cabin:f32=exp(-abs(along-lamp.y)*.11);
                    var suites:f32=.57;
                    if(k==2 || k==5){suites=.06+.51*cabin;}
                    if(k==9){suites=.08+.53*exp(-abs(along+52.)*.087);}
                    let warm:vec3f=vec3f(.77,.542,.276)*suites*hull;
                    let redHull:f32=step(.5,1.-min(abs(f32(k)-1.),abs(f32(k)-2.)));
                    let paint:vec3f=mix(vec3f(.048,.063,.073),vec3f(.158,.068,.024),redHull);
                    hullMirror+=stripe*mix(warm+lights,paint*hull,day);
                }
            }
            let breaker=.155+.685*clarity;
            let slope=normalize(vec3f((-8.*a-3.*b+chop*.115+.071*wake)*breaker,1.,(5.*a-12.*b+swell*.034)*breaker));
            let bounced=reflect(-v,slope);
            let tangent=bounced.zy/max(.12,abs(bounced.x));
            let coord=clamp(vec2f(.5+.25*tangent.x,2.3828*tangent.y),vec2f(.011),vec2f(.989));
            let reflectUv=vec2f(.5*(step(0.,bounced.x)+coord.x),.75+coord.y*.25);
            let bank=facadeMap(reflectUv,1.48-.58*clarity);
            // The prefiltered bank carries diffuse return, radiance and
            // inverse distance. Use a directional footprint so distant
            // windows break into vertical streaks across moving wavelets.
            let lightField:f32=1.-smoothstep(-.126,.042,scene.solar.y);
            let clock:f32=fract(scene.harbor.z/24.+.5)*24.;
            let shift:f32=1.-smoothstep(6.,13.,clock)+smoothstep(17.,21.,clock);
            // Project the cooler office cluster in the same bank frame.
            let cluster:f32=step(0.,v.x)*(1.-smoothstep(.059,.102,abs(tangent.x+.159)));
            let warm:f32=clamp(.78-.69*cluster+.15*cos(130.*tangent.x),.05,.94);
            let lamps:vec3f=mix(vec3f(.64,.809,1.),vec3f(1.,.713,.382),warm);
            let sparkle:f32=smoothstep(-.12,.28,chop+.45*swell);
            let bankMask:f32=smoothstep(.031,.242,bank.b);
            let waterGlow:f32=(.42+.58*shift)*(.48+1.245*sparkle)*bank.g;
            let wall:vec3f=lamps*lightField*waterGlow+(.23+bank.r*.53)*vec3f(.69,.821,1.)*sqrt(day);
            let reflected:vec3f=mix(mist,wall,bankMask);
            let shoreLights:f32=lightField*bankMask*(.065+.19*sparkle)*exp(-12.*abs(tangent.y));
            // Integrate the finite highlight about the reflected wave
            // normal, with the same incident spectra as the room.
            let wind:f32=ripples(wave*vec2f(1.08,1.83)+vec2f(sin(t*195.),cos(t*173.)))-.5;
            let facets:f32=wind*(.32+.68*clarity);
            let path:f32=glintPath(v,scene.solar,slope)*scene.celestial.x;
            let moonPath:f32=glintPath(v,scene.luna,slope)*scene.celestial.y;
            let glossy:f32=waterF(dot(v,slope));
            let river:vec3f=mix(vec3f(.019,.041,.077)+day*vec3f(.013,.081,.132),reflected,.093+.56*glossy);
            let glitter:vec3f=scene.solarFlux.rgb*path*2.13+silver*adaptedMoon.rgb*moonPath*1.86*night;
            // Only the grazing angle sets the horizon blend. Using sky
            // RGB as opacity erased the reflected city after sundown.
            radiance=mix(tintSky*.88,river*(.98+.44*facets+(.18+.28*clarity)*chop)+lamps*shoreLights,smoothstep(.001,.012,v.y))+glossy*glitter;
            radiance+=foam*mix(vec3f(.126,.168,.21),vec3f(.82,.87,.88),day)+hullMirror;
        }else if(i.base.r<.9){
            let lampPower=grain(vec2f(floor(uv.x/35.),7.));
            let lampHue=mix(vec3f(.44,.65,.98),vec3f(1.,.547,.205),lampPower);
            let delta=vec2f(35.*(fract(uv.x/35.)-.5),uv.y-3.7);
            let glow=1./(1.+.163*dot(delta,delta));
            radiance=vec3f(.045,.054,.072)+day*(.17+.084*ripples(uv))+lampHue*glow*(.99+.67*lampPower)*(1.-smoothstep(-.105,.02,scene.solar.y));
        }else{
            // One stable material per footprint. 1-6 Lower Manhattan glass,
            // 7-10 Brookfield Place, 11 West Street, 12-17 landmark towers,
            // 18-25 masonry, offices, wharves, Winter Garden and apartments.
            let style:i32=i32(i.base.g*255.+.5)%26;
            let seed:f32=i.base.b;
            let level:f32=uv.y;
            var glass:f32=0.;
            var granite:f32=0.;
            var brick:f32=0.;
            var residential:f32=0.;
            var tile:f32=7.;
            if(style<=6 || style==11 || style==19 || style==24 || style==25){glass=1.;tile=5.;}
            if(style>=7 && style<=10){granite=1.;tile=4.;}
            if(style==18 || style==23){brick=1.;tile=2.;}
            if(style==5 || style==6 || style==17 || style==18 || style==23 || style==25){residential=1.;}
            if(style==15 || style==20){tile=6.;}
            if(style==16 || style==22){tile=1.;}
            if(style==12 || style==13 || style==14 || style==21){tile=3.;}
            // The high part of the profile records the building's floor
            // pitch in 20 cm units. The finish selects its bay spacing.
            let floors:f32=2.8+.2*floor((i.base.g*255.+.5)/26.);
            let finishKey:f32=round(i.base.r*255.)-240.;
            let moduleWidth:f32=fract(finishKey*.382+seed*.38);
            let scaleUV:vec2f=vec2f((2.34-.72*glass+.39*brick)*(.83+.37*moduleWidth),floors);
            let phase:vec2f=uv/scaleUV;
            let foot:vec2f=clamp(vec2f(widthUV,pitch)/scaleUV,vec2f(.012),vec2f(1.));
            let aperture:vec2f=vec2f(.324+.065*moduleWidth,.248+.079*seed)+glass*vec2f(.107,.106)+granite*vec2f(.082,.025)-brick*vec2f(.069,.04);
            let mask:vec2f=mix(1.-smoothstep(aperture-foot*.5,aperture+foot*.5,abs(fract(phase)-.5)),2.*aperture,foot*foot);
            let panes:f32=mask.x*mask.y;
            let span:f32=mix(45.,mix(21.,29.,glass),max(brick,glass));
            let st:vec2f=fract(uv*vec2f(1.,-1.)/span+vec2f(seed,0.));
            let lod:f32=clamp(log2(max(1.,widthUV*107./span)),0.,2.);
            let pad:f32=(.5*exp2(lod)+.4)/128.;
            let at:vec2f=(vec2f(tile,0.)+pad+(1.-2.*pad)*st)/vec2f(8.,4.);
            let paint:vec3f=facadeMap(at,lod);
            let suiteMap:vec3f=facadeMap(at+vec2f(0.,.25),lod);
            let matte:f32=facadeMap(at+vec2f(0.,.50),lod).r;
            let clearance:f32=scene.solar.y-i.ledFlux.x;
            let sunlight:f32=smoothstep(-.038,.052,clearance);
            let skyAccess:f32=1.-.65*i.ledFlux.y;
            let cap:f32=i.ledFlux.z-level;
            let face:f32=max(0.,dot(n,scene.solar.xyz))*sunlight;
            let heightFade:f32=smoothstep(5.,245.,level);
            let mirrorRay:vec3f=reflect(-v,n);
            let glint:f32=pow(max(0.,dot(mirrorRay,scene.solar.xyz)),mix(196.,32.,matte))*sunlit*sunlight;
            let az:vec2f=mirrorRay.zy/max(.12,abs(mirrorRay.x));
            let envUV:vec2f=clamp(vec2f(.5+.25*az.x,2.3828*az.y),vec2f(.011),vec2f(.989));
            let farBank:vec3f=facadeMap(vec2f(.5*(step(0.,mirrorRay.x)+envUV.x),.75+envUV.y*.25),1.+matte);
            let occlusion:f32=smoothstep(.024,.24,farBank.b)*(1.-smoothstep(.05,.42,az.y));
            let skyFacing:f32=smoothstep(-.96,.9,mirrorRay.z+.35*mirrorRay.y);
            let cool:vec3f=mix(vec3f(.206,.339,.447),tintSky,.18+.64*skyFacing);
            let paneSky:vec3f=mix(vec3f(.027,.055,.098),cool,sqrt(day));
            let skyline:vec3f=mix(vec3f(.11,.082,.066)*farBank.g,vec3f(.53,.63,.715)*(.24+.81*farBank.r),sqrt(day));
            let reflection:vec3f=mix(paneSky,skyline,occlusion*.74)*(.74+.31*heightFade+.22*face)+glint*copper;
            let limestone:vec3f=mix(vec3f(.51,.488,.449),vec3f(.84,.755,.614),seed);
            let fired:vec3f=mix(vec3f(.395,.194,.125),vec3f(.787,.479,.316),seed);
            let masonry:vec3f=mix(mix(limestone,vec3f(.751,.646,.491),granite),fired,brick);
            let sunTint:vec3f=mix(vec3f(1.,.97,.903),copper,gold);
            let solid:vec3f=masonry*(.067+sqrt(day)*(.349+.147*abs(n.x)+.084*heightFade)+sunTint*face*sunlit*.713);
            let lintel:vec3f=mix(solid,reflection,.27*glass);
            let glazing:vec3f=reflection*(.48+.48*glass+.3*granite);
            // Recessed punched openings, vertical piers, and the metallic
            // or stone spandrels between rows of windows have different
            // responses at grazing incidence.
            let recessed:f32=(1.-glass)*(.59+.25*brick-.23*granite);
            let panel:f32=grain(vec2f(floor(uv.x/4.3),seed*89.));
            let shade:f32=.43+.43*abs(n.x)+.16*heightFade+.24*face;
            let facet:f32=.58+.43*skyFacing+.18*seed;
            let shadow:f32=mix(shade,facet,glass)*skyAccess;
            let metal:vec3f=vec3f(.79,.806,.815)*(.32+.52*face)*sqrt(day);
            let pier:vec3f=mix(lintel,metal,.18+.58*glass);
            let band:f32=smoothstep(.41,.49,abs(fract(phase.y)-.5))*(1.-foot.y);
            let skin:vec3f=glazing*(1.-.68*recessed);
            var wall:vec3f=mix(pier,skin,panes);
            wall*=shadow*(.661+.52*paint.g+.171*panel)*(1.-.25*band);
            // Reflect the opposite bank at the foot of each curtain wall.
            let revealSky:f32=smoothstep(.04,.93,level/max(1.,i.ledFlux.z));
            let reflectedHorizon:f32=mix(.48,1.12,revealSky);
            wall*=mix(1.,reflectedHorizon,glass*(1.-granite));
            wall+=sqrt(day)*skyAccess*vec3f(.052,.066,.081)*(1.-heightFade);
            wall+=glass*sqrt(day)*(.31+.69*revealSky)*vec3f(.042,.072,.105);
            // Stable runs of luminaires along shared floors. Integrate
            // unresolved suites so a pan does not sparkle at the horizon.
            let row:f32=floor(phase.y);
            let floorKey:f32=grain(vec2f(row,17.+seed*127.));
            let suite:f32=grain(vec2f(floor(uv.x/(15.-8.*residential))+seed*128.,row));
            let clock:f32=fract(scene.harbor.z/24.+.5)*24.;
            let bay:f32=grain(vec2f(floor(uv.x/3.4),row)+seed*56.);
            // Some continuous services remain staffed overnight. Smooth
            // the transition at the edges of each bank of office windows.
            let service:f32=smoothstep(.846,.94,suite)*(.79-.37*residential);
            let stop:f32=mix(6.3+5.4*floorKey+1.42*suite,8.4+5.1*suite,residential);
            let wakeUp:f32=mix(17.7+2.7*floorKey,17.+3.1*suite,residential);
            let occupied:f32=1.-smoothstep(stop,stop+.45,clock)+smoothstep(wakeUp,wakeUp+.45,clock);
            let on:f32=mix(.072+.16*suite,.878,max(occupied,service));
            let detail:f32=1.-smoothstep(1.3,6.9,pitch);
            let occupiedBay:f32=smoothstep(.318,.792,.59*bay+.41*suite);
            let blinds:f32=mix(.34+.19*suite,.021+.145*floorKey+.123*suite+.22*suiteMap.g+.75*occupiedBay,detail);
            let bulb:vec3f=mix(vec3f(1.,.797,.534),vec3f(.762,.883,1.),.22+.78*seed);
            let lamps:vec3f=mix(bulb,vec3f(1.,.706,.385),residential);
            let visible:f32=(.056+panes)*(.79+glass*.07+granite*.21+.39*brick+.27*seed);
            let corridor:f32=1.-smoothstep(4.,24.,level);
            let dusk:f32=1.-smoothstep(-.126,.042,scene.solar.y);
            let room:f32=(.58+.56*abs(n.x))*(.75+.34*seed);
            // Cluster adjacent suites by tenancy. Recessed glass catches
            // less light at the head of each opening than at its sill.
            let reach:f32=(1.-foot.y)*detail;
            let recess:f32=smoothstep(.54,.93,fract(phase.y))*reach;
            let tenant:f32=grain(vec2f(floor(row/3.),seed*91.));
            let watts:f32=dusk*on*blinds*visible*room*(.72+.78*tenant);
            let mullion:f32=1.-smoothstep(.04,.22+foot.x*.5,abs(fract(phase.x*.25)-.5)*4.);
            let glassTone:vec3f=mix(vec3f(.74,.903,1.08),vec3f(.956,1.018,.912),moduleWidth);
            wall*=mix(vec3f(1.),glassTone,glass);
            wall*=1.-.43*recessed*recess*panes-.26*mullion*(1.-foot.x);
            if(style==17){wall*=1.+.19*sin(.69*uv.x+sin(.071*level)*2.);}
            if(style==2 || style==4 || style==15){
                let truss:f32=1.-smoothstep(.12,.52+.4*widthUV,abs(fract(uv.x/9.)-.5)*9.);
                wall+=truss*vec3f(.162,.154,.147)*(.19+.81*day);
            }
            // Skylight in groups of recessed windows. The warm material
            // between windows and the sky in their panes change separately.
            let reveal:f32=step(.5,brick+residential+.56*(1.-glass-granite));
            let bayGlass:f32=detail*(.34+.66*bay)*panes*reveal;
            wall+=sqrt(day)*(.64*cool-wall)*bayGlass;
            wall*=1.+detail*(.365*bay+.19*floorKey-.28)*(1.-.63*glass);
            wall+=mix(lamps,vec3f(1.,.81,.56),.55*suite)*watts;
            wall+=vec3f(1.,.696,.374)*dusk*corridor*(.07+.49*bay*panes);
            // Ribbon windows and architectural lighting are attached to
            // the roof or setbacks. They do not blink with the aviation lamps.
            let attic:f32=1.-smoothstep(1.3,3.8,abs(cap-1.7));
            let fascia:f32=1.-smoothstep(2.,9.,abs(cap-5.));
            if(style>=18 && style!=24){
                let trim:vec3f=mix(vec3f(1.,.718,.404),vec3f(.797,.91,1.),glass);
                wall=mix(wall,solid*(.56+.44*face),.66*attic);
                wall+=trim*dusk*fascia*(.032+.15*smoothstep(.54,.94,seed));
            }
            // The financial centre uses warm stone piers, lit eaves and
            // deep bronze glazing. West Street faces the river in silver.
            if(style>=7 && style<=10){
                let seaLight:f32=smoothstep(-.83,.92,n.x-.65*n.z);
                wall*=mix(vec3f(.73,.72,.701),vec3f(1.31,1.22,1.05),seaLight);
                wall+=dusk*vec3f(.93,.781,.562)*(.228*panes+.62*attic);
            }
            if(style==11){
                wall+=vec3f(1.,.808,.494)*sunlit*sunlight*(.1+.53*glint);
                wall+=dusk*vec3f(1.,.892,.712)*(.149+.261*panes+.44*attic);
            }
            // The octagonal tower's podium, mechanical floors, parapet,
            // communications ring and spire have independent finishes.
            if(style==1){
                let diagonal:f32=smoothstep(.01,.036,n.y);
                wall*=mix(vec3f(.94,1.01,1.06),vec3f(.439,.555,.67),diagonal);
                let belt:f32=min(abs(level-195.),abs(level-391.));
                let liner:f32=1.-smoothstep(5.,7.5,belt);
                let deck:f32=1.-smoothstep(3.,5.,abs(level-416.));
                wall=mix(wall,vec3f(.036,.069,.11)+day*reflection*.54,liner*.93);
                wall+=vec3f(.84,.94,1.)*dusk*(.068+.81*deck+.47*smoothstep(422.,428.,level));
                if(level<57.){wall=vec3f(.505,.645,.738)*(.39+.5*day);}
                if(level>=429.25){
                    let mast:f32=step(442.,level);
                    let rimLight:f32=smoothstep(.58,.98,cos(level*1.62));
                    let steel:vec3f=mix(vec3f(.085,.118,.153),vec3f(.365,.41,.476),day);
                    wall=steel+dusk*(vec3f(.237,.508,1.)*(mast*1.23+rimLight*.55));
                }
            }
            // Copper roofs and stone crowns are opaque even at night.
            if((style==7 && level>163.) || (style==8 && level>180.5) || (style==9 && level>205.) || (style==10 && level>143.) || (style==12 && level>247.5)){
                wall=vec3f(.216,.389,.332)*(.168+.56*sqrt(day)+.52*face*sunlit+.21*n.y);
                if(style==12){wall+=vec3f(.144,.326,.245)*dusk*(.68+.39*abs(n.x));}
            }
            if(style==13 && level>226.){
                let lantern:f32=1.-smoothstep(2.7,5.5,abs(level-256.));
                wall=mix(vec3f(.91,.762,.568),vec3f(.704,.764,.836),step(262.,level))*(.17+.49*day+.36*face*sunlit+.24*dusk+.75*dusk*lantern);
            }
            if((style==2 && level>319.) || (style==3 && level>294.) || (style==4 && level>221.) || (style==11 && level>215. && level<220.)){
                wall+=dusk*vec3f(.62,.746,.873);
            }
            // Fade the glass into the surrounding air without filling
            // shadowed alleys with the full horizon colour.
            let fog:f32=1.-exp(-length(p-scene.eye.xyz)*(.003+.0016*day));
            radiance=mix(mix(wall,solid*.74,step(.995,n.y)),tintSky,fog);
        }
        // Scattered light above the two banks fades with elevation.
        // Limit the path by the depth of the first visible surface.
        if(night>.001 && v.y<.04){
            let urban:f32=.36+.64*step(0.,v.x);
            let distanceFog:f32=smoothstep(4.,35.,length(p-scene.eye.xyz));
            let skyGlow:f32=exp(-11.*abs(v.y+.012))*distanceFog*urban;
            radiance+=vec3f(.109,.073,.055)*night*skyGlow;
        }
        // Tribute in Light, Battery Parking Garage roof (40.707310,
        // -74.014347). Use the Lower Manhattan sightline and scale, then
        // clip each column against the depth of the actual visible face.
        if(scene.harbor.y>0. && v.x>.05){
            let eyePos=mix(vec3f(0.,1.278,.13),scene.eye.xyz,.0076);
            for(var k=0;k<2;k++){
                let delta=vec2f(-17.51996,-5.08428)+(2.*f32(k)-1.)*vec2f(-.06156,.11876)-eyePos.xz;
                let along=dot(delta,-v.xz)/max(.00001,dot(v.xz,v.xz));
                let across=length(delta+v.xz*along);
                let height=eyePos.y-v.y*along-1.015;
                if(height>0. && along<length(p-scene.eye.xyz)){
                    let radius=.0556+.009*height;
                    let core=1.-smoothstep(.48,1.32,across/radius);
                    let scatter=.21*exp(-.57*across/radius);
                    radiance+=vec3f(.446,.57,.74)*(.85*core+scatter)*scene.harbor.y*exp(-height*.148);
                }
            }
        }
        let fresnel:f32=.043+.93*pow(1.-min(1.,abs(v.x)),5.);
        var roomMirror:vec3f=vec3f(.014,.019,.029);
        if(era==10){
            // Trace back to the real side window, then intersect the
            // reflected interior ray with the ceiling and the opposite wall.
            let paneX:f32=1.755*sign(-v.x);
            let paneHit:vec3f=scene.eye.xyz-v*((paneX-scene.eye.x)/(-v.x+.000001));
            let backRay:vec3f=vec3f(v.x,-v.y,-v.z);
            let run:f32=(2.035-paneHit.y)/max(.001,backRay.y);
            let topHit:vec3f=paneHit+run*backRay;
            let edgeDist:f32=min(abs(abs(topHit.x)-1.713),abs(topHit.z-1.243));
            let edgeMask:f32=step(.001,backRay.y)*step(abs(topHit.x),1.735)*step(abs(topHit.z+.19),1.45);
            let band:f32=edgeMask*exp(-edgeDist*72.);
            let glow:f32=.021+.046*houseLamp.w+.029*day;
            roomMirror=vec3f(.78,.85,1.)*glow+band*(.22*houseLamp.w*houseLamp.rgb+.14*scene.effects.w*diffuser(0.,.5+.28*topHit.x));
        }
        return vec4f(radiance*(1.-.64*fresnel)+roomMirror*fresnel,1.);
    }
    if m==52 {
        let materialId=i32(i.base.b*255.+.5);
        // The Parlor atlas contains material samples, never a room projection.
        if(era==6){
            let f:i32=materialId;
            var st:vec2f=p.xy;
            if(abs(n.x)>.6){st=p.zy;}
            if(abs(n.y)>.6){st=p.xz;}
            var tile:vec2f=fract(st*vec2f(.84,-.64));
            if(f==171){tile=fract(st*vec2f(1.55,-1.113));}
            if(f==172){tile=fract(st*.397);}
            let island:vec2f=(1.+510.*tile)/vec2f(2048.,1024.);
            let detail:vec3f=tex(plate,vec2f(.75,.5)+island);
            let local:vec2f=(1.+510.*clamp(uv,vec2f(0.),vec2f(1.)))/vec2f(2048.,1024.);
            var paint:vec3f=tex(plate,vec2f(.5,0.)+island)*vec3f(.93,.71,.57);
            var polish:f32=.31+.35*detail.b;
            var reflectance:vec3f=vec3f(.039);
            var glow:vec3f=vec3f(0.);
            let micro:f32=(grain(floor(st*370.))-.5)*(1.-smoothstep(.001,.007,pixelWidth));
            if(f==171){
                paint=tex(plate,island)*vec3f(1.07,1.042,.91);
                polish=.58+.39*detail.r;
                reflectance=vec3f(.009);
            }else if(f==172){
                paint=tex(plate,vec2f(.25,0.)+island)*vec3f(.73,.56,.47);
                polish=.34+.44*detail.g;
            }else if(f==173){
                paint=tex(plate,vec2f(0.,.5)+local*vec2f(2.,1.))*(.89+.14*micro);
                polish=.974;
                reflectance=vec3f(.004);
            }else if(f==174){
                paint=tex(plate,vec2f(.75,0.)+local);
                polish=.69;
                reflectance=vec3f(.015);
            }else if(f==145 || f==175 || f==176){
                let offset:f32=step(175.5,f32(f));
                paint=tex(plate,vec2f(.5,.5+.25*offset)+local*vec2f(1.,.5));
                polish=.54;
            }else if(f==177 || f==181){
                paint=vec3f(.255,.116,.077)*(.93+.122*micro+.25*detail.r);
                if(f==181){paint=vec3f(.35,.246,.113)*(.93+.22*micro);}
                polish=.78;
            }else if(f==178 || f==182){
                let light:vec3f=skylight*(.41+.36*max(0.,p.y-.45))+.006;
                let sash:vec2f=abs(fract((p.xy-vec2f(2.13,1.68))/vec2f(.329,.636)+.5)-.5);
                let bars:f32=smoothstep(.02,.097,min(sash.x,sash.y));
                paint=vec3f(.71,.611,.45);
                glow=light*(.16+.68*bars)*(.62+.35*abs(n.z)+.07*micro);
                polish=.92;
            }else if(f==185){
                let axis:vec3f=normalize(p-vec3f(2.597,1.089,-1.806));
                let atlas:vec2f=vec2f(atan2(axis.x,axis.z),asin(clamp(axis.y,-1.,1.)))*3.81971863;
                let cell:vec2f=abs(fract(atlas+.5)-.5);
                let score:f32=(1.-smoothstep(.014,.048,min(cell.x,cell.y)))*(1.-smoothstep(.003,.009,pixelWidth));
                paint=mix(vec3f(.715,.473,.24),vec3f(.267,.164,.083),smoothstep(.27,.64,uv.x))*(1.-.24*score+.06*micro);
                polish=.43;
            }else if(f==186){
                paint=vec3f(.067,.048,.032);
                polish=.71;
            }else if(f==187){
                paint=vec3f(.37,.146,.021);
                glow=houseLamp.w*houseLamp.rgb*mix(vec3f(4.8,1.6,.26),vec3f(1.71,.24,.013),uv.y);
            }else if(f==179 || f==195){
                paint=vec3f(.78,.676,.535)*(.987+.037*micro);
                polish=.9;
            }else if(f==198 || f==216){
                reflectance=vec3f(.79,.478,.168);
                paint=vec3f(.42,.296,.123);
                polish=.294+.056*micro;
            }else if(f==190 || f==200 || f==188){
                paint=vec3f(.96,.853,.697);
                glow=houseLamp.w*houseLamp.rgb*vec3f(4.63,3.38,1.69)*(.87+.13*abs(n.y));
            }else if(f==217){
                paint=vec3f(.41,.283,.119);
                polish=.28;
                reflectance=vec3f(.64,.319,.11);
            }else if(f==218 || f==252){
                paint=vec3f(.184,.276,.076)*(.83+.4*max(n.y,0.)+.18*micro);
            }else if(f==193){
                let binding:f32=grain(vec2f(floor(uv.x),27.));
                paint=mix(vec3f(.145,.17,.09),vec3f(.38,.092,.041),binding);
                if(abs(abs(uv.y-.5)-.377)<.016){paint=vec3f(.75,.54,.22);}
            }else if(f==255){
                polish=.26;
                let footprint:vec2f=abs(vec2f(abs(p.x)-.345,p.z+1.607))-vec2f(.205,.152);
                paint*=.47+.53*smoothstep(-.021,.082,max(footprint.x,footprint.y));
            }
            let energy:vec4f=i.transport*i.transport;
            let flux:vec4f=energy/max(vec4f(.02),1.-energy);
            let practical:vec3f=houseLamp.rgb*houseLamp.w;
            let incident:vec3f=practical*(2.6*flux.x/(.85+flux.x))+skylight*min(1.5,1.61*flux.y)+windowSun;
            let lamps:f32=lamp(vec3f(-1.594,2.707,-2.438)-p,n,v,polish).y+
                lamp(vec3f(0.,2.81,.02)-p,n,v,polish).y+
                lamp(vec3f(2.501,1.331,.493)-p,n,v,polish).y;
            let sheen:vec3f=reflectance*practical*min(2.4,lamps)*min(1.,flux.x*4.);
            let radiance:vec3f=paint*paint*incident*accessibility(p,n,era,f)*(.86+.57*fieldDiffuse(p,n,0.))+sheen+glow
                +reflectance*(1.-polish)*min(1.,flux.x*2.)*practical*
                    reflectedField(p,probeDirection(reflect(-v,n)),0.,polish)
                +reflectance*fixtureImage(p,reflect(-v,n),polish)*min(1.,flux.x*2.);
            return vec4f(sqrt(radiance/(1.+radiance*.76)),1.);
        }
        if era==10 && materialId>=151 && materialId<=170 {
            var table=stillTable(i,p,v,n,uv,materialId,skylight,windowSun,pixelWidth);
            // Clear crystal, liquid and marble pick up the actual surrounding
            // light. The direct flame and moving screen are evaluated in stillTable.
            if (materialId==165) {
                let tableUV=probeDirection(reflect(-v,n));
                let roughTable=.12+.05*step(.5,1.-abs(f32(materialId)-159.));
                let glassF=.041+.959*pow(1.-clamp(abs(dot(v,n)),0.,1.),5.);
                table+=glassF*(.69*reflectedField(p,tableUV,0.,roughTable)*tint*houseLamp.w
                    +.53*reflectedField(p,tableUV,1.,roughTable)*skylight
                    +.026*reflectedField(p,tableUV,4.,roughTable)*scene.wick.w*scene.wax.yzw);
            }
            if(!polished){table=tableOptics(i,p,v,n,materialId,table,skylight,windowSun);}
            if(polished){
                // Reflect the indexed scene across marble or spun brass.
                // Intersect with the ray to the mirrored eye so the result
                // lies on the physical plane even at a grazing angle.
                // Clip at the actual elliptical boundary, preserving depth
                // order among overlapping petals, stems and glass facets.
                let h:f32=max(.0,p.y-mirrorY);
                let above:f32=scene.eye.y-mirrorY;
                let hit:vec3f=mix(p,observer,h/max(.001,above+h));
                let onTray:bool=length(hit.xz-vec2f(.268,-.757))<.154;
                if(above<=.0 || length((hit.xz-vec2f(0.,-.765))/vec2f(.495,.273))>=1.){discard;}
                let grazing:f32=pow(1.-abs(normalize(scene.eye.xyz-hit).y),5.);
                var f0:vec3f=vec3f(.049);
                var stone:vec3f=nero(hit);
                if(onTray){f0=vec3f(.31,.152,.047);stone=vec3f(.061,.026,.009);}
                let reflectance:vec3f=mix(f0,vec3f(1.),grazing);
                let fill:vec3f=houseLamp.rgb*houseLamp.w*.58+skylight*.41+.012;
                let coverage:f32=.82/(1.+h*5.);
                table=shadowOnStone(hit.xz)*(stone*fill+reflectance*min(vec3f(4.),table)*coverage);
                // Reproject at the reflecting plane, not the virtual image.
                let seatRay:vec3f=normalize(scene.eye.xyz-hit);
                var surfaceId:i32=159;
                if(onTray){surfaceId=168;}
                table=tableOptics(i,hit,seatRay,vec3f(0.,1.,0.),surfaceId,table,skylight,windowSun);
            }
            return vec4f(sqrt(max(vec3f(0.),table)/(1.+table*.73)),1.);
        }

        // Untagged joinery has an unlit, object-space base colour.
        // Paintings, scanned upholstery and trim sample their own islands.
        var photo:vec3f=vec3f(.364,.228,.139)*(.89+.2*ripples(vec2f(p.x+p.z,p.y)*vec2f(55.,4.)));
        // Only the canvas uses the source artwork. The surrounding wood
        // and wall have their own unlit materials and receive scene light.
        if(materialId==222){photo=tex(plate,uv);}
        let viewRay=p-observer;
        var contact=1.;
        if abs(p.y-.722)<.002 && scene.feet.x>0. {
            let floorHit=p.xz-vec2f(0.,cabinetZ());
            let c=cos(scene.eye.w);let s=sin(scene.eye.w);
            let pos=abs(mat2x2f(vec2f(c,s),vec2f(-s,c))*floorHit-vec2f(0.,scene.feet.y));
            let toe=max(vec2f(abs(pos.x-scene.feet.x)-scene.feet.z,pos.y-scene.feet.w),vec2f(0.));
            let hull=max(pos-vec2f(scene.feet.x+scene.feet.z,scene.feet.w),vec2f(0.));
            contact=(1.-.68*blob(hull*12.))*(1.-.92*blob(toe*74.));
        }
        if(scene.rack.w>.0 && scene.rack.y<1. && abs(scene.rack.x)>2. && p.y<.10){
            let planar:vec2f=p.xz-scene.rack.xz;
            let localRack:vec2f=abs(mix(vec2f(planar.x*sign(scene.rack.x),planar.y),planar.yx,step(.86,scene.rack.w))-vec2f(.169,0.));
            let foot:vec2f=abs(localRack-vec2f(.147,scene.rack.w*.5-.085));
            let footprint:vec2f=max(localRack-vec2f(.20,scene.rack.w*.5-.025),vec2f(0.));
            contact*=(1.-.60*blob(footprint*8.))*(1.-.92*blob(foot*29.));
        }
        // Nyquist fade for baked yarn and cane. UV measures material repeats.
        let yarn=abs(i.base.b-.235)<.002;
        let cane=abs(i.base.b-.196)<.002;
        if yarn || cane {
            let q=fract(uv);
            let footprintUV=clamp(widthUV*.28,.001,.065);
            var fibre=vec3f(0.);
            for(var j=0;j<4;j++){
                let screenTap=(du*(f32(j%2)-.5)+dv*(f32(j/2)-.5))*.5;
                let d=select(vec2f(f32(j%2)-.5,f32(j/2)-.5)*2.*footprintUV,screenTap,yarn);
                if yarn {fibre+=vec3f(swatch(q+d,vec2f(0.)))*.25;}
                else {fibre+=tex(painting,vec2f(.001)+fract(q+d)*.998)*.25;}
            }
            // The bake is six courses high. Align dye changes to chain
            // spaces, with one row of interlocking scallops at each change.
            // A grazing fold stretches one axis without erasing the resolved
            // stitches along the other. Filter over the real pixel footprint.
            let yarnArea=sqrt(abs(du.x*dv.y-du.y*dv.x));
            let fine:f32=1.-smoothstep(.026,.173,select(widthUV,yarnArea,yarn));
            if(yarn){
                let row:f32=uv.y*6.+.081*cos(uv.x*25.13274);
                let band:f32=fract((row+.14)/12.);
                let feather:f32=clamp(widthUV*.27,.005,.06);
                let cream:f32=1.-smoothstep(.125-feather,.125+feather,abs(band-.29167));
                let rust:f32=1.-smoothstep(.125-feather,.125+feather,abs(band-.54167));
                let tan:f32=1.-smoothstep(.125-feather,.125+feather,abs(band-.79167));
                let dye:vec3f=mix(mix(mix(vec3f(.289,.148,.061),vec3f(.684,.293,.096),rust),vec3f(.634,.416,.207),tan),vec3f(.899,.756,.548),cream);
                let crease:f32=abs(fract(row)-.5);
                let loft:f32=1.-.093*fine*smoothstep(.26,.498,crease);
                photo=dye*loft*(1.+fine*(fibre.r-.54)*1.17);
            }else{
                let panel:vec2f=clamp(uv/vec2f(8.,7.5),vec2f(0.),vec2f(1.));
                let border:vec2f=min(panel,1.-panel);
                let inset=smoothstep(0.,.081,min(border.x,border.y));
                photo=vec3f(.456,.283,.121)*(.53+.47*inset)*(1.+fine*(fibre.r-.41)*1.11);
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
        if rug && era!=5 {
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

        }
        if abs(i.base.b-.494)<.002 {
            // The original den has slubbed, cinnamon and ochre checked
            // canvas. Keep yarn pitch independent from the check repeat.
            let ink=1.-smoothstep(.008,.033,widthUV);
            let sett=uv*vec2f(9.2,12.4);
            let warp=grain(floor(vec2f(sett.x*4.,uv.y*2.)));
            let weft=grain(floor(vec2f(uv.x*2.,sett.y*4.)));
            let bands=abs(fract(sett+.014*vec2f(weft,warp))-.5);
            let aa=clamp(5.*widthUV,.012,.24);
            let stripe=1.-smoothstep(vec2f(.122-aa),vec2f(.122+aa),bands);
            let flax=1.-smoothstep(vec2f(.013),vec2f(.039+aa),abs(bands-.217));
            let weaveMask=.54*stripe.x+.46*stripe.y;
            let ground=mix(vec3f(.512,.316,.161),vec3f(.26,.128,.07),ink*weaveMask);
            let canvas=ground*(.79+.21*(warp+weft))+.077*ink*(flax.x+flax.y);
            let damask=cos(61.*uv.x+1.7*sin(31.*uv.y))*cos(31.*uv.y);
            let satin=vec3f(.313,.182,.096)*(1.+.13*ink*damask);
            let nap=pow(1.-clamp(abs(dot(n,v)),0.,1.),2.);
            let velvet=vec3f(.343,.046,.052)+vec3f(.163,.063,.053)*nap;
            let grainFade=1.-smoothstep(.0007,.0025,widthUV);
            let weaveY=cos(uv.y*3141.59);
            let weaveX=cos(uv.x*3696.);
            let slub=grain(floor(uv*vec2f(294.,48.)))-.5;
            let yarn=1.+grainFade*(.055*weaveX+.073*weaveY+.074*slub)+.067*nap;
            let fall=.47+.53*max(0.,dot(n,normalize(vec3f(-.35,.18,.92))));
            let drape=mix(mix(canvas,satin,1.-step(.5,abs(f32(era)-6.))),velvet,step(8.5,f32(era)));
            let valley=clamp((p.z+2.601)*8.+.53,.07,1.);
            let pleat=mix(1.,.63+.41*valley,1.-step(.5,abs(f32(era)-5.)));
            photo=drape*yarn*fall*pleat;
            if(era==5){
                let bark:vec3f=denRepeat(vec2f(258.,258.),vec2f(115.,107.),vec2f(uv.x*.474,p.y*1.046));
                photo=mix(photo,bark*yarn*vec3f(1.24,1.321,1.376)*(.77+.23*fall),.61);
            }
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
                // Heathered wool with a pressed nap at the table plinth.
                let woolUV:vec2f=p.xz*vec2f(11.,8.);
                let mottling:f32=.14*ripples(woolUV)+.096*ripples(woolUV*3.8);
                let fleck:f32=.17*(ripples(woolUV*15.)-.5)+.26*(grain(floor(woolUV*36.))-.5)*(1.-smoothstep(.002,.007,pixelWidth));
                let clothTone:vec3f=mix(vec3f(.312,.283,.271),vec3f(.538,.471,.402),mottling*3.2+.22);
                let radius0:f32=length((p.xz-vec2f(0.,-.776))/vec2f(.553,.268));
                let skirt:f32=.32+.68*smoothstep(.77,1.22,radius0);
                photo=clothTone*(.92+fleck)*mix(1.,skirt,.43)*(1.-.28*shadow-.12*table);
            }
        }
        let paths=i.transport*i.transport;
        var indirect=paths/max(vec4f(.02),1.-paths);
        var brightness=clamp(.59+1.06*paths.x,.55,1.27);
        // Traced mesh transport is invariant under a change of seat.
        brightness=.067+2.14*indirect.x/(.78+indirect.x);
        // Reconstruct the rear finishes at architectural scale. The old
        // room charts included a second photograph of each pendant light.
        let rearCode=i.base.b*255.;
        if(abs(rearCode-191.)<.25 || abs(rearCode-192.)<.25 ||
           (era==5 && p.x>3.049 && p.z>1.4 && rearCode<.1)){
            let lumber=p.xy+p.z*vec2f(.34,.7);
            let board=floor(lumber.x*4.1);
            let streak=grain(vec2f(board,2.));
            let whorl=.015*sin(lumber.y*3.+streak*21.)+.002*sin(lumber.y*13.);
            let rings=sin(281.*(lumber.x+whorl)+sin(lumber.x*111.));
            let seam=min(fract(lumber.x*4.1),1.-fract(lumber.x*4.1));
            let ridge=.68+.32*smoothstep(.002,.022,seam);
            let grainTint=grain(floor(lumber*vec2f(557.,59.)))-.5;
            let timberTone=(.77+.29*streak+.066*rings+.19*grainTint);
            let walnut=vec3f(.441,.241,.116)*timberTone;
            let edgeFade=select(1.,smoothstep(1.4,1.68,p.z)*.78+.22,era==5 && p.x>3.049);
            photo=walnut*ridge*edgeFade*(.73+.27*smoothstep(.13,.72,p.y));
            if(era==6 && rearCode<191.5){
                let motif=abs(fract(p.xy*vec2f(.76,.67))*2.-1.);
                photo=tex(plate,(vec2f(307.,114.)+motif*vec2f(22.,24.))/vec2f(630.,315.));
            }
            if(era==7 && rearCode<191.5){photo=vec3f(.412,.312,.248)*(.89+.17*grainTint+.13*streak);}
            if(era==8 || era==9){
                let inset=1.-step(191.5,rearCode);
                let trim=mix(vec3f(.286,.192,.111),vec3f(.475,.237,.109),step(8.5,f32(era)));
                let cloth=mix(vec3f(.118,.123,.14),vec3f(.272,.107,.081),step(8.5,f32(era)));
                photo=mix(trim,cloth,inset)*timberTone;
            }
        }
        if(era==5 && p.y>3.199 && rearCode<.5){
            let stipple=grain(floor(p.xz*287.))-.5;
            photo=vec3f(.447,.326,.223)*(.95+.16*stipple);
        }
        if(abs(rearCode-193.)<.25){
            let seed=floor(uv.x*.5);
            let tone=grain(vec2f(seed,12.));
            let size=.16+.22*grain(vec2f(seed,17.));
            let leather=mix(vec3f(.154,.132,.093),vec3f(.441,.213,.097),tone);
            let cloth=mix(leather,vec3f(.26,.274,.167),step(.73,tone));
            let head=abs(uv.y-size);
            let ruling=1.-smoothstep(.003,.008+pixelWidth,abs(head-.079));
            let foil=(1.-smoothstep(.031,.055,head))*grain(floor(vec2f(uv.x*7.,uv.y*65.)));
            let spine=pow(max(0.,select(-n.z,-n.x,era==5)),3.);
            photo=mix(cloth,vec3f(.746,.558,.312),.83*max(ruling,foil))*(.41+.59*spine);
        }
        // Solid panelling behind the den's floor lamp and fern. The
        // original artwork contains the same lamp at a different depth.
        if(era==5 && p.x< -3.799 && p.z> -1.82 && p.z<.31 && rearCode<.5){
            let stave=p.z*4.8;
            let ridge=smoothstep(.0,.022,abs(fract(stave)-.5));
            let fibres=.97+.073*sin(stave*56.+1.9*sin(3.*p.y))+.14*grain(floor(p.zy*vec2f(398.,57.)));
            photo=vec3f(.36,.186,.089)*fibres*(.52+.48*ridge);
        }
        // Dedicated speaker materials. No colour or reflections are copied
        // from the photographed baffle. All source vectors are world-space.
        let finish=i32(i.base.b*255.+.5);
        let surfaceOptics:vec4f=roomFinish(finish);
        let bodyShare:vec3f=bodyReturn(surfaceOptics,dot(n,v));
        if(era==10 && (finish==105 || finish==223)){
            // Nap changes direction in the folds and catches window light.
            let accent:f32=step(222.5,f32(finish));
            let wool:f32=step(.5,accent)*step(p.x,-.53)*step(p.y,.968)*step(p.z,-.054);
            let hem:f32=1.-smoothstep(.008,.019,abs(abs(uv.y-.5)-.454));
            let warp:f32=cos(uv.x*319.)*cos(uv.y*689.)*(1.-smoothstep(.001,.004,pixelWidth));
            let shade:vec3f=mix(mix(vec3f(.115,.144,.204),vec3f(.294,.112,.206),accent),
                vec3f(.498,.381,.29)*(.97+.23*hem+.154*warp),wool);
            let velvet:vec2f=vec2f(p.x+.66*p.z,p.y+.54*p.z-.21*p.x);
            let nap:f32=ripples(velvet*66.)-.5;
            let tow:f32=ripples(velvet*vec2f(181.,33.))-.5;
            let detail:f32=1.-smoothstep(.0009,.005,pixelWidth);
            let fuzz:f32=(grain(floor(velvet*725.))-.5)*detail;
            let grazing:f32=pow(1.-clamp(abs(dot(n,v)),0.,1.),2.5);
            let direction:f32=.92+.09*n.y+.16*nap+.135*tow+.24*fuzz;
            let join:f32=min(abs(abs(p.x)-.425),abs(abs(p.x)-1.275));
            let seam:f32=1.-.39*exp(-join*84.)*smoothstep(.36,.53,p.z);
            photo=shade*direction*seam+vec3f(.091,.105,.134)*grazing;
        }
        // Metre-scale finishes for the architectural shell. Neither the
        // sample coordinates nor the irradiance depend on camera position.
        // Native, display-only streams pass through a browser filter.
        // Only admit its edge bands outside the real aperture. Use the
        // moving eye here so nothing shines through a foreground object.
        var spillMask=0.;
        if !hasPicture && scene.media.z>.5 && scene.media.w>.5 && era==10 && viewRay.z<0. && abs(scene.eye.w)<.14 {
            let size=vec2f(scene.panelBox.w,-scene.panelBox.w*scene.aperture.x/scene.aperture.y);
            let center=scene.panelBox.xyz+vec3f(0.,.722,cabinetZ());
            let pos=scene.eye.xyz+viewRay*((center.z-scene.eye.z)/viewRay.z);
            let border=abs((pos.xy-center.xy)/size)-.5;
            let outer=1.-smoothstep(.56,.627,max(border.y,border.x*.91));
            spillMask=outer*smoothstep(.001,.021,max(border.x,border.y))*sqrt(scene.effects.w);
        }
        var bounce=vec4f(0.);
        if scene.media.w>.5 && scene.stripBox.z>0. && !cinema && !crt &&
            (hasPicture || spillMask>0.) && (finish==0 || (finish>=195 && finish<=200) || finish>=220) {
            bounce=wallBounce(p,n,cs,sn,hasPicture,i.edgeLight);
        }
        // Screen exposure is independent of room lighting and the
        // perimeter diffusers. Account for the active picture area.
        var panelArea=scene.panelBox.w*scene.panelBox.w*scene.aperture.x/max(.001,-scene.aperture.y);
        var refArea=1.1097;
        if(era==10){refArea=1.5698;}
        var pictureLight=i.screenFlux.rgb*scene.effects.w*min(1.3,panelArea/refArea)
                         *(10.8-5.53*i.screenFlux.a);
        var tubeLight=vec3f(0.);
        var tubeSpec=vec3f(0.);
        var highlight=vec3f(0.);
        // Integrate the visible phosphor area in cabinet space. Each patch
        // emits into its outward hemisphere. Cosines at both ends and the
        // projected solid angle stop the face shining through its own case.
        var transmitted=0.;
        if (crt && scene.media.w>.5 && (hasPicture || scene.media.z>.5)) {
            let offset=p-vec3f(0.,.722,cabinetZ());
            let pos=vec3f(cs*offset.x-sn*offset.z,offset.y,sn*offset.x+cs*offset.z);
            let recv=vec3f(cs*n.x-sn*n.z,n.y,sn*n.x+cs*n.z);
            // Finite-area GGX highlights on the tube's receivers. Rough
            // cloth remains diffuse, polished metal reflects tinted light.
            let roughness=surfaceOptics.a;
            let f0=surfaceOptics.rgb;
            let viewDir=vec3f(cs*v.x-sn*v.z,v.y,sn*v.x+cs*v.z);
            var lights=array<vec3f,6>(i.cell0,i.cell1,i.cell2,i.cell3,i.cell4,i.cell5);
            var incident=vec3f(0.);
            var bounced=vec3f(0.);
            var visible=0.;
            for(var j=0;j<6;j++){
                let toLight=scene.phosphor[j*2].xyz-pos;
                let face=scene.phosphor[j*2+1];
                let r2=max(.00001,dot(toLight,toLight));
                let dir=toLight*inverseSqrt(r2);
                let omega=face.w/(3.14159*r2+face.w);
                let emissionCos=max(0.,-dot(face.xyz,dir));
                let through=glassThrough(emissionCos);
                let fall=omega*max(0.,dot(recv,dir))*emissionCos*through;
                let halfRay=viewDir+dir;
                let halfDir=halfRay*inverseSqrt(max(.00001,dot(halfRay,halfRay)));
                let nh=clamp(dot(recv,halfDir),0.,1.);
                let vh=clamp(dot(viewDir,halfDir),0.,1.);
                let nv=max(.001,dot(recv,viewDir));
                let nl=max(.001,dot(recv,dir));
                let alpha=roughness*roughness;
                let a2=min(1.,alpha*alpha+omega);
                let denom=1.-nh*nh*(1.-a2);
                let vis=.5/max(.001,nl*sqrt(nv*nv*(1.-a2)+a2)+nv*sqrt(nl*nl*(1.-a2)+a2));
                let fresnel=f0+(1.-f0)*pow(1.-vh,5.);
                incident+=lights[j]*fall*(1.-fresnel);
                highlight+=lights[j]*fall*fresnel*(a2*vis/(denom*denom));
                // A short-range diffuse return from the cabinet and nearby
                // surfaces preserves left/right colour as the set turns.
                bounced+=lights[j]*(omega*emissionCos*through)*max(0.,.31+.69*dot(recv,dir));
                visible+=fall;
            }
            // The Den stores screen visibility and two diffuse paths
            // separately. Release the fixed-cabinet shadow as the set
            // turns and keep the six moving source normals authoritative.
            let fixedView=1.-smoothstep(.0,.64,abs(scene.eye.w));
            let den=1.-step(.5,abs(roomEra()-5.));
            let shadow=mix(1.,min(1.,indirect.z),den*fixedView);
            let returnLight=mix(.83*min(1.,indirect.z)+.16*min(1.,indirect.w),
                15.6*min(.124,indirect.w),den);
            let side=mix((i.cell0+i.cell3)*.5,(i.cell2+i.cell5)*.5,smoothstep(-1.4,1.4,pos.x));
            let mean=mix((i.cell1+i.cell4)*.5,side,.66);
            let vent=vec3f(pos.x,pos.y-scene.panelBox.y,pos.z+.31);
            let leak=smoothstep(.34,.58,-pos.z)*max(0.,recv.z)/(.45+dot(vent,vent));
            if (hasPicture) {
                // The reference cabinet has its own traced return. As it
                // turns, crossfade to the rotating patches for the near field.
                var transfer=mix(i.screenFlux.rgb*(1.-i.screenFlux.a)*9.2,i.screenFlux.rgb*75.,den);
                var bounceLight=mix(bounced*1.14,transfer,.57+.43*fixedView);
                var gain=scene.effects.w*mix(21.,54.,den);
                tubeLight=gain*shadow*incident+scene.effects.w*(bounceLight+mean*.19*leak);
                tubeSpec=gain*shadow*highlight;
            }else{
                // Only the browser sees these pixels. Weight its filtered
                // edge colours by the same receiving surfaces and distance.
                let extents=vec2f(scene.panelBox.w,-scene.panelBox.w*scene.aperture.x/scene.aperture.y);
                let border=abs((pos.xy-scene.panelBox.xy)/extents);
                let fade=1.-smoothstep(.63,1.08,max(border.x,border.y));
                let wall=.105*leak+.19*returnLight;
                transmitted=min(.32,sqrt(scene.effects.w)*fade*(1.42*visible*shadow+wall));
            }
        }
        if(finish>=195 && finish<=200){
            var wall=step(.5,abs(n.x));
            var wide=step(.5,abs(n.y));
            var st=mix(vec2(mix(p.x,p.z,wall),p.y),p.xz,wide);
            var fade=1.-smoothstep(.0007,.0045,pixelWidth);
            var speckle=grain(floor(st*479.))-.5;
            var nap=grain(floor(st*vec2f(151.,92.)))-.5;
            var timberAxis=st.x+.0019*sin(st.y*8.6+st.x*3.1);
            var stave=timberAxis*4.6;
            var joint=1.-smoothstep(.006,.017+pixelWidth*3.,abs(fract(st.x*4.6)-.5));
            var grainTone=.88+.24*grain(vec2f(floor(stave+.5),83.));
            var veins=.072*sin(56.3*stave+2.7*sin(stave*8.4))+.08*nap+.19*speckle*fade;
            var wood=vec3f(.406,.228,.128)*grainTone*(1.+veins);
            var paint=vec3f(.57,.526,.439);
            var gloss=.78;
            if(finish==195){
                if(era==5){paint=vec3f(.538,.461,.372);}
                if(era==6){paint=vec3f(.79,.716,.612);}
                if(era==7){paint=vec3f(.413,.35,.30);}
                if(era==8){paint=vec3f(.335,.307,.284);}
                if(era==9){paint=vec3f(.198,.137,.103);}
                paint*=1.+.23*fade*speckle+.071*nap;
                if(era==10){paint=vec3f(.354,.347,.331)*(1.+.04*fade*speckle);}
            }
            if(finish==196){
                paint=wood*(1.-.54*joint);
                if(era==6){
                    var tile=abs(fract(st*vec2f(1.45,1.21))*2.-1.);
                    paint=tex(plate,(vec2f(307.,114.)+tile*vec2f(22.,24.))/vec2f(630.,315.));
                    if(p.y<1.06){paint=wood*.71;}
                }
                if(era==7){
                    var unit=vec2f(st.x*3.4+floor(st.y*12.)*.5,st.y*12.);
                    var edge=abs(fract(unit)-.5);
                    var grout=smoothstep(.42,.498,max(edge.x*.97,edge.y)+nap*.052);
                    var brick=vec3f(.451,.252,.167)*(.7+.63*grain(floor(unit)));
                    paint=mix(brick,vec3f(.425,.371,.316),grout*.82)*(1.+.18*nap);
                }
                if(era==8){paint=vec3f(.159,.145,.134)*(1.+.16*nap);}
                if(era==9){paint=vec3f(.34,.058,.043)*(.96+.11*nap);}
            }
            if(finish==197 || finish==198){
                gloss=.47;
                paint=wood*.844;
                if(era==6 && p.y>3.){paint=vec3f(.754,.669,.554);}
                if(era==7){paint=vec3f(.136,.13,.122)*(1.+.1*speckle);}
                if(era==9){paint=vec3f(.262,.119,.069)*(1.+.2*nap);}
                if(era==10){
                    let axis:f32=mix(p.x,p.z,smoothstep(.72,.94,abs(n.x))*step(1.65,abs(p.x)));
                    let cut:f32=grain(vec2f(floor(axis/.06+.5),17.));
                    let veneerUV:vec2f=vec2f(.07+.81*abs(fract(p.y*.32+.26*cut)*2.-1.),.012+.29*fract(axis*.86+.59*cut+.004*sin(4.4*p.y)));
                    let walnut:vec3f=tex(timber,veneerUV);
                    let striping:f32=sin(axis*345.+cut*95.+.38*sin(3.1*p.y+cut*21.))*fade;
                    let ao:f32=.72+.28*smoothstep(.0,.091,min(abs(p.y-.425),abs(2.035-p.y)));
                    paint=(vec3f(.169,.094,.052)+walnut*vec3f(.51,.41,.27))*ao*(.89+.207*cut+.047*striping);
                }
                if(finish==198){
                    paint=vec3f(.61,.421,.237)*(1.+.083*nap);
                    gloss=.294;
                    if(era==7 || era==10){paint=vec3f(.173,.17,.176);}
                }
            }
            var gain=min(2.38,indirect.x);
            var white=tint*level;
            var light=white*(.072+gain*1.24)+skylight*min(indirect.y,1.36);
            if(crt){light+=tubeLight;}else if(hasPicture){light+=pictureLight;}
            var reflected=reflect(-v,n);
            var flux=bodyShare*paint*paint*(light+2.48*windowSun);
            if(finish==200){
                var filament=.48+.52*abs(dot(n,v));
                flux+=white*vec3f(4.72,4.24,3.625)*filament;
            }
            if(finish==197 || finish==198){
                var key=lamp(source-p,n,v,gloss)+lamp(overhead-p,n,v,gloss);
                var grazing=pow(1.-clamp(abs(dot(n,v)),0.,1.),5.);
                var fresnel=coatReturn(surfaceOptics,dot(n,v));
                flux+=fresnel*(white*min(.83,key.y*gain)*.7+light*(.057+.12*grazing));
                var facing=pow(max(0.,dot(reflected,normalize(vec3f(0.,1.26,-1.57)-p))),12.);
                if(crt){flux+=tubeSpec;}else if(hasPicture){flux+=fresnel*pictureLight*i.screenFlux.a*facing;}
            }
            // The nearby plaster sees the same colour as the opal cover.
            let coveDist=coveDistance(p);
            if(scene.media.w>.5 && era==10 && hasPicture && coveDist<.48){
                let fall=(1.-smoothstep(.26,.48,coveDist))/(1.+152.*coveDist*coveDist);
                flux+=scene.effects.w*coveColor(p)*(.35*fall);
            }
            if(scene.media.w>.5 && hasPicture){
                flux+=paint*paint*(i.ledFlux.rgb*.8+i.edgeLight*.51*min(indirect.w,1.6));
            }
            if(finish!=200){flux+=bounce.rgb*(.037+paint*.68);}
            let trimMask=min(.97,spillMask*(.38*bounce.a+.21/(1.+103.*coveDist*coveDist)));
            return vec4f(sqrt(flux/(1.+flux*.69))*(1.-trimMask),1.-trimMask);
        }
        if(finish==191 || finish==192 || finish==193){brightness=.24+1.61*paths.x;}
        if(finish==189 || finish==194 || finish==250){
            let spill=select(vec3f(0.),select(pictureLight,tubeLight,crt),hasPicture);
            return pendant(p,n,v,uv,pixelWidth,skylight,spill,finish);
        }
        if(finish==190){
            let fleck:f32=grain(floor(uv*vec2f(340.,102.)));
            let mu:f32=clamp(abs(dot(n,v)),0.,1.);
            let thickness:f32=(.887+.182*fleck+.046*sin(145.*uv.x+27.*uv.y))/sqrt(.567+.433*mu*mu);
            let surface:vec3f=exp(log(vec3f(.94,.763,.53))*thickness);
            let bulb=2.13*level/(1.+4.84*(uv.y-.49)*(uv.y-.49));
            let lit=surface*houseLamp.rgb*bulb;
            let reflected=surface*surface*(.024+.15*brightness*level+skylight*indirect.y);
            let rim=.035+.965*pow(1.-mu,5.);
            let glassLight=lit+reflected+surface*surface*tubeLight+tubeSpec+rim*(.179*level+.081*skylight);
            return vec4f(sqrt(glassLight/(1.+glassLight*.41)),1.);
        }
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
            let warm=mix(vec3f(1.),houseLamp.rgb,.48)*level;
            let ambient=skylight;
            let windowLight=lamp(vec3f(-1.755,1.29,-.44)-p,n,v,max(.48,r));
            var result=warm*(albedo*(.16+.68*brightness+key.x)+shine*min(1.4,key.y));
            result+=ambient*(albedo*(.024+min(1.4,indirect.y))+shine*windowLight.y*.19);
            if hasPicture {
                let screen=mix((i.cell0+i.cell3)*.5,(i.cell2+i.cell5)*.5,step(0.,p.x));
                let tv=lamp(vec3f(sign(p.x)*.71,1.278,-1.572)-p,n,v,max(.45,r));
                result+=albedo*pictureLight+screen*scene.effects.w*i.screenFlux.a*shine*.24*tv.y;
                if scene.media.w>.5 {
                    let ledLight=lamp(vec3f(sign(p.x)*1.54,1.12,-1.669)-p,n,v,max(.39,r));
                    result+=i.ledFlux.rgb*albedo+i.edgeLight*(albedo*(min(indirect.w,1.)+.11*ledLight.x)+shine*.17*ledLight.y);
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
            // Seamless warm mineral plaster, with a fine matte tooth that
            // disappears below a pixel. The window frames are brushed metal.
            let frame=1.-step(.5,abs(f32(finish)-220.));
            let aggregate=grain(floor(vec2f(p.x+p.z,p.y)*325.))-.5;
            let top=max(0.,2.035-p.y);
            let foot=max(0.,p.y-.425);
            let occlusion=(1.-.27*exp(-27.*top))*(1.-.36*exp(-18.*foot));
            let pigment=mix(vec3f(.388,.377,.357),vec3f(.093,.097,.103),frame);
            let finishColor=pigment*pigment*occlusion*(1.+.046*(1.-smoothstep(.001,.005,pixelWidth))*aggregate);
            let outside=skylight*(.052+indirect.y+.09*max(0.,1.-abs(p.z+.2)*.68));
            let lamps=mix(vec3f(1.),houseLamp.rgb,.57)*(.16+brightness);
            var result=finishColor*(outside+3.1*windowSun+level*lamps+.015);
            let fresnel=pow(1.-clamp(abs(dot(n,v)),0.,1.),4.);
            result+=frame*(.003+.026*fresnel)*(level*lamps+outside*.32);
            let canRay:vec3f=vec3f(1.44*sign(p.x),1.994,.735)-p;
            let canD:f32=length(canRay);
            let beam:f32=pow(clamp(canRay.y/max(.001,canD),0.,1.),3.)*max(0.,dot(n,canRay))/(.088+canD*canD);
            let jamb:f32=abs(abs(p.x)-1.755);
            let lining:f32=exp(-36.*jamb)*smoothstep(.16,.62,p.z);
            result+=finishColor*houseLamp.rgb*houseLamp.w*.63*beam;
            result*=1.-.23*lining;
            // The cove returns stop at the battens. Only the TV illuminates
            // the centre panel. Keep its falloff continuous at the corners.
            let cove=smoothstep(-1.68,-1.38,p.z);
            let wash=cove*exp(-10.*top);
            // Integrate the finite diffuser above the console. The actual
            // cover is separate geometry. Only its spill lands on plaster.
            let dx=clamp(p.x,-1.085,1.085);
            let delta=vec3f(dx,.666,-1.669)-p;
            let r2=dot(delta,delta);
            let shelf=max(0.,dot(n,delta))*inverseSqrt(.00005+r2)/(1.+240.*r2);
            if hasPicture {
                result+=finishColor*pictureLight;
                if scene.media.w>.5 {
                    result+=finishColor*i.ledFlux.rgb*.49+i.edgeLight*(.155*wash+.025*min(1.,indirect.w))*(1.-.73*frame);
                    if(shelf>.001){result+=diffuser(1.,.5+dx/2.17)*scene.effects.w*shelf*.34;}
                }
            }
            result+=bounce.rgb*(.05+pigment*.56)*(1.-.72*frame);
            let rim=min(.94,spillMask*(.39*bounce.a+.42*shelf+.23*wash)*(1.-.8*frame));
            return vec4f(sqrt(result/(1.+result*.2))*(1.-rim),1.-rim);
        }
        if(era==5 && !yarn && !cane && finish!=126 && finish!=193){
            // Solid walnut panels with book-matched grain and a narrow
            // shadow bevel. Grain and seams share world-space coordinates.
            let vertical=abs(n.x);
            let x=mix(p.x,p.z,vertical);
            let sheet=step(.5,abs(n.y));
            let across=mix(x,p.x,sheet);
            let along=mix(p.y,p.z,sheet);
            let index=floor((across+.123)/.287);
            let seed=grain(vec2f(index,1.+vertical*7.));
            let board=fract((across+.123)/.287);
            let rib=1.-smoothstep(.003,.014+pixelWidth*2.2,min(board,1.-board));
            let cut=board*.37+seed*.56+.009*sin(along*2.1+seed*5.3);
            let st:vec2f=vec2f(.08+.84*abs(fract(along*.23+seed)*2.-1.),.002+.325*cut);
            let wood:vec3f=tex(timber,st);
            let fibre=(.061*sin(128.*cut+sin(37.*cut))+.032*sin(275.*cut))*(1.-smoothstep(.001,.007,pixelWidth));
            let stain:vec3f=(vec3f(.227,.121,.051)+vec3f(.459,.351,.216)*wood)*(.89+.21*seed+fibre);
            photo=stain;
            if(finish==252){
                // Paired pinnae share an arching rachis. Narrow the gaps
                // as a leaflet approaches a single pixel in the distance.
                let span0:f32=abs(uv.x*2.-1.);
                let rank0:f32=uv.y*22.-.84*pow(span0,1.6)+step(.5,uv.x)*.43;
                let blade0:f32=abs(fract(rank0)-.5);
                let width0:f32=.438*(1.-.754*span0*span0);
                let far0:f32=smoothstep(.004,.021,pixelWidth);
                if(blade0>mix(width0,.47,far0) && span0>.052){discard;}
                let vein0:f32=1.-smoothstep(.014,.083,min(blade0,span0));
                let pair0:f32=grain(vec2f(floor(rank0),step(.5,uv.x)));
                let bloom0:f32=1.-smoothstep(.05,.33,blade0);
                photo=vec3f(.294,.352,.072)*(.58+.373*pair0+.284*bloom0+.117*span0)+vec3f(.105,.078,.014)*vein0;
            }else if(finish==240 || finish==191){
                // Quarter-cut veneer. Bend the long grain around the
                // cathedral figure without bending the physical board edges.
                let run0:f32=along*.75+seed*8.;
                let wave0:f32=ripples(vec2f(board*1.7,run0));
                let delta:f32=board-.5+.078*sin(run0*3.)+.16*(seed-.5);
                let arc:f32=sqrt(delta*delta+.014+.091*wave0);
                let growth:f32=arc*38.+4.2*wave0+.28*sin(31.*board+run0);
                let fade0:f32=1.-smoothstep(.0018,.013,pixelWidth);
                let medulla:f32=.045*(sin(growth*2.14)+.44*sin(3.34*growth));
                let pores:f32=ripples(vec2f(board*53.+wave0*2.,along*3.71))-.5;
                let sap:f32=.83+.19*seed+.23*wave0+medulla+fade0*(.15*pores+.43*fibre);
                let bevel:f32=1.-smoothstep(.002,.014+pixelWidth,min(board,1.-board));
                let colour:vec3f=vec3f(.398,.242,.131)+vec3f(.148,.126,.095)*(wood-.42);
                photo=colour*sap*(1.-.41*rib+.114*bevel*sign(board-.5))*(.48+.52*smoothstep(.018,.225,p.y));
                let veneer:vec3f=denRepeat(vec2f(2.,130.),vec2f(191.,91.),vec2f(across*.97,along*.71+seed));
                let warmOak:vec3f=veneer*vec3f(.969,1.154,1.416);
                photo=mix(photo,warmOak*sap*(1.-.45*rib),.45)*vec3f(1.047,1.,.944);
                if(p.z< -2.675){
                    let outside:vec2f=max(abs(p.xy-vec2f(.012,2.39))-vec2f(.738,.455),vec2f(0.));
                    photo*=1.-.41*exp(-length(outside)*29.);
                }
            }else if(finish==243 || finish==247){
                let grain0:f32=ripples(uv*vec2f(4.,311.));
                photo=vec3f(.244,.132,.068)*(.71+.47*grain0+.16*abs(n.y));
                if(finish==247){photo=vec3f(.218,.155,.087)*(.72+.28*grain0);}
            }else if(finish==244){
                photo=vec3f(.701,.515,.248)*(.91+.16*n.y);
            }else if(finish==249 || finish==253){
                // Rust mohair scatters light at the edges of the pillow.
                let pile0:f32=ripples(p.xy*44.+p.z*18.)-.5;
                let fold0:f32=ripples(p.xz*17.+p.y*6.)-.5;
                let brushed0:f32=pow(1.-clamp(abs(dot(n,v)),0.,1.),2.5);
                photo=vec3f(.593,.249,.091)*(.847+.193*n.y+.153*fold0+.163*pile0)+vec3f(.119,.061,.024)*brushed0;
                if(finish==253){
                    let inset0:f32=min(min(uv.x,1.-uv.x),min(uv.y,1.-uv.y));
                    let seam0:f32=1.-smoothstep(.003,.011+pixelWidth,abs(inset0-.015));
                    let nap0:f32=grain(floor(uv*vec2f(189.,161.)))-.5;
                    photo*=.73+.27*smoothstep(.015,.117,inset0)+.136*nap0+.274*seam0;
                }
            }else if(finish==245 || finish==246){
                let linen:f32=grain(floor(uv*440.))-.5;
                photo=vec3f(.744,.589,.389)*(.79+.19*smoothstep(.046,.064,uv.y)+.048*linen);
                if(finish==246){photo=vec3f(.631,.499,.344)*(.85+.31*n.y);}
            }else if(finish==241 || rug){
                let radius:f32=length((p.xz-vec2f(0.,.16))/vec2f(1.36,1.));
                let lay:f32=ripples(p.xz*7.2);

                // Contact shadows follow the two different seat footprints.
                let rightFoot=p.xz-vec2f(2.05,-1.205);
                let leftFoot=p.xz-vec2f(-2.01,-1.193);
                let localFoot=vec2f(dot(rightFoot,vec2f(.793,.609)),dot(rightFoot,vec2f(-.609,.793)));
                let overhang=max(abs(localFoot)-vec2f(.39,.337),vec2f(0.));
                let baseShade=blob(overhang*9.)+blob(max(0.,length(leftFoot)-.354)*vec2f(8.1,0.));
                let pedestal=p.xz-vec2f(1.641,-2.228);
                let weight=(1.-.67*min(1.,baseShade))*(1.-.78*blob(pedestal*3.78));

                // The two scanned fibre beds occupy separate tiles. Follow
                // the view through the pile in metres, then resolve the
                // normal and dye of the tuft visible at that depth.
                let shag:f32=step(240.5,f32(finish));
                let scalePile:f32=mix(.68,.54,shag);
                let tilePile:vec2f=vec2f(shag,1.-shag);
                let tuftST:vec2f=(p.xz+.011*vec2f(lay,ripples(p.zx*5.7)))/scalePile;
                let viewSlope:vec2f=v.xz/max(.32,abs(v.y));
                let footprintPile:f32=1.-smoothstep(.0012,.009,pixelWidth);
                let fibreDepth:f32=mix(.0028,.009,shag)*footprintPile/scalePile;
                var atPile:vec2f=tuftST;
                for(var j:i32=0;j<3;j++){
                    let sampleAt:vec2f=(tilePile+.002+.996*fract(atPile))*.5;
                    let heightPile:f32=textureSampleLevel(stillLife,linearSampler,sampleAt,0.).a;
                    atPile=tuftST-viewSlope*((1.-heightPile)*fibreDepth);
                }
                let texelPile:vec4f=textureSampleLevel(stillLife,linearSampler,(tilePile+.002+.996*fract(atPile))*.5,0.);
                let stWide:vec2f=vec2f(.77*p.x+.638*p.z,.77*p.z-.638*p.x);
                let coarse:vec4f=textureSampleLevel(stillLife,linearSampler,(tilePile+.002+.996*fract(stWide/1.41))*.5,0.);
                let lock:f32=(texelPile.r-.54)*footprintPile+.56*(coarse.r-.54);
                let relief:f32=(texelPile.a-.52)*footprintPile+.59*(coarse.a-.52);
                let layNormal:vec2f=(texelPile.gb-.5)*footprintPile+.47*(coarse.gb-.5);
                let napNormal:vec3f=normalize(vec3f(layNormal.x,1.,-layNormal.y));
                let comb:f32=ripples(stWide*vec2f(5.,16.))-.5;
                let mass:f32=ripples(p.xz*23.)-.5;
                let edge:f32=1.-.52*exp(-abs(radius-1.315)*58.);
                let root:f32=clamp(.47+.26*comb+.35*mass+.79*lock+.37*relief,.0,1.);
                let chestnut:vec3f=mix(vec3f(.326,.126,.052),vec3f(.752,.399,.162),root);
                let oat:vec3f=mix(vec3f(.365,.284,.207),vec3f(.578,.47,.363),root);
                let density:f32=clamp(1.+.52*lock+.31*relief+.062*comb,.49,1.41);
                let directional:f32=.89+.11*max(.0,dot(napNormal,v));
                photo=mix(oat*edge,chestnut,shag)*density*weight*directional;
                n=normalize(n+vec3f(layNormal.x,0.,-layNormal.y)*mix(.47,1.02,shag));
            }else if(weave || (p.x< -1.73 && p.x> -2.91 && p.y<.536 && p.z> -2.09 && p.z< -1.01 && finish==0)){
                let inChair:f32=step(p.z,.006)*step(1.22,p.x);
                let local:vec2f=mix(p.xz,vec2f(dot(p.xz,vec2f(.793,.609)),dot(p.xz,vec2f(-.609,.793))),inChair);
                let cloth:vec2f=vec2f(local.x+.007*sin(local.y*7.+p.y*3.),p.y-local.y);
                let facing:f32=abs(dot(n,v));
                let ribs:f32=swatch(cloth/.096,vec2f(1.));
                let ripple:f32=ripples(cloth*31.)-.5;
                let down:f32=pow(max(0.,1.-facing),3.);
                let grainFade:f32=1.-smoothstep(.0012,.006,pixelWidth);
                let plush:f32=.92+.093*max(n.y,0.)+grainFade*(ribs-.57)*.76+.116*ripple;
                let chairZone:f32=step(abs(p.z+1.14),1.31)*step(1.16,abs(p.x));
                let cotton:vec3f=mix(vec3f(.367,.246,.113),vec3f(.418,.336,.161),chairZone);
                let ribs0:vec3f=denRepeat(vec2f(2.,258.),vec2f(187.,43.),cloth*vec2f(1.83,3.16));
                let honey:vec3f=mix(cotton,ribs0*vec3f(1.46,1.68,1.63),.21);
                let raised:f32=cos(6.28318*cloth.x/.005)*(1.-smoothstep(.001,.005,pixelWidth));
                photo=honey*(plush+.104*raised)+vec3f(.156,.098,.046)*down;
            }else if(finish==216){photo=vec3f(.456,.324,.164);}
            else if(finish==217){photo=vec3f(.367,.184,.083);}
            else if(finish==218){photo=vec3f(.319,.411,.093)*(.79+.28*grain(floor(p.xy*11.)));}
            else if(finish==188){photo=vec3f(.876,.726,.519)*(.96+.04*cos(uv.x*250.));}
            else if(finish==242){
                let ink:vec3f=denSample(vec2f(1.),vec2f(207.,111.),uv);
                let tooth:f32=grain(floor(uv*vec2f(816.,536.)))-.5;
                photo=ink*vec3f(1.19,1.32,1.43)*(.98+.052*tooth)+.011;
            }else if(finish==145){
                let framed:vec2f=clamp((uv*vec2f(630.,315.)-vec2f(272.,87.))/vec2f(46.,31.),vec2f(0.),vec2f(1.));
                photo=tex(waterfront,framed);
            }else if(finish==248){
                photo=denSample(vec2f(0.),vec2f(512.,384.),uv)*vec3f(1.44,1.57,1.67);
            }
        }
        // Recessed paper receives the narrow shadow of its physical mount.
        // Work in each print's own opening, never the gallery atlas bounds.
        if(finish==242 || finish==248 || finish==175 || finish==176){
            var paperUV:vec2f=uv;
            if(finish==248){
                let smallPrint:f32=step(.62,uv.x);
                let origin:vec2f=mix(vec2f(258.,2.),vec2f(320.,2.),smallPrint);
                let extent:vec2f=mix(vec2f(50.,96.),vec2f(10.,18.),smallPrint);
                paperUV=(uv*vec2f(512.,384.)-origin)/extent;
            }
            let edge:f32=min(min(paperUV.x,1.-paperUV.x),min(paperUV.y,1.-paperUV.y));
            let mount:f32=.79+.21*smoothstep(.0,.018,edge);
            let tooth:f32=(grain(floor(p.xy*641.+p.z*197.))-.5)*(1.-smoothstep(.001,.006,pixelWidth));
            photo*=mount*(1.+.025*tooth);
        }
        if(finish==219){
            // Each binding carries one dye index and its own print coordinates.
            // Never project a stripe through the entire row of leaning jackets.
            let jacket=floor(uv.x);
            let inkId=fract(jacket*.618034);
            let paper=grain(floor(vec2f(p.x+p.z,p.y)*275.));
            let spineU=(fract(uv.x)-.125)/.75;
            let linen=mix(vec3f(.124,.092,.064),vec3f(.757,.618,.427),inkId*inkId);
            let dye=mix(linen,vec3f(.331,.123,.066),.63*step(.77,fract(jacket*.373)));
            let fold=1.-smoothstep(.33,.52,abs(spineU-.5));
            let title=abs(uv.y-(.11+.23*fract(jacket*.279)));
            let inkWidth=.053+.095*fract(jacket*.181);
            let legibility=1.-smoothstep(.001,.005,pixelWidth);
            let printMask=(1.-smoothstep(inkWidth,inkWidth+.014,title))*(1.-smoothstep(.17,.34,abs(spineU-.5)));
            let foil=step(.42,grain(vec2f(jacket,floor(uv.y*83.))))*printMask;
            let trim=(1.-smoothstep(.006,.019,abs(uv.y-.92)))*step(.62,fract(jacket*.729));
            photo=dye*(.939+.12*paper)*(.72+.28*fold)+vec3f(.439,.321,.156)*legibility*(foil+trim);
        }
        if(era==5){
            // Use the visibility and interreflection of the actual mesh.
            // Lamp pools and contact shadows must stay put as the eye moves.
            let desk:vec3f=source-p;
            let reading:vec3f=vec3f(-3.177,1.205,-.78)-p;
            let shelf:vec3f=vec3f(-2.135,2.91,-2.19)-p;
            let spill=max(0.,dot(n,desk))*inverseSqrt(.18+dot(desk,desk))/(.31+dot(desk,desk));
            let fill=max(0.,dot(n,reading))*inverseSqrt(.16+dot(reading,reading))/(.27+dot(reading,reading));
            let bay=max(0.,dot(n,shelf))*inverseSqrt(.074+dot(shelf,shelf))/(.17+dot(shelf,shelf));
            let credenza=vec3f(4.212,1.184,-2.477)-p;
            let pictureLight=max(0.,dot(n,credenza))*inverseSqrt(.015+dot(credenza,credenza))/(.093+dot(credenza,credenza));
            let key:f32=min(2.492,2.86*indirect.x/(1.+.957*indirect.x));
            // Preserve the local falloff of individual practicals. Baked
            // visibility damps the analytic lobes behind shades and furniture.
            let halo:f32=clamp(.081+.42*key,0.,.701);
            let dining0:vec3f=vec3f(5.35,1.881,1.03)-p;
            let diningFall:f32=max(0.,dot(n,dining0))*inverseSqrt(.01+dot(dining0,dining0))/(.12+dot(dining0,dining0));
            let pool:f32=smoothstep(-.32,.57,shelf.y/max(.03,length(shelf)));
            brightness=.037+.385*key+halo*(1.48*spill+1.59*fill+(1.+pool)*bay+1.01*pictureLight+1.53*diningFall);
            if(finish==240 || finish==191){
                let cornice:f32=smoothstep(.034,.52,3.2-p.y);
                brightness*=.63+.37*cornice;
            }
            if(finish==248 || finish==245 || finish==246){brightness+=.13;}
            if(p.x< -3.81){
                let farLamp:vec3f=vec3f(-7.565,1.063,.432)-p;
                brightness+=.139*max(0.,dot(n,normalize(farLamp)))/(.073+dot(farLamp,farLamp));
            }
            if(finish==188){brightness=.22;}
            // The hallway runner has a flat woven border and a small lozenge repeat.
            if(finish==241 && p.x< -3.8){
                let band=abs(p.z-.66);
                let braid=cos(p.x*76.+p.z*68.)*cos(p.x*76.-p.z*68.);
                let hem=1.-smoothstep(.007,.015,abs(band-.394));
                photo=mix(vec3f(.352,.119,.043),vec3f(.684,.464,.216),.23+.26*braid+.45*hem+.21*abs(cos(p.x*27.))*smoothstep(.316,.356,band));
            }
            if(finish==252){brightness=.299+.57*brightness+.38*min(4.,bay+fill+spill);}
            if(rug && p.x>3.){
                let recess0:vec2f=p.xz-vec2f(5.35,1.03);
                // The table and each chair leg are in the visibility bake.
                brightness+=.38*exp(-dot(recess0,recess0)*.83);
            }
            let direct0:f32=denDirect(p,finish);
            if(direct0>=0.){
                let wall0:f32=step(239.5,f32(finish))*(1.-step(240.5,f32(finish)));
                let bounce0:f32=.051+.158*key;
                let area0:f32=direct0*1.52/(1.+direct0*.47);
                let occlusion0:f32=.092+.908*smoothstep(.003,.302,direct0);
                brightness=(.26*brightness+bounce0)*occlusion0+area0*(.73+.416*wall0);
                if(finish==195){
                    let plaster0:f32=ripples(p.xz*46.);
                    let grit0:f32=grain(floor(p.xz*316.))-.5;
                    photo=vec3f(.693,.513,.333)*(.906+.199*plaster0+.096*grit0);
                    // Warm reflected light on the stippled plaster next to the gallery.
                    let spread=length(p.xz-overhead.xz);
                    let ceilingBounce=exp(-2.21*max(0.,spread-.33));
                    brightness=brightness*.831+.078+1.42*ceilingBounce;
                    photo*=vec3f(1.045,1.,.94);
                }
            }
            if(finish==193){
                // The spines face along the room, beneath a brass downlight.
                let dCase=vec3f(6.56,2.773,1.92)-p;
                brightness+=.28+.73*key+.43*max(0.,dot(n,dCase))/(.41+dot(dCase,dCase));
            }
            if(finish==219 && p.x< -1.){
                let deck0:f32=fract((p.y-.0375)/.587);
                let shadow0:f32=smoothstep(.0,.109,deck0)*(1.-.57*smoothstep(.47,.87,deck0));
                brightness=(.22+brightness*1.36)*(.42+.58*shadow0);
            }
            if(finish==255 || finish==243){
                let endgrain0:f32=ripples(vec2f((p.x+p.z)*61.,p.y*4.+p.z*2.));
                let pores0:f32=ripples(vec2f((p.x+p.z)*143.,p.y*7.+p.x*2.));
                let edge0:f32=min(min(uv.x,1.-uv.x),min(uv.y,1.-uv.y));
                let chamfer0:f32=1.-smoothstep(.001,.011,edge0);
                photo*=.799+.23*endgrain0+.139*pores0+.125*chamfer0;
            }
            if(finish==242 || finish==248){brightness*=1.31;}
            if(yarn){brightness*=.872+.188*max(0.,n.y);}
            if(finish==242 || yarn){brightness+=.139;}
        }
        // Local material coordinates preserve grain scale when the viewer
        // turns away from the centre seat. Project across the dominant face.
        if(era==7 || era==8 || finish==184){
            var st:vec2f=p.xy;
            if(abs(n.x)>.65){st=p.zy;}
            if(abs(n.y)>.65){st=p.xz;}
            let pores:f32=(grain(floor(st*615.))-.5)*(1.-smoothstep(.0006,.005,pixelWidth));
            let stain:f32=ripples(st*3.51)*.45+ripples(st*21.)*.32+ripples(st*104.)*.23;
            let woodUV:vec2f=abs(fract(st.yx*vec2f(.225,.743))*2.-1.);
            let oak:vec3f=tex(timber,vec2f(.002,.002)+woodUV*vec2f(.996,.329));
            if(finish==183){
                if(era==7){
                    // Hydrated lime plaster between cast concrete joints.
                    let course:vec2f=fract((p.xy+.43)*vec2f(.912,.73));
                    let joint:f32=min(min(course.x,1.-course.x),min(course.y,1.-course.y));
                    photo=vec3f(.497,.393,.306)*(.83+.32*stain+.083*pores)*(.78+.22*smoothstep(0.,.004,joint));
                }else{
                    let strip:f32=abs(fract(p.x/.684+.5)-.5);
                    photo=vec3f(.158,.181,.216)*(.94+.126*stain+.052*pores)*(.42+.58*smoothstep(.002,.007,strip));
                    if(abs(p.x)>1.36){photo=oak*vec3f(.71,.57,.52);}
                }
            }
            if(finish==184 || finish==255 || (finish==0 && p.z< -1.21)){
                photo=oak*vec3f(.98,.86,.78);
                if(era==8){
                    let warmOak:vec3f=vec3f(.345,.237,.147)*(.77+.46*stain+.054*pores);
                    photo=mix(warmOak,oak*vec3f(.476,.586,.637),.26);
                    if(p.y<.68 && abs(p.x)<1.352 && p.z< -1.118){photo*=vec3f(.46,.57,.712);}
                }
                if(era==10){photo*=vec3f(.42,.43,.51);}
                if(finish==0 && p.y<.681 && abs(n.z)>.9){
                    let panel:f32=abs(fract(p.x/.621+.5)-.5);
                    photo*=.36+.64*smoothstep(.002,.009,panel);
                }
            }
            if(finish==105 || (finish==0 && p.z> -1.18)){
                let nap:f32=pow(1.-clamp(abs(dot(n,v)),0.,1.),3.);
                photo=vec3f(.321,.275,.236)*(.89+.24*stain+.154*pores+.28*nap);
                let thread:f32=ripples(st*vec2f(263.,51.))-.5;
                let detailCloth:f32=1.-smoothstep(.001,.007,pixelWidth);
                photo*=1.+detailCloth*(.18*thread+.12*pores);
                if(era==7){photo*=vec3f(.916,.631,.454);}
            }
            if(finish==57){
                let edge:f32=max(abs(p.x)-1.73,abs(p.z+.124)-1.348);
                let selvedge:f32=1.-smoothstep(.003,.011,abs(edge+.06));
                photo=vec3f(.385,.319,.25)*(.83+.26*stain+.184*pores+.28*selvedge);
                if(era==7 && edge>0.){
                    let board:f32=floor(p.z*7.3);
                    let plank:vec2f=fract(vec2f(.47*p.x+grain(vec2f(board,17.)),p.z*7.3));
                    let gap:vec2f=min(plank,1.-plank);
                    photo=oak*(.73+.36*grain(vec2f(board,53.)))*(.48+.52*smoothstep(.001,.004,min(gap.x,gap.y*.067)));
                }
            }
            if(finish==217){photo=vec3f(.273,.221,.172)*(.7+.55*stain);}
            if(finish==188){
                photo=vec3f(.93,.818,.615)*(.93+.09*stain+.12*pores);
                if(era==7 && p.x<0.){
                    let rib:f32=cos((p.y-2.388)*137.09);
                    photo*=.903+.07*rib+.1*pores;
                }
            }
        }

        if(finish==255 && roomEra()==10. && abs(p.x)<1.106 && p.z< -1.414 && p.z> -1.716 && p.y<.662 && p.y>.476){
            // Six flush walnut fronts, recessed finger pull, bookmatched
            // veneer and a rounded brass reveal. Dimensions in metres.
            let leaf:f32=(p.x+1.105)*6./2.21;
            let knot:f32=grain(vec2f(floor(leaf),31.));
            let run:f32=mix(p.y,p.z,abs(n.y))+.003*sin(p.x*9.+knot);
            let shade:f32=ripples(vec2f(3.3*p.x,114.*run)+knot*13.);
            let wood:f32=ripples(vec2f(7.*p.x,470.*run));
            let cut:f32=min(fract(leaf),1.-fract(leaf))*.3683;
            let joint:f32=smoothstep(.00045,.0028+pixelWidth*.23,cut);
            let pull:f32=1.-smoothstep(.0006,.0034,abs(p.y-.647));
            let arris:f32=1.-smoothstep(.0006,.0022,abs(p.y-.659));
            photo=vec3f(.285,.184,.127)*(.56+.37*shade+.18*wood+.145*knot);
            photo*=mix(1.,(.22+.78*joint)*(1.-.71*pull),abs(n.z));
            photo+=vec3f(.32,.218,.132)*arris;
        }
        let bouncedRGB:vec3f=fieldDiffuse(p,n,0.);
        let sourceRGB:vec3f=tint*houseLamp.w;
        let energy:vec3f=sourceRGB*(brightness*1.39)*(vec3f(.82)+.85*bouncedRGB);
        var room:vec3f=bodyShare*photo*photo*contact*energy*accessibility(p,n,era,finish);
        let facing=clamp(abs(dot(n,v)),0.,1.);
        let shade=.82+.18*max(n.y,max(0.,n.z));
        // A fibre rim scatters incident light in the yarn colour. It
        // disappears when the room and picture are dark.
        room*=shade;
        if(surfaceOptics.a>.79){
            let sheen:f32=pow(1.-facing,3.)*(surfaceOptics.a-.74);
            room+=sheen*photo*contact*(sourceRGB*min(1.,indirect.x)+skylight*min(1.,indirect.y));
        }
        // Warm self-emission at the actual shade and stair-light surfaces.
        if(finish==188){
            if(era==5){
                let axis=vec2f(1.641,-2.228);
                let radius=p.xz-axis;
                var outputLux=1.14;
                if(p.x< -3.8 && p.y<1.3){
                    let height0:f32=(p.y-1.003)/.145;
                    let crease1:f32=atan2(p.z-.432,p.x+7.565)*42.;
                    let trim1:f32=smoothstep(.017,.056,min(height0,1.-height0));
                    let core1:f32=exp(-11.*(height0-.41)*(height0-.41));
                    let cloth1:f32=(.088*cos(crease1)+.033*cos(crease1*2.))*(1.-smoothstep(.002,.013,pixelWidth));
                    outputLux=(.45+1.21*core1)*(.23+.77*trim1)*(.64+.36*facing+cloth1);
                }else if(p.y>2.06){
                    let bowl1:f32=clamp(abs(n.y),0.,1.);
                    let ring1:f32=smoothstep(.025,.17,bowl1);
                    let opal1:f32=ripples(p.xz*89.+p.y*15.);
                    outputLux=(.44+1.25*bowl1)*(.92+.16*opal1)*(.137+.863*ring1);
                    if(abs(p.x)<.32 && p.y>2.89){
                        let grooves=cos(72.*atan2(p.z+1.48,p.x));
                        let flute=grooves*(1.-smoothstep(.004,.019,pixelWidth))*smoothstep(.05,.2,1.-bowl1);
                        outputLux=(.63+1.49*bowl1)*(.92+.18*opal1+.12*flute);
                    }
                }
                if(dot(radius,radius)<.098 && p.y>1.44 && p.y<1.93){
                    // Ivory knife-pleat linen, warmest over the filament.
                    let phase=atan2(radius.y,radius.x)*64.;
                    let pleat=(.141*cos(phase)-.031*cos(2.*phase))*(1.-smoothstep(.005,.019,pixelWidth));
                    let thread=(grain(floor(vec2f(phase*5.,p.y*442.)))-.5)*.096;
                    let diffuseCore=exp(-37.*(p.y-1.66)*(p.y-1.66));
                    let binding=smoothstep(.0,.022,min(p.y-1.466,1.91-p.y));
                    outputLux=(.356+1.546*diffuseCore)*(.78+.22*facing+pleat+thread)*(.37+.63*binding);
                }
                room+=vec3f(1.31,.881,.461)*outputLux*level*houseLamp.rgb;
            }else{
                room+=(photo*photo+.19)*level*houseLamp.rgb*vec3f(1.86,1.71,1.47);
            }
        }
        if abs(i.base.b-.608)<.003 {room*=.58+.63*abs(dot(n,normalize(vec3f(-.42,.83,.32))));}
        // These coefficients are in world space. Fixture and exterior
        // terms are independent of the decoder and the viewer direction.
        let diffuse=bodyShare*photo*photo;
        let sky=skylight*select(1.,.18,era==5);
        room+=diffuse*(sky*min(indirect.y,1.3)+windowSun*2.95);
        room+=diffuse*dialLight(p,n,v);
        if era==10 {room+=diffuse*vec3f(1.,.394,.092)*i.base.r*scene.wick.w*scene.wax.yzw;}
        if finish==218 {
            // Light penetrates the thin blade near the margin. Keep the
            // back of the leaf darker, with a soft waxy lobe on the face.
            let face=abs(dot(n,v));
            let green=mix(photo*vec3f(.55,.93,.48),vec3f(.211,.263,.083),.39);
            let rim=pow(1.-clamp(face,0.,1.),3.);
            var glow=green*green*(.16+1.53*brightness+rim*.47);
            if(era==5){
                let tip=fract(uv.y);
                let veins=cos((tip+.33*abs(uv.x-.5))*54.);
                let edge=1.-smoothstep(.0,.034,abs(uv.x-.5));
                glow*=vec3f(1.51,.94,.64)*(.79+.36*max(0.,n.y)+.22*edge+.073*veins+.36*rim);
            }
            room=glow*houseLamp.rgb*level+green*green*sky*indirect.y;
            room+=houseLamp.rgb*level*rim*.006;
            photo=green;
        }

        // Smooth coats resolve the window, picture and individual fixtures.
        // The reflected share is already reserved in bodyShare above.
        if(surfaceOptics.a<.70 && finish!=188){
            let reflected:vec3f=reflect(-v,n);
            let roughness:f32=surfaceOptics.a;
            let response:vec3f=coatReturn(surfaceOptics,facing);
            let ambientUV:vec2f=probeDirection(reflected);
            let visible:f32=min(1.,indirect.x*2.);
            let bulbLobe:vec3f=reflectedField(p,ambientUV,0.,roughness)*sourceRGB*visible;
            let skyLobe:vec3f=reflectedField(p,ambientUV,1.,roughness)*skylight*min(1.,indirect.y*2.);
            room+=response*(.44*bulbLobe+.35*skyLobe);
            if(roughness<.46){
                room+=response*fixtureImage(p,reflected,roughness)*visible;
            }
            room+=skylight*response*min(indirect.y,.52)*reflected.x*reflected.x;
            if(hasPicture && !crt){
                var center=scene.panelBox.xyz+vec3f(0.,.722,cabinetZ());
                var size=vec2f(scene.panelBox.w,-scene.panelBox.w*scene.aperture.x/scene.aperture.y);
                var glossRay=displayRay(i,p,reflected,center,size,.034+.32*roughness);
                room+=response*glossRay*i.screenFlux.a*scene.effects.w;
            }
        }
        if hasPicture && !crt {
            var pigment=mix(diffuse,photo*vec3f(.59,.63,.7),.29);
            room+=pigment*pictureLight;
            if scene.media.w>.5 {room+=diffuse*(i.edgeLight*min(indirect.w,2.)*.47+i.ledFlux.rgb*min(1.,.18+3.*indirect.w));}
        }
        if(crt && hasPicture){
            if(era==5 && (rug || finish==241)){
                // Dye absorption and fibre occlusion are already in the
                // linear albedo. Scatter into a broad pile lobe, with no
                // planar GGX highlight or additive white grazing term.
                let longPile:f32=select(0.,1.,finish==241);
                let back:f32=clamp(dot(v,normalize(vec3f(0.,.94,cabinetZ())-p)),0.,1.);
                let rho:vec3f=photo*photo;
                let lobe:f32=.92-.19*longPile+.08*back*back;
                room+=rho*tubeLight*contact*lobe;
            }else{
                let pigment=mix(diffuse,photo*vec3f(.53,.74,.95),.46);
                room+=pigment*tubeLight*contact+tubeSpec;
                if(era==5 && (weave || yarn)){
                    let grazed:f32=pow(1.-clamp(abs(dot(n,v)),0.,1.),3.);
                    room+=photo*tubeLight*(.022+.17*grazed)*contact;
                }
            }
        }
        if(era==5 && yarn){
            // Cotton has a broad grazing return, never a plastic clear coat.
            let grazing=pow(1.-clamp(abs(dot(n,v)),0.,1.),3.);
            let fibreLight=sky*min(indirect.y,1.3)+houseLamp.rgb*level*min(indirect.x,1.4)+pictureLight*.35;
            room+=photo*fibreLight*(.035+.14*grazing);
        }
        if(era==10 && (finish==105 || finish==223 || rug)){
            // Soft grazing light on short fibres, with the same visibility
            // and angular energy distribution as the diffuse receiver.
            let fuzz:f32=pow(1.-clamp(abs(dot(n,v)),0.,1.),3.);
            let clothLight:vec3f=pictureLight*.44+skylight*min(indirect.y,.84)+houseLamp.rgb*houseLamp.w*min(indirect.x,1.4);
            room+=photo*clothLight*(.074+.22*fuzz);
        }
        // The lower diffuser rests on the shelf. Use the closest point on
        // its finite length for short-range spill onto plaster and walnut.
        if (era==10 && scene.media.w>.5 && abs(p.y-.666)<.38 && p.z< -1.38) {
            let dx=clamp(p.x,-1.085,1.085);
            let d=vec3f(dx,.666,-1.669)-p;
            let r2=dot(d,d);
            let receive=max(0.,dot(n,d))*inverseSqrt(r2+.00005);
            let fall=receive*(1.-smoothstep(.04,.1444,r2))/(1.+240.*r2);
            if (hasPicture && fall>.0001) {
                let flux=diffuser(1.,.5+dx/2.17);
                room+=flux*scene.effects.w*fall*(.23+diffuse*.89);
            }else{
                transmitted=min(.54,spillMask*fall*.67);
            }
        }
        // Flat panels also have wall-facing emitters behind the frame.
        if !crt && hasPicture && scene.media.w>.5 && scene.stripBox.z>0. {
            // Resolve the narrow core between vertices. The diffuser fans
            // outward from the rear perimeter onto the receiving surface.
            // All lengths are in metres, independent of camera position.
            let mount=scene.stripBox;
            let off=p-vec3f(0.,.722,cabinetZ());
            let local=vec3f(cs*off.x-sn*off.z,off.y,sn*off.x+cs*off.z);
            let gap=mount.y-local.z;
            let scatter=select(.105,.037,era==10);
            room+=i.ledFlux.rgb*scatter*(.57+photo)*(.76+.24*min(1.,indirect.w));
            if gap>0. && gap<1.65 {
                let fan=select(.49,.19,cinema);
                let span=mount.zw*.5*(1.+fan*gap);
                let e=abs(local.xy-vec2f(0.,mount.x))-span;
                let dist=length(max(e,vec2f(0.)))+min(0.,max(e.x,e.y));
                let width=select(.067+.187*gap,.103+.18*gap,cinema);
                let cosIn=max(0.,sn*n.x+cs*n.z);
                let flux=cosIn/((1.+gap*gap)*(1.+dist*dist/(width*width)));
                let pigment=mix(vec3f(.61),photo,.44);
                room+=i.edgeLight*pigment*flux*select(.285,.195,era==10);
            }
        }else if !crt && p.z < -1.62 && scene.media.w>.5 && scene.aperture.x>0. && abs(scene.eye.w)<.14 {
            let st=viewRay.xy/max(.001,-viewRay.z)*scene.aperture.xy+scene.aperture.zw;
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
                    room+=spill*falloff*(.09+photo*.14)*(1.-smoothstep(.27,.47,distance));
                }else if scene.media.z>.5 {
                    let through=min(.94,.62*sqrt(scene.effects.w))*falloff*(1.-smoothstep(.12,.32,distance));
                    return vec4f(sqrt(room)*(1.-through*.48),1.-through);
                }
            }
        }
        var diffuseSpill=0.;
        if finish==0 && p.z< -1.58 {
            room+=bounce.rgb*(.081+photo*.30);
            diffuseSpill=.27*bounce.a;
        }
        if (finish==234 || finish==235) {
            // Quarter-sawn walnut, with a deep shadow between the battens.
            let lip=step(234.5,f32(finish));
            let boardNumber=floor((abs(p.x)-1.146)/.048);
            // Continuous vertical fibres follow each board around its edge.
            let cut=grain(vec2f(boardNumber,step(0.,p.x)));
            let trace=(abs(p.x)+.43*p.z)*344.+cut*93.+.38*sin(3.1*p.y+cut*21.);
            let line=(.054*sin(trace)+.035*sin(2.71*trace))*(1.-smoothstep(.001,.006,pixelWidth));
            let albedo=vec3f(.452,.293,.186)*(.93+.14*cut+line);
            let recess=(1.-.85*lip)*(.37+.63*max(0.,n.z));
            let falloff=exp(-17.*abs(p.y-1.986));
            let edge=pow(1.-min(1.,abs(dot(n,v))),4.);
            let direct=houseLamp.rgb*houseLamp.w*(.18+1.55*min(1.,indirect.x))+.055;
            let grainResponse=(1.-.83*lip)*(.38+.62*max(0.,n.z)+.81*abs(n.x));
            room=albedo*albedo*direct*recess+bounce.rgb*grainResponse*(.054+.48*albedo);
            room+=albedo*albedo*pictureLight*recess;
            diffuseSpill=bounce.a*grainResponse*.31;
            if (hasPicture) {
                room+=i.edgeLight*recess*(.012+falloff*(.59+.36*edge)+albedo*.17);
            }
        }
        let lower=exp(-abs(p.y-.666)*32.)*step(p.z,-1.415);
        let reflection=max(transmitted,spillMask*min(.47,diffuseSpill+.22*lower+.086*min(1.,indirect.z)+.06*min(1.,indirect.w)));
        if(lookingGlass){room*=vec3f(.89,.913,.893);}
        return vec4f(sqrt(room/(1.+room*.2))*(1.-reflection),1.-reflection);
    }
    if(m==20 || m==26){
        var faceCoverage=1.;
        if m==26 && i.base.b<.5 {
            let q=max((abs(uv-.5)-vec2f(.429,.407))/vec2f(.071,.093),vec2f(0.));
            let edgeWidth=max(.00001,2.*dot(q,(abs(du)+abs(dv))/vec2f(.071,.093)));
            faceCoverage=1.-smoothstep(1.-.5*edgeWidth,1.+.5*edgeWidth,dot(q,q));
            if faceCoverage<=0. {return vec4f(.039,.035,.033,1.);}
        }
        // One raster per field. Suppress frequencies beyond the local
        // Nyquist limit instead of changing the tube when the viewer moves.
        let rows=textureDimensions(movie,0).y;
        let fields=select(240.,288.,rows==576u || rows==288u);
        let raster=select(0.,1.,m==26 && scene.effects.y>.5);
        // The spot broadens with the projected pixel footprint. Average
        // unresolved lines instead of producing a slow beat or moire.
        let footprint=fieldPitch*fields;
        let modulation=raster*(1.-smoothstep(.28,.51,footprint));
        let scan=beamUV.y*fields;
        // Band-limit the light, with a constant field average as the eye moves.
        // No image snapping, multi-tap blur or zoom-dependent brightness jump.
        let shade=1.-.09*raster+.09*modulation*cos(scan*6.2831853);
        // The beam modulates emitted light, never the decoder coordinates.
        // Snapping UVs to field centres reduced every movie to 240/288 rows.
        let phosphor=beamUV;
        let fresnel=.043+.957*pow(1.-clamp(abs(dot(n,v)),0.,1.),5.);
        let reflected=reflect(-v,n);
        let bulb=pow(max(0.,dot(reflected,normalize(source-p))),68.);
        let shadeLight=pow(max(0.,dot(reflected,normalize(overhead-p))),31.);
        let glint=min(.19,level*fresnel*(.10+1.68*bulb+.97*shadeLight));
        let rolloff=length((uv-.5)*vec2f(1.52,1.35));
        let rimLight=pow(1.-clamp(abs(dot(n,v)),0.,1.),3.);
        let tube=1.-step(.5,abs(f32(m)-26.));
        let border=tube*smoothstep(.69,1.04,rolloff);
        let veil=(.012+.048*border+.19*rimLight)*level*tube;
        let paneThrough=mix(1.,sqrt(glassThrough(abs(dot(n,v)))),tube);
        let pictureUV=(phosphor-.5)*scene.rasterScale.xy+.5;
        let pictureWidth=max(vec2f(.000001),(abs(beamDx)+abs(beamDy))*abs(scene.rasterScale.xy));
        let pictureEdge=smoothstep(-.5*pictureWidth,.5*pictureWidth,.5-abs(pictureUV-.5));
        let pictureCoverage=pictureEdge.x*pictureEdge.y;
        let transmission=select(1.,scene.feet.y,cinema)*paneThrough*shade*(1.-glint)*(1.-.17*border-veil)*pictureCoverage*faceCoverage;
        let outside=pictureCoverage<=0.;
        let heritage=m==26 && era==5 && i.base.b>.5;
        var reflection=glint*houseLamp.rgb+veil*vec3f(.86,.94,1.);
        if heritage {
            // The original glass island follows the faceplate, never the
            // distorted beam, line pitch, film crop or decoder's UVs.
            let coating=denSample(vec2f(352.5,40.5),vec2f(111.,83.),uv);
            // Box-correct the reflected eye ray to the Den probe. Use the
            // actual point on the crown, including cabinet rotation.
            let wall=mix(vec3f(-3.8,0.,-2.68),vec3f(7.02,3.2,3.44),step(vec3f(0.),reflected));
            let t=abs(wall-p)/max(abs(reflected),vec3f(.00001));
            let ray=normalize(p+reflected*min(t.x,min(t.y,t.z))-vec3f(0.,1.38,1.30));
            let glassUV=probeDirection(ray);
            let house=level*(vec3f(.27)+.73*tint);
            // The phosphor backing sees diffuse room light. The polished
            // surface above it preserves the contrast of lights and shade.
            let lip=max(abs(uv.x-.5),abs(uv.y-.5));
            let visible=1.-.60*smoothstep(.433,.511,lip);
            let fill=vec3f(.054)+.203*skylight+level*(.52+.10*tint);
            let backing=coating*coating*fill*visible;
            let reflectedRoom=house*(.015+.62*reflectedField(p,glassUV,0.,.12))
                +skylight*(.027+.41*reflectedField(p,glassUV,1.,.12));
            let spec=fresnel*reflectedRoom;
            reflection=sqrt(backing+spec/(1.+spec))+houseLamp.rgb*glint;
        }
        if !heritage {reflection+=vec3f(.012,.015,.014)*paneThrough*(1.-pictureCoverage);}
        reflection=mix(vec3f(.039,.035,.033),reflection,faceCoverage);
        // On a tube, vertical deflection collapses before horizontal
        // deflection. The final phosphor spot decays behind the same glass.
        let shutdown=scene.rasterScale.z;
        if shutdown>0. {
            let beam=abs(phosphor-.5);
            let height=.005+.495*(1.-smoothstep(0.,.49,shutdown));
            let width=.006+.494*(1.-smoothstep(.48,.84,shutdown));
            let residual=(1.-smoothstep(height,height+.006,beam.y))*(1.-smoothstep(width,width+.006,beam.x));
            let flash=residual*smoothstep(.20,.53,shutdown)*(1.-smoothstep(.8,1.,shutdown));
            var field=vec3f(0.);
            if hasPicture && !outside {field=tex(movie,clamp(pictureUV,vec2f(0.),vec2f(1.)));}
            let fading=mix(field*(1.-shutdown),field*residual+vec3f(flash),tube);
            return vec4f(reflection+fading*transmission,1.);
        }
        if outside {
            return vec4f(reflection,1.);
        }
        if scene.media.z>.5 {
            // The browser composites a protected decoder underneath this
            // surface. Keep its reflected colour valid premultiplied alpha.
            let opacity=max(reflection.r,max(reflection.g,reflection.b));
            return vec4f(reflection,max(1.-transmission,opacity));
        }
        var signal=vec3f(.045,.061,.085);
        if hasPicture {signal=tex(movie,clamp(pictureUV,vec2f(0.),vec2f(1.)));}
        if heritage {
            // Only the phosphor emits. Ambient return is additive in linear
            // light and is identical in an unscanned band and at video black.
            if !hasPicture {return vec4f(reflection,1.);}
            let emitted=signal*transmission;
            return vec4f(sqrt(emitted*emitted+reflection*reflection),1.);
        }
        return vec4f(signal*transmission+reflection,1.);
    }
    if m==12 || m==104 {
        // Integrate coverage only over the tiny printed area. Thin waves
        // should soften at seating distance instead of popping in and out.
        let tileX=floor(uv.x*3.)/3.;
        var ink=vec4f(0.);
        for(var k=0;k<16;k++){
            let tap=(vec2f(f32(k%4),f32(k/4))-1.5)*.25;
            let s=textureSampleLevel(atlas,linearSampler,clamp(uv+du*tap.x+dv*tap.y,vec2f(tileX+.001,.001),vec2f(tileX+.332,.999)),0.);
            ink+=vec4f(s.rgb*s.a,s.a);
        }
        if ink.a<.08 {discard;}
        a=a*(1.-ink.a/16.)+ink.rgb/16.;rough=.39;shine=.12;
    } else if m<16 {
        var q=uv;if m==14 {q.y=.134+.866*q.y;}
        a=tex(atlas,(vec2f(f32(m-12),0.)+clamp(q,vec2f(.003),vec2f(.997)))/vec2f(3.,1.));
        if m==8 || m==9 || m==13 || m==15 {rough=.31;shine=.28;}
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
    // The component UVs occupy the upper square. Meter faces, dial glass
    // and the light behind the printing remain separate from the casing.
    var denSpeakerWood=false;
    if (m==84) {
        a=tex(hardware,uv);
        shine=.08;
        let local=p-scene.rack.xyz;
        denSpeakerWood=era==5 && abs(abs(local.x)-.7375)<.166 && local.y>-.09 &&
            ((abs(n.x)>.55 && abs(abs(local.x)-.7375)>.135) ||
             (n.y>.55 && local.y>.32) || (n.z>.55 && local.z>.046));
        if(denSpeakerWood){
            // Quarter-cut walnut runs in cabinet coordinates. The cone face
            // keeps its dedicated cloth/rubber material and photographed UVs.
            var grainUV=select(local.xy,local.zy,abs(n.x)>.55);
            if(n.y>.55){grainUV=local.xz;}
            let tile=(.003+.994*fract(grainUV*vec2f(2.8,.79)))/vec2f(1.,3.);
            let wood=tex(timber,tile);
            let slope=tex(timber,tile+vec2f(0.,1./3.)).xy*2.-1.;
            let tangent=select(vec3f(1.,0.,0.),vec3f(0.,0.,1.),abs(n.x)>.55);
            n=normalize(n+.13*(slope.x*tangent+slope.y*cross(n,tangent)));
            a=vec3f(.20,.103,.047)+wood*vec3f(.48,.34,.23);
            rough=.43;
            shine=.055;
        }
    }
    if (m==85 || m==91 || m==92) {
        let lines=grain(floor(p.xy*vec2f(510.,8700.)));
        a*=.925+.114*lines;
        let brushed:vec3f=tex(hardware,(vec2f(772.,580.)+184.*uv)/vec2f(1152.,1536.))/*rgb*/;
        a*=brushed*1.34;
        shine=.32;
        if(m!=85 && (abs(n.x)>.99 || abs(n.z)>.99) && dot(uv,uv)>0.){
            let q=uv-.5;
            let polar=atan2(q.x,q.y);
            let dialAngle=4.65*(mix(scene.receiver.w,scene.receiver.z,step(91.5,f32(m)))-.5);
            let index=step(abs(polar-dialAngle),.052)*step(.29,length(q));
            // A spun metal cap has a pair of broad, anisotropic lobes.
            // Filter the circular machining grooves at phone scale.
            let radial=length(q);
            let sweep=pow(abs(cos(polar+.36)),5.);
            let groove=.04*cos(radial*335.)*(1.-smoothstep(.006,.022,widthUV));
            a*=.70+.54*sweep+groove+.25*smoothstep(.453,.493,radial);
            a*=1.-.39*smoothstep(.49,.501,radial);
            emission=vec3f(1.,.80,.47)*index;
        }
    }
    if(m==86){
        // Project burled veneer along the grain rather than stretching the
        // cabinet's corner across the top. Fold coordinates at book matches.
        let tangent:vec2f=vec2f(p.x+p.z,p.y+n.y*p.z);
        let grainUV:vec2f=abs(fract(tangent*vec2f(.59,1.07))*2.-1.);
        let burl:vec3f=tex(hardware,(vec2f(772.,388.)+184.*grainUV)/vec2f(1152.,1536.))/*rgb*/;
        a*=mix(vec3f(.68),burl*vec3f(1.64,2.10,3.85),.74);
        shine=.065;
    }
    if(m==97){
        a=tex(hardware,uv)/*rgb*/;
        shine=.20;
        let brushed:f32=pow(abs(dot(reflect(-v,n),vec3f(0.,1.,0.))),5.);
        emission+=a*a*(.04+.43*brushed)*level;
    }
    if(m==98 || m==99){
        let t:f32=mix(scene.receiver.z,scene.receiver.w,step(98.5,f32(m)));
        let d:f32=abs(uv.x-.5);
        let tick:f32=step(.35,cos(uv.y*67.))*step(.17,d)*step(d,.27);
        let mark:f32=(1.-smoothstep(.022,.058,abs(uv.y-.90+.80*t)))*step(d,.34);
        a=vec3f(.04,.041,.039);
        emission=(tick*vec3f(.29,.18,.06)+mark*vec3f(.72,.095,.015))*scene.transport.y;
        shine=.06;
    }
    if(m==100){
        let weave:vec2f=fract(uv*vec2f(64.,21.))-.5;
        a*=.48+.52*smoothstep(.17,.42,length(weave));
        shine=.056;
    }
    if(m==101){
        let fresnel:f32=pow(1.-clamp(abs(dot(n,v)),0.,1.),2.5);
        let wire:f32=pow(abs(cos(uv.x*18.85)),38.)*(1.-smoothstep(.31,.47,abs(uv.y-.44)));
        emission=vec3f(1.,.22,.023)*(.85*wire+.16)*scene.transport.y+vec3f(.24)*level*fresnel;
        shine=.69;
    }
    if(m==102){
        a*=.83+.23*grain(floor(p.xy*990.));
        shine=.038;
    }
    if(m==87){
        let rms=mix(scene.receiver.x,scene.receiver.y,step(.5,uv.x));
        let st=vec2f(.003+.994*fract(uv.x*2.),(1026.+uv.y*331.)/1536.);
        let dial=tex(hardware,st);
        let angleVU=atan2(st.x-.5,(1544.-1536.*st.y)/1152.);
        let deviation=abs(angleVU-clamp(2.12*rms-1.125,-1.125,.996));
        let aa=clamp(pitch*1.12,.003,.061);
        let ink=smoothstep(.002,.008+aa,deviation);
        let mask=mix(ink,1.,smoothstep(.104,.23,pitch));
        let filament=.40+.26*uv.y+.14*cos(12.566*uv.x);
        emission=dial*dial*mask*filament*vec3f(1.,.616,.254);
        a=.26*dial*mask;
        shine=.13;
    }
    if(m==88){
        let scalePrint=tex(hardware,vec2f(.002+.996*uv.x,(1361.+uv.y*171.)/1536.));
        let stripe=1.-smoothstep(.002,.005,abs(uv.x-(.03125+.9375*scene.receiver.z)));
        a=vec3f(.034,.051,.052);
        emission=scalePrint*scalePrint*vec3f(.41,.53,.57)+stripe*vec3f(.94,.073,.011);
        shine=.114;
    }
    if(m==89){
        let bank=fract(2.*uv.x);
        let signal=mix(scene.receiver.x,scene.receiver.y,step(.5,uv.x));
        let position=(bank-.09)/.82;
        let led=step(.26,uv.y)*step(uv.y,.74)*step(.21,fract(position*32.))*step(0.,position)*step(position,1.);
        a=vec3f(.015,.021,.027);
        emission=led*(.032+1.36*step(position,max(.051,signal)))*mix(vec3f(.38,.8,.98),vec3f(.98,.21,.05),step(.84,position));
        shine=.18;
    }

    if(m==93){
        // Thin polished brass, rim highlight and a warm reflected floor.
        let env:vec3f=reflect(-v,n);
        let gloss:f32=pow(abs(env.y),12.)+.64*pow(abs(env.x),17.);
        let patina:vec3f=tex(hardware,(vec2f(964.,580.)+184.*abs(2.*fract(p.xy*1.6)-1.))/vec2f(1152.,1536.))/*rgb*/;
        a*=.63+patina*vec3f(.73,.86,1.03);
        shine=.51;
        a*=.81+.21*env.y+.054*grain(floor(p.xy*780.));
        emission+=a*a*level*(.16+gloss*1.43);
    }
    if(m==94){
        a=tex(hardware,(vec2f(964.,388.)+184.*uv)/vec2f(1152.,1536.))/*rgb*/;
        a*=.84+.12*cos(412.*uv.x)*cos(418.*uv.y);
        shine=.018;
    }
    if(m==95 && n.y>.95){
        let q:vec2f=uv-.5;
        let phi:f32=atan2(q.x,q.y)+scene.transport.x*6.283185;
        let ridge:f32=.5+.5*cos(602.*length(q));
        a*=.89+.16*ridge;
        shine=.11+.36*pow(abs(cos(phi-.32)),16.);
        emission+=vec3f(.044,.039,.034)*level*pow(abs(cos(phi)),24.)*(.68+.32*ridge);
    }
    if(m==96){
        let r:f32=length(uv-.5);
        let az:f32=atan2(uv.x-.5,uv.y-.5);
        let graduations:f32=step(.33,r)*step(abs(az),1.68)*step(.58,cos(az*28.));
        let pointer:f32=step(abs(az-(scene.receiver.z-.5)*3.12),.046);
        a*=1.-.93*max(graduations,pointer);
        emission=a*a*vec3f(1.,.66,.29)*scene.transport.y*(1.9-2.6*r);
        shine=.126;
    }
    if(m>=87 && m<=89){
        // The dial glass stays reflective in standby.
        emission*=scene.transport.y;
        a*=.44+.56*scene.transport.y;
        let reflected:vec3f=reflect(-v,n);
        emission+=vec3f(.06,.058,.054)*level*pow(abs(reflected.y),4.);
    }
    if(m==90){a=tex(album,uv);emission=a*a*.23;}
    if m==36 {a*=.86+.19*grain(floor(p.xy*420.));a+=vec3f(.19,.052,.025)*pow(max(0.,1.-abs(dot(v,n))),3.);}
    if m==37 {emission=a*vec3f(1.,.75,.36)*(.18+3.8*level);}
    if m==39 {emission=a*(.23+level*1.9);}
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
            let reflected=diffuser(1.,p.x*.2+.5);
            incident+=reflected*(.26+.48*max(0.,n.y-n.z));
        }
    }
    var lipGlow=0.;
    // The inner lip sees the nearby phosphor through the edge of the glass.
    // Measure from the face in cabinet space, including the asymmetric bezel.
    if (batchId==1u && (hasPicture || scene.media.z>.5) && scene.media.w>.5 && crt) {
        let d=p-vec3f(0.,.722,cabinetZ());
        let local=vec3f(cs*d.x-sn*d.z,d.y,sn*d.x+cs*d.z)-scene.panelBox.xyz;
        let size=vec2f(scene.panelBox.w,-scene.panelBox.w*scene.aperture.x/scene.aperture.y);
        let outside=max(abs(local.xy)-size*.5,vec2f(0.));
        let gap=length(vec3f(outside,.74*local.z));
        if (gap<.146) {
            let uvEdge=clamp(.5+local.xy*vec2f(1.,-1.)/size,vec2f(.035),vec2f(.965));
            let normal2=vec2f(cs*n.x-sn*n.z,n.y);
            let inward=clamp(-dot(normal2,local.xy)/max(.001,length(local.xy)),0.,1.);
            let scatter=(1.-smoothstep(.035,.146,gap))/(1.+1500.*gap*gap);
            let tinting=(.014+.16*inward+.18*a*a)*scatter;
            if (hasPicture) {
                emission+=scene.effects.w*rimLight(uvEdge)*tinting;
            }else{
                lipGlow=min(.39,sqrt(scene.effects.w*dot(tinting,vec3f(.333))));
            }
        }
    }else if batchId==1u && hasPicture && scene.media.w>.5 && !cinema && m!=30 {
        let rim=diffuser(1.,.5+p.x/max(.1,scene.panelBox.w));
        let polish=select(.01,.059,m==22);
        let reflected=pow(1.-min(1.,abs(dot(n,v))),2.);
        emission+=rim*(polish*(.18+.82*reflected))*scene.effects.w;
        incident+=scene.effects.w*vec3f(.082,.074,.066);
    }

    if(m>=84 && i.ledFlux.x>.5){
        let energy=i.screenFlux;
        let lightRack=.5*(diffuser(0.,.5)+diffuser(1.,.5));
        let practical=tint*level*energy.x;
        incident=vec3f(.007,.008,.011)+practical*2.31+skylight*energy.y*2.15;
        incident+=vec3f(1.,.394,.092)*scene.wick.w*scene.wax.yzw*i.ledFlux.y;
        if(hasPicture){
            incident+=scene.effects.w*lightRack*(9.2*energy.z+5.2*energy.w);
        }
        if(m==84){
            let offset=p-scene.rack.xyz;
            let driver=abs(abs(offset.x)-.7375);
            if(!denSpeakerWood && driver<.157 && offset.y>0. && offset.z<.046){
                // Woven diaphragm, rubber roll and recessed dust cap.
                let cone=length(vec2f(driver,offset.y-.141))/.119;
                let dust=1.-smoothstep(.17,.23,cone);
                let roll=smoothstep(.78,.86,cone)*(1.-smoothstep(.94,1.,cone));
                let mount=smoothstep(.96,1.16,cone);
                let radial=abs(cos(cone*82.))*(1.-smoothstep(.001,.004,pixelWidth));
                let cloth=vec3f(.34,.32,.296)*(.84+.15*cone+.079*radial);
                a=mix(cloth*(1.-.67*roll-.58*dust),a,mount);
                incident=mix(.144*level*houseLamp.rgb+.65*incident,incident,mount);
                shine=.031+.08*roll;
            }
        }
        // A satin highlight broadens across the turned metal of each dial.
        // Keep a shelf contact shadow between its widely spaced vertices.
        let dx=p.xz-scene.rack.xz;
        let along=mix(abs(dx.y),abs(dx.x),step(.86,scene.rack.w));
        let across=mix(dx.x*sign(scene.rack.x),dx.y,step(.86,scene.rack.w));
        let rx=max(vec2f(along-.21,abs(across-.16)-.14),vec2f(0.));
        let sx=max(vec2f(abs(along-scene.rack.w*.5+.17)-.116,abs(across-.11)-.105),vec2f(0.));
        let footShade=max(blob(rx*18.),step(.9,scene.rack.w)*blob(sx*26.));
        if(abs(p.y-scene.rack.y)<.002 && n.y>.8 && abs(scene.rack.x)>1.){incident*=1.-.74*footShade;}
        let reflectedLight=pow(max(.0,dot(n,normalize(v+normalize(vec3f(-sign(scene.rack.x),1.13,-1.1))))),22.);
        emission+=practical*shine*reflectedLight*1.95;
        shine*=min(1.,energy.x*3.);
    }
    // At the calibrated pose, local visibility includes the original TUNR
    // dials, bezels, vents and glass. As a case turns, blend into the live
    // orientation-dependent model instead of rotating a fixed lamp shadow.
    if (i.ledFlux.x>.5 && (m==30 || m==29 || m==22 || (m>=12 && m<=16) || m>=84)) {
        let deltaP=p-vec3f(0.,.722,cabinetZ());
        let caseP=vec3f(cs*deltaP.x-sn*deltaP.z,deltaP.y,sn*deltaP.x+cs*deltaP.z);
        let socket=step(.31,caseP.x)*step(.37,caseP.z)*step(.36,caseP.y)*step(caseP.y,.76);
        let turned=1.-smoothstep(.012,.46,abs(scene.eye.w));
        let housing=1.-step(84.,f32(m));
        let fade=mix(1.,turned,housing);
        var gloss=mix(.35,.175,max(socket,step(90.,f32(m))));
        if(denSpeakerWood){gloss=.43;}
        let knobUV=probeDirection(reflect(-v,n));
        let energyRGB=level*tint*min(1.65,2.75*i.screenFlux.x);
        let sunReturn=skylight*min(1.65,2.35*i.screenFlux.y);
        let probeLamps=reflectedField(p,knobUV,0.,gloss)*energyRGB+
            fixtureImage(p,reflect(-v,n),gloss)*min(1.,2.75*i.screenFlux.x);
        let probeSky=reflectedField(p,knobUV,1.,gloss)*sunReturn;
        let lightRack=.5*(diffuser(0.,.5)+diffuser(1.,.5));
        var filmEnv=vec3f(0.);
        var ambientFilm=vec3f(0.);
        if(hasPicture){
            ambientFilm=scene.effects.w*lightRack*(10.*i.screenFlux.z+5.2*i.screenFlux.w);
            filmEnv=scene.effects.w*lightRack*(10.*i.screenFlux.z*reflectedField(p,knobUV,2.,gloss)
                       +5.2*i.screenFlux.w*reflectedField(p,knobUV,3.,gloss));
        }
        let facingEye=clamp(abs(dot(n,v)),0.,1.);
        let dielectric=.042+.958*pow(1.-facingEye,5.);
        let env=probeLamps+probeSky+filmEnv+reflectedField(p,knobUV,4.,gloss)*scene.wick.w*scene.wax.yzw*i.ledFlux.y;
        if(m<84){
            incident=mix(incident,vec3f(.002)+energyRGB+sunReturn+ambientFilm,fade);
            shine*=1.-fade;
        }
        emission+=env*(dielectric*fade*(.51+socket*.53));
    }
    if(m>=84){incident+=dialLight(p,n,v);}
    let lit=(a*a*incident+shine*l.y*level*tint)+emission;
    return vec4f(sqrt(lit/(1.+.37*lit))*(1.-lipGlow),1.-lipGlow);
}

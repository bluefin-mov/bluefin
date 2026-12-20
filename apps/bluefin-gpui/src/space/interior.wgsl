// Same metre-scale geometry and camera as the WebGL / XR path.
struct Scene {
    rasterScale:vec4f,
    project: mat4x4f, view: mat4x4f, eye: vec4f, lamp: vec4f, feet: vec4f,
    media: vec4f, effects: vec4f, visitors: array<vec4f,5>,aperture:vec4f,sky:vec4f,panelBox:vec4f,stripBox:vec4f,
    phosphor:array<vec4f,12>,solar:vec4f,luna:vec4f,westAxis:vec4f,upAxis:vec4f,northAxis:vec4f,harbor:vec4f,
    solarFlux:vec4f,lunarFlux:vec4f,incidenceMoon:vec4f,optics:vec4f,
    lunarX:vec4f,lunarY:vec4f,lunarZ:vec4f,earthShadow:vec4f,wick:vec4f,wax:vec4f,celestial:vec4f,
    fleet:array<vec4f,10>,navigation:array<vec4f,10>,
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
@group(0) @binding(11) var waterfront:texture_2d<f32>;
@group(0) @binding(12) var stillLife:texture_2d<f32>;
@group(0) @binding(13) var zones:texture_2d<f32>;
@group(0) @binding(14) var screenMap:texture_2d<f32>;
struct Vertex {
    @builtin(position) pos:vec4f,
    @location(0) p:vec3f, @location(1) n:vec3f, @location(2) uv:vec2f,
    @location(3) @interpolate(flat) materialBatch:vec2i, @location(4) base:vec3f,
    @location(14) ledFlux:vec3f,
    @location(5) screenFlux:vec4f,
    @location(6) edgeLight:vec3f,
    @location(13) transport:vec4f,
    @location(7) @interpolate(flat) cell0:vec3f,
    @location(8) @interpolate(flat) cell1:vec3f,
    @location(9) @interpolate(flat) cell2:vec3f,
    @location(10) @interpolate(flat) cell3:vec3f,
    @location(11) @interpolate(flat) cell4:vec3f,
    @location(12) @interpolate(flat) cell5:vec3f,
}
fn cabinetZ()->f32 {return select(-1.59,-2.118,scene.media.x==5.);}
@vertex fn vs(@location(0) point:vec3f, @location(1) n:vec3f, @location(2) uv:vec2f,
    @location(3) material:f32, @location(4) base:vec3f, @location(5) transport:vec4f,
    @location(6) distribution:vec4f, @location(7) remaining:vec4f, @location(8) pathTint:vec4f, @builtin(instance_index) instance:u32)->Vertex {
    let batch=instance&7u;
    var angle=0.; var off=vec3f(0.); var tint=base;
    if batch==1u {angle=select(scene.eye.w,0.,material==56.);off=vec3f(0.,.722,cabinetZ());}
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
        p+=vec3f(scene.wick.x*t*t,.0155*t*(scene.wick.z-1.),scene.wick.y*t*t);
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
    if(instance>=8u){imaged.x=2.*(-7.621)-p.x;}
    var clip=scene.project*scene.view*vec4f(imaged-scene.eye.xyz,1.);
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
        // absorbed by both diffuse intersections on indirect paths.
        screenFlux=vec4f(source*strength*pathTint.rgb*(255./96.),remaining.z);
    }
    return Vertex(clip,p,normal,uv,vec2i(i32(material+.5),i32(instance)),tint,ledFlux,screenFlux,edgeLight,transport,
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
// The lens is fixed to the physical seat. Project a world-space point
// into the Cycles cache, then reject it if another surface was closer.
// Each layer stores one response at -1.65 EV in the sRGB transfer curve.
fn linearResponse(enc:vec3f)->vec3f {
    var t=(enc+.055)/1.055;
    return mix(enc/12.92,pow(t,vec3f(2.4)),step(vec3f(.04045),enc))*3.13834;
}
// Cycles traces the actual filigree, wax meniscus, cut crystal and
// liquid columns. Interpolate irradiance in linear light, never sRGB.
fn burnRow(pix:vec2f,row:f32)->vec3f {
    let coord:vec2f=(vec2f(1408.,480.*row)+clamp(pix,vec2f(.5),vec2f(319.5,479.5)))/vec2f(2048.,1920.);
    let a:vec3f=linearResponse(tex(stillLife,coord));
    let b:vec3f=linearResponse(tex(stillLife,coord+vec2f(.15625,0.)));
    return mix(a,b,clamp(.5+scene.wick.x/.0116,0.,1.));
}
fn burnResponse(pix:vec2f,reference:vec3f)->vec3f {
    let point:vec2f=pix-vec2f(944.,96.);
    let edge:vec2f=min(point,vec2f(320.,480.)-point);
    let amount:f32=smoothstep(0.,12.,min(edge.x,edge.y));
    if(amount<=0.){return reference;}
    // The nodes are heights of the centre of emission, in millimetres.
    let fall:f32=1000.*scene.wax.x+7.*(1.-scene.wick.z);
    var row:f32=0.;
    var t:f32=(fall+1.82)/3.64;
    if(fall>1.82){row=1.;t=(fall-1.82)/7.18;}
    if(fall>9.){row=2.;t=(fall-9.)/17.;}
    let energy:vec3f=mix(burnRow(point,row),burnRow(point,row+1.),clamp(t,0.,1.));
    return mix(reference,energy,amount);
}
fn stillTable(i:Vertex,pos:vec3f,eyeDir:vec3f,normal:vec3f,st:vec2f,finish:i32,outside:vec3f,sunlit:vec3f,widthPx:f32)->vec3f {
    var q=pos-vec3f(0.,1.224,.108);
    var invDepth=1./max(.2,-.48*q.y-.8772685*q.z);
    var pix=vec2f(704.,320.)+vec2f(q.x,.48*q.z-.8772685*q.y)*(1280.*invDepth);
    var tile=clamp(pix,vec2f(.5),vec2f(1407.5,639.5))/vec2f(2048.,1920.);
    var layer=textureSampleLevel(stillLife,linearSampler,tile,0.);
    var mismatch=abs(.72+layer.a*.6375-invDepth);
    var visible=1.-smoothstep(.008,.029+widthPx*1.7,mismatch);
    if(pix.y>=640. || pix.y<=0. || finish==160){visible=0.;}
    var ambient=linearResponse(layer.rgb);
    var display=linearResponse(textureSampleLevel(stillLife,linearSampler,tile+vec2f(0.,.33333333),0.).rgb);
    var flame=burnResponse(pix,linearResponse(textureSampleLevel(stillLife,linearSampler,tile+vec2f(0.,.66666667),0.).rgb))*scene.wick.w*scene.wax.yzw;
    var center=scene.panelBox.xyz+vec3f(0.,.722,cabinetZ());
    var size=vec2f(scene.panelBox.w,-scene.panelBox.w*scene.aperture.x/min(-.001,scene.aperture.y));
    var toFire=vec3f(.363,.788,-.762)+vec3f(scene.wick.x*.32,.007*(scene.wick.z-1.)-scene.wax.x,scene.wick.y*.32)-pos;
    var fire=vec3f(1.,.394,.092)*scene.wick.w*scene.wax.yzw;
    var lampLight=scene.lamp.rgb*scene.lamp.w;
    var coeff=i.transport*i.transport;
    var energy=coeff/max(vec4f(.02),1.-coeff);
    var windowLight=outside*min(1.7,energy.y)+sunlit*2.1;
    var back=displayRay(i,pos,normalize(center-pos),center,size,.32)*scene.effects.w;
    var picture=i.screenFlux.rgb*scene.effects.w*(9.3-4.6*i.screenFlux.a)*min(1.2,size.x*size.y/1.57);
    var candle=fire*min(4.,i.base.r);
    var fill=vec3f(.009)+lampLight*(.17+1.32*min(2.,energy.x))+windowLight+picture+candle;
    // The large warm fixtures are already balanced at their reference white.
    // Keep the votive out of both the playback and room dimmers.
    var lit=ambient*(.021+lampLight/vec3f(1.,.654902,.356863)+windowLight*vec3f(.58,.87,1.21))
            +display*(.42*picture+1.19*back)+flame;
    var mirror=reflect(-eyeDir,normal);
    var grazing=pow(1.-clamp(abs(dot(eyeDir,normal)),0.,1.),5.);
    var reflection=displayRay(i,pos,mirror,center,size,.067)*scene.effects.w;
    if(finish==167){
        let tip:f32=smoothstep(.27,1.,st.y);
        let plume:vec3f=mix(vec3f(9.1,4.8,1.06),vec3f(2.1,.51,.044),tip);
        return scene.wick.w*scene.wax.yzw*mix(vec3f(.21,.36,.66),plume,smoothstep(.015,.22,st.y));
    }
    if(finish>=151 && finish<=153){
        var root=vec3f(.932,.507,.329);
        var edge=vec3f(.999,.766,.558);
        if(finish==152){root=vec3f(.936,.446,.148);edge=vec3f(.991,.795,.538);}
        if(finish==153){root=vec3f(.762,.421,.377);edge=vec3f(.999,.72,.65);}
        var veil=smoothstep(.31,.91,st.y);
        var petal=mix(root,edge,veil)*st.x;
        var scatter=petal*(.72*fill+.18*back)*(.58+.42*abs(dot(normal,normalize(center-pos))));
        return mix(scatter,lit,visible)+petal*picture*(.075+.084*veil);
    }
    if(finish==154){return mix(vec3f(.016,.043,.009)*fill,lit,visible);}
    if(finish==166){return vec3f(.021,.007,.002);}
    if(finish==159 || finish==160 || finish==168){
        var stone=vec3f(.027,.018,.014);
        if(finish==160){stone=vec3f(.025,.013,.008);}
        var spec=reflection*(.048+.46*grazing);
        if(finish==168){
            stone=vec3f(.174,.096,.046);
            spec=reflection*(stone+.28*grazing);
        }
        var flick=glint(mirror,toFire,.01,.059);
        return mix(stone*fill,lit,visible)+spec+fire*(.23*flick)+stone*picture*.36;
    }
    if(finish>=161 && finish<=164){
        var paper=vec3f(.112,.077,.055);
        if(finish==162){paper=vec3f(.067,.038,.027);}
        if(finish==164){paper=vec3f(.64,.43,.304);}
        return mix(paper*fill,lit,visible)+reflection*(.009+.022*grazing);
    }
    if(finish==165){
        // A lattice around a thick, luminous glass wall.
        var d=pos-vec3f(.362,.768,-.762);
        var a=10.*atan2(d.x,d.z);
        var crosshatch=min(abs(cos(a+d.y*344.)),abs(cos(a-d.y*344.)));
        var diamond=smoothstep(.16,.41+widthPx*109.,crosshatch);
        var core=vec3f(1.,.405,.092)*(.08+diamond*.82)*scene.wick.w*scene.wax.yzw/(1.+850.*dot(toFire,toFire));
        return mix(core,lit,visible)+reflection*(.05+.44*grazing);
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
    var tilt=sin(around+rise)+sin(around-rise);
    var bevel=normalize(normal+pattern*fine*(facetDir*tilt*.17+vec3f(0.,.28*cos(around)*sin(rise),0.)));
    if(dot(eyeDir,bevel)<0.){bevel=-bevel;}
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
    var lip=smoothstep(.82,.98,abs(height));
    var glimmer=glint(specRay,toFire,.008,.054);
    var flash=fire*glimmer*2.1+tv*(.055+.37*grazing);
    var surface=(.011+.14*facets+.085*lip+.063*line)*(fire*.28+back+.31*lampLight);
    if(!water){surface+=vec3f(.178,.032,.001)*filled*(.04+fill+.19*back);}
    return mix(surface+transmitted,lit+.17*transmitted,visible)+flash;
}
fn fixtures(p:vec2f,photo:vec3f,level:f32,balance:vec3f)->vec3f {
    // Pools from the standing lamps, the votives and the ceiling cans.
    // Preserve the baked contact shadows and falloff in the materials.
    let left=pool(p,vec2f(313.,469.),vec2f(64.,90.));
    let right=pool(p,vec2f(1460.,516.),vec2f(115.,84.));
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
        +pool(p,vec2f(1460.,486.),vec2f(40.,7.))
        +pool(p,vec2f(299.,526.),vec2f(12.,13.));
    let local=left+right;
    let diffuse=photo*photo;
    let cold=vec3f(.36,.58,.96)*(.009+.043*pool(p,vec2f(347.,569.),vec2f(205.,91.)));
    let residual=min(diffuse,vec3f(.105))*cold*(1.-smoothstep(.02,.4,bulbs));
    let warm=mix(vec3f(1.,.92,.82),balance,vec3f(.38));
    let bounce=1.38+.79*wash+.99*local+.67*table;
    let glow=vec3f(1.,.63,.31)*(.028*local+(.043+diffuse.r*2.8)*bulbs);
    return residual+level*(diffuse*warm*bounce+glow);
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
        let weight=width*max(0.,dot(normal,delta))*delta.z/(r2*r2);
        let row=select(f32(j/12),2.+floor(f32(j-24)/8.),j>=24);
        let power=zone(row,select(u,v,j>=24));
        incident+=power*max(0.,weight);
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
// The four Cycles swatches contain measured yarn and pile relief.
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
fn pendant(p0:vec3f,normal0:vec3f,st:vec2f,pitch0:f32)->vec4f {
    let eyeRay:vec3f=normalize(scene.eye.xyz-p0);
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
    // Milk glass transmits irradiance diffusely. Depth stops the view
    // ray at the nearest pane, so only the open base reveals the lamp.
    let lampPower:vec3f=scene.lamp.rgb*scene.lamp.w;
    let energy:vec3f=lampPower*.41*abs(dot(normal0,normalize(bulb)))/(.022+dot(bulb,bulb));
    let sheen:f32=.038+.42*pow(1.-cosine,5.);
    let glint:f32=pow(max(0.,dot(reflect(-eyeRay,normal0),normalize(vec3f(-2.,1.,-.2)))),32.);
    let roomLight:f32=.009+.07*scene.sky.x+.072*scene.lamp.w;
    let flux:vec3f=trans*(energy+roomLight)+sheen*roomLight*(1.+glint*4.);
    let solder:vec3f=vec3f(.108,.066,.044)*roomLight*(1.+glint*2.);
    let result:vec3f=mix(flux,solder,pane.a);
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
    let pane:vec4f=cameo(vec2f(azimuth,mix(h0,h1,t0)),.068);
    let through:vec3f=mix(pane.rgb,vec3f(.81,.481,.205),.75)*(1.-.077*pane.a);
    return mix(vec3f(1.),through,smoothstep(-.46,-.23,slope0))*(1.-smoothstep(1.6,2.9,slope0));
}
@fragment fn fs(i:Vertex)->@location(0) vec4f {
    let p=i.p;let uv=i.uv;let m=i.materialBatch.x;let batchId=u32(i.materialBatch.y);
    let lookingGlass=batchId>=8u;
    var observer=scene.eye.xyz;
    if(lookingGlass){observer.x=2.*(-7.621)-observer.x;}
    var n=normalize(i.n);let v=normalize(observer-p);
    let tint=scene.lamp.rgb*scene.lamp.rgb;let level=scene.lamp.w;
    let cinema=scene.effects.z>.5;
    let hasPicture=scene.media.y>.5;
    let era=i32(scene.media.x);
    var a=i.base;var rough=.61;var shine=.046;
    var emission=vec3f(0.);
    let pitch=max(.00001,length(vec2f(dpdx(uv.y),dpdy(uv.y))));
    let pixelWidth=max(length(dpdx(p)),length(dpdy(p)));
    let widthUV=max(length(dpdx(uv)),length(dpdy(uv)));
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
    // The curtained living rooms face south. The woven fabric and
    // finite opening spread the sunlight and soften the edges of the pool.
    if((era==5 || era==6 || era==7) && scene.solar.y>0.){
        let sun=vec3f(-scene.solar.x,scene.solar.y,-scene.solar.z);
        let denRoom=1.-step(.5,abs(f32(era)-5.));
        let loftRoom=1.-step(.5,abs(f32(era)-7.));
        let span=max(0.,(p.z+2.61)/max(.045,-sun.z));
        let hit=p.xy+sun.xy*span;
        let centre=mix(2.48,2.09,denRoom)-.24*loftRoom;
        let size=vec2f(.435+.48*denRoom+.295*loftRoom,1.01+.24*denRoom-.2*loftRoom);
        let gap=size-abs(hit-vec2f(centre,1.68+.13*loftRoom));
        let blur=.062+span*(.23-.19*loftRoom);
        let apertureMask=smoothstep(-blur,blur,min(gap.x,gap.y))*smoothstep(.0,.22,-sun.z);
        let sunshine=mix(vec3f(.962,.89,.765),vec3f(1.,.402,.126),scene.sky.y);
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
    let fieldPitch=length(vec2f(dpdx(beamUV.y),dpdy(beamUV.y)));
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
            selfLight=vec3f(1.,.56,.216)*(pilot+scene.lamp.w*(1.62+.75*opal));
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
        var house=tint*scene.lamp.w*(.17+min(2.9,energy.x)*1.5);
        var stage=pigment*pigment*(house+.015+auditoriumLight);
        stage+=metal*(tint*scene.lamp.w*(.29*pow(max(0.,dot(reflect(-v,n),normalize(wallLamp-p))),18.)+.15*pow(max(0.,dot(reflect(-v,n),normalize(ceilingLamp-p))),32.))+.12*auditoriumLight);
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
            let wash=(.089+scene.lamp.w*(.86+.37*(1.-opening)))*vec3f(1.,.75,.59);
            let diffuse=(wash*fall+(.19*film*bounce+.52*auditoriumLight))*(.4+.60*graze);
            if (m==54) {
                stage=cloth*cloth*diffuse+cloth*(.011+.049*sheen);
            } else {
                stage=pigment*pigment*diffuse*(.55+.45*max(0.,n.z));
            }
        }
        if (m==55) {stage=vec3f(.00056,.00036,.00046)*(.21+scene.lamp.w);}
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
            stage+=vec3f(.073,.023,.024)*(.3+scene.lamp.w)*(.16+.94*sheen);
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
        stage+=selfLight+haze;
        // Compositor-only streams keep the native picture. Admit a faint
        // diffuse wash on nearby seats, away from the screen surround.
        var through=0.;
        if (!hasPicture && scene.media.z>.5 && p.z>-.9 && p.z<scene.eye.xyz.z && finish==224) {
            through=min(.16,.08*reception*bounce);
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
            let glow:f32=.021+.046*scene.lamp.w+.029*day;
            roomMirror=vec3f(.78,.85,1.)*glow+band*(.22*scene.lamp.w*scene.lamp.rgb+.14*scene.effects.w*diffuser(0.,.5+.28*topHit.x));
        }
        return vec4f(radiance*(1.-.64*fresnel)+roomMirror*fresnel,1.);
    }
    if m==52 {
        let materialId=i32(i.base.b*255.+.5);
        if era==10 && materialId>=151 && materialId<=170 {
            let table=stillTable(i,p,v,n,uv,materialId,skylight,windowSun,pixelWidth);
            return vec4f(sqrt(max(vec3f(0.),table)/(1.+table*.73)),1.);
        }

        var photo=tex(plate,uv);
        let seam=min(uv.x,1.-uv.x);
        if seam<.022 && uv.x>=0. && uv.x<=1. {photo=mix(photo,tex(plate,vec2f(1.-uv.x,uv.y)),.5*(1.-smoothstep(0.,.022,seam)));}
        let ray=p-select(select(vec3f(0.,1.211,.714),vec3f(0.,1.278,.13),scene.media.x==10.),vec3f(0.,1.54,.48),era==9);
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
        // Nyquist fade for baked yarn and cane. UV measures material repeats.
        let yarn=abs(i.base.b-.235)<.002;
        let cane=abs(i.base.b-.196)<.002;
        if yarn || cane {
            let q=fract(uv);
            let footprintUV=clamp(widthUV*.28,.001,.065);
            var fibre=vec3f(0.);
            for(var j=0;j<4;j++){
                let d=vec2f(f32(j%2)-.5,f32(j/2)-.5)*2.*footprintUV;
                if yarn {fibre+=vec3f(swatch(q+d,vec2f(0.)))*.25;}
                else {fibre+=tex(painting,vec2f(.001)+fract(q+d)*.998)*.25;}
            }
            // The bake is six courses high. Align dye changes to chain
            // spaces, with one row of interlocking scallops at each change.
            let fine:f32=1.-smoothstep(.026,.173,widthUV);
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
                photo=clothTone*(.92+fleck)*skirt*(1.-.61*shadow-.19*table);
            }
        }
        let paths=i.transport*i.transport;
        var indirect=paths/max(vec4f(.02),1.-paths);
        var brightness=clamp(.59+1.06*paths.x,.55,1.27);
        // Cycles camera uses a 2.6-wide frustum. Project metres, independent
        // of device orientation, zoom, screen shape and current gaze.
        let lens=ray.xy*vec2f(1.,-12./7.)/max(.001,-ray.z*2.6);
        let weight=(1.-smoothstep(.44,.5,max(abs(lens.x),abs(lens.y))))*
            step(.001,-ray.z);
        if(weight>0. && era!=5){
            let tile=vec2f(f32((era-5)%2),f32((era-5)/2));
            let field=tex(lightmap,(tile+clamp(.5+lens,vec2f(.002),vec2f(.998)))/vec2f(2.,3.));
            let flux=field*field;
            brightness=mix(brightness,.22+1.8*field.r,weight*.48);
            indirect.y=mix(indirect.y,flux.g*1.8,weight*.56);
        }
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
        if(era==10 && (finish==105 || finish==223)){
            // Nap changes direction in the folds and catches window light.
            let accent:f32=step(222.5,f32(finish));
            let shade:vec3f=mix(vec3f(.144,.161,.202),vec3f(.301,.16,.212),accent);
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
        if scene.media.w>.5 && scene.stripBox.z>0. && !cinema && scene.phosphor[1].w==0. &&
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
        let crt=scene.phosphor[1].w>0.;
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
            let metal=finish==216;
            let polished=finish==255 || finish==217;
            let roughness=select(select(.69,.28,polished),.34,metal);
            let f0=select(vec3f(.04),vec3f(.68,.40,.16),metal);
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
            let den=1.-step(.5,abs(scene.media.x-5.));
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
            var white=scene.lamp.rgb*level;
            var light=white*(.072+gain*1.24)+skylight*min(indirect.y,1.36);
            if(crt){light+=tubeLight;}else if(hasPicture){light+=pictureLight;}
            var reflected=reflect(-v,n);
            var flux=paint*paint*(light+2.48*windowSun+.002);
            if(finish==200){
                var filament=.48+.52*abs(dot(n,v));
                flux+=white*vec3f(4.72,4.24,3.625)*filament;
            }
            if(finish==197 || finish==198){
                var key=lamp(source-p,n,v,gloss)+lamp(overhead-p,n,v,gloss);
                var grazing=pow(1.-clamp(abs(dot(n,v)),0.,1.),5.);
                var fresnel=mix(paint*paint,vec3f(1.),grazing);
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
                flux+=paint*paint*(i.ledFlux*.8+i.edgeLight*.51*min(indirect.w,1.6));
            }
            if(finish!=200){flux+=bounce.rgb*(.037+paint*.68);}
            let trimMask=min(.97,spillMask*(.38*bounce.a+.21/(1.+103.*coveDist*coveDist)));
            return vec4f(sqrt(flux/(1.+flux*.69))*(1.-trimMask),1.-trimMask);
        }
        if(finish==191 || finish==192 || finish==193){brightness=.24+1.61*paths.x;}
        if finish==194 {
            let bulbLight=.03+scene.lamp.rgb*level*(3.8+2.6*max(dot(n,v),0.));
            return vec4f(sqrt(bulbLight/(1.+bulbLight*.73)),1.);
        }
        if(finish==189){return pendant(p,n,uv,pixelWidth);}
        if(finish==250){
            // Warm pressed opal under the pendant, brighter on axis.
            let d0:vec2f=p.xz-vec2f(5.35,1.03);
            let r0:f32=length(d0);
            let prism:f32=.986+.014*sin(297.*r0)*(1.-smoothstep(.002,.012,pixelWidth));
            let fall0:f32=prism*(.45+.93*exp(-19.*dot(d0,d0)))*(1.-.5*smoothstep(.279,.315,r0));
            let milk0:vec3f=vec3f(.93,.732,.461)*(.013+scene.lamp.rgb*scene.lamp.w*fall0);
            return vec4f(sqrt(milk0/(1.+.72*milk0)),1.);
        }
        if(finish==190){
            let fleck:f32=grain(floor(uv*vec2f(340.,102.)));
            let mu:f32=clamp(abs(dot(n,v)),0.,1.);
            let thickness:f32=(.887+.182*fleck+.046*sin(145.*uv.x+27.*uv.y))/sqrt(.567+.433*mu*mu);
            let surface:vec3f=exp(log(vec3f(.94,.763,.53))*thickness);
            let bulb=2.13*level/(1.+4.84*(uv.y-.49)*(uv.y-.49));
            let lit=surface*scene.lamp.rgb*bulb;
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
            let warm=mix(vec3f(1.),scene.lamp.rgb,.48)*level;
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
                    result+=i.ledFlux*albedo+i.edgeLight*(albedo*(min(indirect.w,1.)+.11*ledLight.x)+shine*.17*ledLight.y);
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
            let lamps=mix(vec3f(1.),scene.lamp.rgb,.57)*(.16+brightness);
            var result=finishColor*(outside+3.1*windowSun+level*lamps+.015);
            let fresnel=pow(1.-clamp(abs(dot(n,v)),0.,1.),4.);
            result+=frame*(.003+.026*fresnel)*(level*lamps+outside*.32);
            let canRay:vec3f=vec3f(1.44*sign(p.x),1.994,.735)-p;
            let canD:f32=length(canRay);
            let beam:f32=pow(clamp(canRay.y/max(.001,canD),0.,1.),3.)*max(0.,dot(n,canRay))/(.088+canD*canD);
            let jamb:f32=abs(abs(p.x)-1.755);
            let lining:f32=exp(-36.*jamb)*smoothstep(.16,.62,p.z);
            result+=finishColor*scene.lamp.rgb*scene.lamp.w*.63*beam;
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
                    result+=finishColor*i.ledFlux*.49+i.edgeLight*(.155*wash+.025*min(1.,indirect.w))*(1.-.73*frame);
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
                photo=vec3f(.351,.417,.086)*(.63+.411*pair0+.271*bloom0+.194*span0)+vec3f(.119,.092,.021)*vein0;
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
                let st:vec2f=p.xz+.009*vec2f(lay,ripples(p.zx*11.));
                let brushed:f32=abs(dot(v,normalize(n+vec3f(.18*lay,.11,.08))));
                let relief:f32=1.-smoothstep(.0016,.0087,pixelWidth);
                // Contact shadows follow the two different seat footprints.
                let rightFoot=p.xz-vec2f(2.05,-1.205);
                let leftFoot=p.xz-vec2f(-2.01,-1.193);
                let localFoot=vec2f(dot(rightFoot,vec2f(.793,.609)),dot(rightFoot,vec2f(-.609,.793)));
                let overhang=max(abs(localFoot)-vec2f(.39,.337),vec2f(0.));
                let baseShade=blob(overhang*9.)+blob(max(0.,length(leftFoot)-.354)*vec2f(8.1,0.));
                let pedestal=p.xz-vec2f(1.641,-2.228);
                let weight=(1.-.67*min(1.,baseShade))*(1.-.78*blob(pedestal*3.78));
                let fade:f32=1.-smoothstep(.001,.005,pixelWidth);
                let loopPile:f32=swatch(st/.096,vec2f(0.,1.));
                let edge:f32=1.-.61*exp(-abs(radius-1.315)*56.);
                photo=vec3f(.471,.369,.269)*weight*edge*(.918+.174*lay+.078*(1.-brushed)+(.18+.82*fade)*.97*(loopPile-.58));
                if(finish==241){
                    let deep:f32=swatch(st/.192,vec2f(1.,0.));
                    let tips:f32=swatch((st+vec2f(-st.y,st.x)*.063)/.188,vec2f(1.,0.));
                    let loft:f32=(deep*.74+tips*.26-.54)*relief;
                    let flax:f32=.14+.29*lay+.081*ripples(p.xz*39.)+loft;
                    let colour:vec3f=mix(vec3f(.459,.16,.042),vec3f(.844,.397,.082),clamp(flax,0.,1.));
                    photo=colour*(.912+.097*brushed+.74*loft)*(.76+.24*abs(n.y))*weight;
                }
                if(finish==241){
                    // Two offset, nonparallel tufts keep the long pile from
                    // forming regular combs. The rim is separate geometry.
                    let yaw0:vec2f=vec2f(st.x*.88+st.y*.475,st.y*.88-st.x*.475);
                    let locks:vec3f=denRepeat(vec2f(258.,130.),vec2f(239.,59.),st*vec2f(1.29,3.86));
                    let tips0:vec3f=denRepeat(vec2f(258.,130.),vec2f(239.,59.),yaw0*vec2f(1.98,5.062));
                    let dye0:vec3f=(.71*locks+.29*tips0)*vec3f(1.179,1.219,1.513);
                    photo=mix(photo,dye0*weight,.76)*(.94+.139*lay);
                }else{
                    let loops:vec3f=denRepeat(vec2f(354.,2.),vec2f(103.,27.),st*vec2f(1.89,5.27));
                    photo=mix(photo,loops*vec3f(1.233,1.35,1.476)*weight*edge,.75);
                }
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
            else if(finish==219){
                let stock=grain(vec2f(floor(uv.x*850.),floor(p.y*1.72)));
                let label=1.-smoothstep(.009,.031,abs(fract(p.y*1.7)-.23));
                photo=mix(vec3f(.151,.083,.044),vec3f(.86,.769,.58),stock)*(.76+.24*abs(n.z))+.11*label;
                let mill0:f32=grain(floor(uv*vec2f(3478.,647.)));
                let foil0:f32=step(.67,stock)*step(.64,mill0)*smoothstep(.47,.48,fract(p.y*1.70));
                photo=photo*vec3f(1.049,.919,.773)*(.946+.115*mill0)+vec3f(.21,.102,.031)*foil0;
            }else if(finish==242){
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
        if(finish==219 && era!=5){
            // The atlas records are tilted in the photograph. Pick the ink
            // from the same spine at a fixed height to avoid a second tilt.
            let refY=mix(.482,.364,step(6.5,f32(era)));
            let paper=grain(floor(vec2f(p.x+p.z,p.y)*275.));
            let ink=tex(plate,vec2f(uv.x,refY));
            photo=mix(ink,photo,.24)*(.93+.13*paper);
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
                let radial0:f32=length(recess0);
                let chair0:f32=length(vec2f(max(abs(recess0.x),abs(recess0.y))-.65,min(abs(recess0.x),abs(recess0.y))));
                photo*=1.-.52*exp(-radial0*radial0*3.1)-.45*exp(-chair0*chair0*13.);
                brightness+=.38*exp(-radial0*radial0*.83);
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
        let energy=(.009+1.55*level*brightness)*mix(vec3f(1.),scene.lamp.rgb,vec3f(.41));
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
            room=fixtures(pixel,photo,level,scene.lamp.rgb)*shade*brightness+level*grazing*vec3f(.041,.032,.025);
            let panel=abs(uv.x-.5);
            let overhead=1.-smoothstep(.235,.324,uv.y);
            let side=smoothstep(.136,.174,panel)*(1.-smoothstep(.32,.395,panel)*(1.-overhead));
            let chroma=select(min(photo.b,photo.r)-photo.g,min(photo.g,photo.b)-photo.r,uv.x<.5);
            let luminous=side*smoothstep(.012,.105,chroma);
            let trim=(1.-smoothstep(.134,.157,panel));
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
                room+=vec3f(1.31,.881,.461)*outputLux*level*scene.lamp.rgb;
            }else{
                room+=(photo*photo+.19)*level*scene.lamp.rgb*vec3f(1.86,1.71,1.47);
            }
        }
        if abs(i.base.b-.608)<.003 {room*=.58+.63*abs(dot(n,normalize(vec3f(-.42,.83,.32))));}
        // These coefficients are in world space. Fixture and exterior
        // terms are independent of the decoder and the viewer direction.
        let diffuse=photo*photo*.94+vec3f(.004);
        let sky=skylight;
        room+=diffuse*(sky*min(indirect.y,1.3)+windowSun*2.95);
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
            room=glow*scene.lamp.rgb*level+green*green*sky*indirect.y;
            room+=scene.lamp.rgb*level*rim*.006;
            photo=green;
        }
        if era==7 && ((p.x>1.43 && p.z< -2.665 && p.y>1.1) || (abs(p.x-3.05)<.001 && uv.x<.855 && uv.y>.282 && uv.y<.526)) {
            let pane=photo*vec3f(.91,.94,1.);
            let skyTint=vec3f(.287,.451,.624)*(1.-smoothstep(1.65,3.2,p.y)*.22);
            let daylight=mix(pane,skyTint*vec3f(1.,1.-.24*gold,1.-.51*gold)+min(photo,vec3f(.35))*.33,scene.sky.x)+.7*twilight+vec3f(.27,.084,.018)*gold;
            room=daylight*daylight;
        }
        if(era==5 && scene.lamp.w>.001 && p.x>3.80 && p.z> -1.12){
            // Spectral correction of the traced, neutral practical. Other
            // sources and the direct cone below the shade stay independent.
            let toBulb:vec3f=vec3f(5.35,1.881,1.03)-p;
            let flux:f32=max(0.,dot(n,normalize(toBulb)))/(.12+dot(toBulb,toBulb));
            let through:vec3f=pendantBeam(p);
            let visibility:f32=min(1.,2.03*indirect.x);
            let factor:f32=min(.86,flux*1.35)*visibility;
            let warm:vec3f=scene.lamp.rgb*scene.lamp.w*diffuse;
            room=max(vec3f(0.),room+warm*(through-vec3f(.49))*factor);
        }
        // Approximate the broad brass highlights by reflecting the actual
        // lamp positions and the bright table beneath the reading dome.
        if(era==5 && (finish==216 || finish==217 || finish==244 || finish==247)){
            let ray1:vec3f=reflect(-v,n);
            let edge1:f32=pow(1.-clamp(abs(dot(v,n)),0.,1.),4.);
            let metal0:f32=step(.5,abs(f32(finish)-217.));
            let gloss0:f32=.26+metal0*.08;
            let br:vec3f=mix(vec3f(1.),vec3f(.937,.721,.318),metal0);
            let practical:f32=lamp(vec3f(-3.177,1.205,-.78)-p,n,v,gloss0).y+lamp(vec3f(5.35,1.881,1.03)-p,n,v,gloss0).y;
            let rail0:f32=.014+.049*edge1+.068*pow(max(0.,1.-abs(ray1.y+.42)),6.);
            let strip0:f32=pow(max(0.,dot(ray1,normalize(vec3f(.14,.16,-1.)))),38.);
            let rim0:f32=pow(max(0.,dot(ray1,normalize(vec3f(-.7,.53,-.4)))),57.);
            room+=scene.lamp.rgb*level*br*(min(.62,practical*.32)+(rail0+.48*strip0+.38*rim0)*(.21+.79*metal0));
        }
        if(era==5 && finish==216 && p.x< -2.2 && p.y>.71 && p.y<1.44 && p.z> -1.03 && p.z< -.535){
            // Polished dome. The bright lower rolled edge catches the
            // reflected table, with a narrow highlight from the ceiling.
            let refl0:vec3f=reflect(-v,n);
            let apex0:f32=pow(max(0.,dot(refl0,normalize(vec3f(2.46,1.85,.11)))),21.);
            let horizon0:f32=exp(-13.*abs(refl0.y+.38));
            let lip0:f32=exp(-abs(p.y-1.211)*210.);
            room+=scene.lamp.w*scene.lamp.rgb*vec3f(1.,.679,.27)*(1.97*apex0+.225*horizon0+.56*lip0);
        }
        if(era==5 && (finish==216 || finish==217)){
            // The short lamp stem, glazed pottery and rolled brass foot
            // collect different highlights from the linen shade and dome.
            let br0:vec3f=reflect(-v,n);
            let brass0:f32=step(.5,abs(f32(finish)-217.));
            let light0:vec3f=normalize(vec3f(-3.177,1.205,-.78)-p);
            let light1:vec3f=normalize(vec3f(1.641,1.627,-2.228)-p);
            let glaze0:f32=pow(max(0.,dot(br0,light0)),60.)+pow(max(0.,dot(br0,light1)),33.);
            let glaze1:f32=pow(max(0.,dot(br0,normalize(vec3f(-.62,.39,.484)))),91.);
            let streak0:f32=pow(max(0.,1.-abs(br0.y-.11)),11.);
            let sweep0:f32=pow(max(0.,1.-abs(br0.x-.16)),9.)*smoothstep(-.39,.42,br0.z);
            let dazzle0:f32=.27*streak0+.19*sweep0+1.16*glaze0+.83*glaze1;
            let metal1:vec3f=mix(vec3f(1.,.87,.766),vec3f(1.,.717,.291),brass0);
            room+=scene.lamp.rgb*metal1*level*dazzle0*(.355+.813*brass0);
            if(p.x< -2.29 && p.y>.698 && p.y<1.43 && p.z> -1.03 && p.z< -.535){
                let band1:f32=exp(-abs(p.y-1.214)*133.)+exp(-abs(p.y-.713)*101.);
                let column1:f32=exp(-abs(br0.x+.36)*17.)+exp(-abs(br0.x-.61)*29.);
                room+=scene.lamp.rgb*level*metal1*(.44*band1+column1*(.529+.51*band1));
            }
        }
        // Use the calibrated practicals for varnish, aged brass and glaze.
        // Woven cane has a much broader and weaker lobe than the lacquer.
        if finish==255 || finish==216 || finish==217 || finish==218 || finish==219 || cane {
            var properties=vec3f(.47,.035,.046);
            if cane {properties=vec3f(.81,.012,.009);}
            if finish==216 {properties=vec3f(.35,.32,.22);}
            if finish==217 {properties=vec3f(.27,.055,.17);}
            if(finish==218){properties=vec3f(.54,.036,.022);}
            if(finish==219){properties=vec3f(.62,.026,.014);}
            let key=lamp(source-p,n,v,properties.x)+lamp(overhead-p,n,v,properties.x);
            let specTint=mix(vec3f(1.),vec3f(1.,.68,.32),1.-step(.5,abs(i.base.b*255.-216.)));
            room+=specTint*scene.lamp.rgb*level*min(properties.z,key.y*properties.y);
            // A polished surface can catch the window and the moving picture
            // even with the house lights at zero. Occlusion follows the bake.
            let reflected=reflect(-v,n);
            let gloss=1.-properties.x;
            let rim=pow(1.-clamp(abs(dot(n,v)),0.,1.),5.);
            let response=gloss*mix(properties.y,1.,rim);
            let windowAxis=abs(reflected.x);
            room+=skylight*response*min(indirect.y,.78)*windowAxis*windowAxis;
            if(hasPicture && !crt){
                var center=scene.panelBox.xyz+vec3f(0.,.722,cabinetZ());
                var size=vec2f(scene.panelBox.w,-scene.panelBox.w*scene.aperture.x/scene.aperture.y);
                var glossRay=displayRay(i,p,reflected,center,size,.034+.32*properties.x);
                room+=specTint*response*glossRay*i.screenFlux.a*scene.effects.w;
            }
        }
        if hasPicture && !crt {
            var pigment=mix(diffuse,photo*vec3f(.59,.63,.7),.29);
            room+=pigment*pictureLight;
            if scene.media.w>.5 {room+=diffuse*(i.edgeLight*min(indirect.w,2.)*.47+i.ledFlux*min(1.,.18+3.*indirect.w));}
        }
        if(crt && hasPicture){
            // Correct the colour cast of tungsten-lit reference materials
            // before modulating them by light from the playing picture.
            let pigment=mix(diffuse,photo*vec3f(.53,.74,.95),.46);
            room+=pigment*tubeLight*contact+tubeSpec;
            if(era==5 && (weave || yarn || rug || finish==241)){
                let grazed:f32=pow(1.-clamp(abs(dot(n,v)),0.,1.),3.);
                room+=photo*tubeLight*(.022+.17*grazed)*contact;
            }
        }
        if(era==10 && (finish==105 || finish==223 || rug)){
            // Soft grazing light on short fibres, with the same visibility
            // and angular energy distribution as the diffuse receiver.
            let fuzz:f32=pow(1.-clamp(abs(dot(n,v)),0.,1.),3.);
            let clothLight:vec3f=pictureLight*.44+skylight*min(indirect.y,.84)+scene.lamp.rgb*scene.lamp.w*min(indirect.x,1.4);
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
            room+=i.ledFlux*scatter*(.57+photo)*(.76+.24*min(1.,indirect.w));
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
            let direct=scene.lamp.rgb*scene.lamp.w*(.18+1.55*min(1.,indirect.x))+.055;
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
        if m==26 && i.base.b<.5 {
            let q=max((abs(uv-.5)-vec2f(.429,.407))/vec2f(.071,.093),vec2f(0.));
            if dot(q,q)>1. {return vec4f(.039,.035,.033,1.);}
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
        let delta=fract(scan)-.5;
        let sigma2=.064+footprint*footprint/12.;
        let beam=exp(-.5*delta*delta/sigma2);
        let shade=(1.-.046*raster)*mix(1.,.60+.40*beam,modulation);
        let phosphor=beamUV-vec2f(0.,modulation*delta/fields);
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
        let transmission=select(1.,scene.feet.y,cinema)*paneThrough*shade*(1.-glint)*(1.-.17*border-veil);
        let pictureUV=(phosphor-.5)*scene.rasterScale.xy+.5;
        let outside=any(abs(pictureUV-.5)>vec2f(.5));
        let heritage=m==26 && era==5 && i.base.b>.5;
        var reflection=glint*scene.lamp.rgb+veil*vec3f(.86,.94,1.);
        if heritage {
            // The original glass island follows the faceplate, never the
            // distorted beam, line pitch, film crop or decoder's UVs.
            let coating=denSample(vec2f(352.5,40.5),vec2f(111.,83.),uv);
            // Box-correct the reflected eye ray to the Den probe. Use the
            // actual point on the crown, including cabinet rotation.
            let wall=mix(vec3f(-3.8,0.,-2.68),vec3f(7.02,3.2,3.44),step(vec3f(0.),reflected));
            let t=abs(wall-p)/max(abs(reflected),vec3f(.00001));
            let ray=normalize(p+reflected*min(t.x,min(t.y,t.z))-vec3f(-.12744,1.227,-1.743));
            let angle=vec2f(atan2(ray.x,ray.z)*.15915494,-asin(clamp(ray.y,-1.,1.))*.31830989)+.5;
            let env=denSample(vec2f(261.,196.5),vec2f(246.,55.),angle).r;
            let reflectedLux=.22*env*env/max(.055,1.-env*env);
            let house=level*(vec3f(.27)+.73*tint);
            // The phosphor backing sees diffuse room light. The polished
            // surface above it preserves the contrast of lights and shade.
            let lip=max(abs(uv.x-.5),abs(uv.y-.5));
            let visible=1.-.60*smoothstep(.433,.511,lip);
            let fill=vec3f(.054)+.203*skylight+level*(.52+.10*tint);
            let backing=coating*coating*fill*visible;
            let reflectedRoom=house*(.015+8.5*reflectedLux)+.13*skylight;
            let spec=fresnel*reflectedRoom;
            reflection=sqrt(backing+spec/(1.+spec))+scene.lamp.rgb*glint;
        }
        if outside {
            if heritage {return vec4f(reflection,1.);}
            return vec4f(reflection+vec3f(.012,.015,.014)*paneThrough,1.);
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
            let reflected=diffuser(1.,p.x*.2+.5);
            incident+=reflected*(.26+.48*max(0.,n.y-n.z));
        }
    }
    var lipGlow=0.;
    // The inner lip sees the nearby phosphor through the edge of the glass.
    // Measure from the face in cabinet space, including the asymmetric bezel.
    if (batchId==1u && (hasPicture || scene.media.z>.5) && scene.media.w>.5 && scene.phosphor[1].w>0.) {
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
    let lit=(a*a*incident+shine*l.y*level*tint)+emission;
    return vec4f(sqrt(lit/(1.+.37*lit))*(1.-lipGlow),1.-lipGlow);
}

// Same metre-scale geometry and camera as the WebGL / XR path.
struct Scene {
    project: mat4x4f, view: mat4x4f, eye: vec4f, lamp: vec4f, feet: vec4f,
    media: vec4f, effects: vec4f, visitors: array<vec4f,5>,aperture:vec4f,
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
    @location(7) @interpolate(flat) cell0:vec3f,
    @location(8) @interpolate(flat) cell1:vec3f,
    @location(9) @interpolate(flat) cell2:vec3f,
    @location(10) @interpolate(flat) cell3:vec3f,
    @location(11) @interpolate(flat) cell4:vec3f,
    @location(12) @interpolate(flat) cell5:vec3f,
    @location(13) range:f32,
}
@vertex fn vs(@location(0) point:vec3f, @location(1) n:vec3f, @location(2) uv:vec2f,
    @location(3) material:f32, @location(4) base:vec3f, @builtin(instance_index) batch:u32)->Vertex {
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
        edgeLight=perimeterColor(p-scene.eye.xyz);
    }
    var patches:array<vec3f,6>;
    var range=1.;
    if material==52. && scene.media.x==10. {
        range=length(p-vec3f(0.,1.278,.13));
        if scene.media.y>.5 {
            for(var index=0;index<6;index++){
                patches[index]=radiance(vec2f(f32(index%3),f32(index/3)));
            }
        }
    }
    return Vertex(clip,p,turn*n,uv*range,i32(material+.5),tint,batch,edgeLight,
        patches[0],patches[1],patches[2],patches[3],patches[4],patches[5],range);
}
fn tex(t:texture_2d<f32>,q:vec2f)->vec3f {
    return textureSampleLevel(t,linearSampler,q,0.).rgb;
}
// Use the same six area emitters as the offline integrator. Samples
// never leave the GPU. Squaring approximates the video transfer curve.
fn radiance(cell:vec2f)->vec3f {
    var sum=vec3f(0.);
    for(var j=0;j<3;j++){
        for(var k=0;k<3;k++){
            let q=(cell+(vec2f(f32(k),f32(j))+.5)/3.)/vec2f(3.,2.);
            let rgb=tex(movie,q);
            sum+=rgb*rgb;
        }
    }
    return sum/9.;
}
fn blob(q:vec2f)->f32 {return 1./(1.+dot(q,q));}
fn grain(x:vec2f)->f32 {
    var a=fract(x.xyx*vec3f(.1031,.103,.0973));
    a+=dot(a,a.yzx+33.33);
    return fract((a.x+a.y)*a.z);
}
fn exposure(tile:i32,uv:vec2f)->vec3f{
    let index=vec2f(f32(tile%4),f32(tile/4)+scene.media.x*2.);
    return tex(lightmap,(index+clamp(uv,vec2f(.006),vec2f(.994)))/vec2f(4.,8.));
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
fn pane(p:vec2f)->bool {
    let west=p.x>167. && p.x<441. && p.y>235.+(p.x-166.)*.292 && p.y<559.-(p.x-166.)*.105;

    if !west {
        return false;
    }
    if (p.x>242. && p.x<262.) || (p.x>325. && p.x<345.) || (p.x>390. && p.x<407.) {return false;}
    let shade=footprint(p,vec2f(313.,432.),vec2f(29.,25.))<1. && p.y<438.;
    let stem=abs(p.x-313.)<2.8 && p.y>430. && p.y<520.;
    let table=footprint(p,vec2f(316.,534.),vec2f(53.,9.))<1. || (p.y>504. && p.y<540. && p.x>285. && p.x<346.);
    let foliage=p.x<244. && p.y>393.+(p.x-194.)*.14 && p.y<467.;
    let planter=p.x<260. && (p.y>511. || (abs(p.x-201.)<13. && p.y>455.));
    return !(shade || stem || table || planter || foliage);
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
    let p=i.p;let uv=i.uv/i.range;let m=i.m;
    var n=normalize(i.n);let v=normalize(scene.eye.xyz-p);
    let tint=scene.lamp.rgb*scene.lamp.rgb;let level=scene.lamp.w;
    let cinema=scene.effects.z>.5;
    let hasPicture=scene.media.y>.5;
    let era=i32(scene.media.x);
    var a=i.base;var rough=.61;var shine=.046;
    var emission=vec3f(0.);var baked=vec3f(1.);
    let pitch=max(.00001,length(vec2f(dpdx(uv.y),dpdy(uv.y))));
    if m==53 {
        let view=tex(waterfront,uv);
        // High transmission head-on and increasing Fresnel loss at grazing angles.
        let mu=clamp(max(abs(v.x),abs(v.z))*.86+.14,0.,1.);
        let f=.044+.956*pow(1.-mu,5.);
        let skyline=view*vec3f(.81,.868,.927)*(1.-f*.64);
        return vec4f(skyline+f*vec3f(.018,.026,.04),1.);
    }
    if m==52 {
        var photo=tex(plate,uv);
        let seam=min(uv.x,1.-uv.x);
        if seam<.022 {photo=mix(photo,tex(plate,vec2f(1.-uv.x,uv.y)),.5*(1.-smoothstep(0.,.022,seam)));}
        let ray=p-scene.eye.xyz;
        var contact=1.;
        if ray.y<-.001 && scene.feet.x>0. {
            let floorHit=scene.eye.xz+ray.xz*((.722-scene.eye.y)/ray.y)-vec2f(0.,-1.59);
            let c=cos(scene.eye.w);let s=sin(scene.eye.w);
            let pos=abs(mat2x2f(vec2f(c,s),vec2f(-s,c))*floorHit-vec2f(0.,scene.feet.y));
            let toe=max(vec2f(abs(pos.x-scene.feet.x)-scene.feet.z,pos.y-scene.feet.w),vec2f(0.));
            let hull=max(pos-vec2f(scene.feet.x+scene.feet.z,scene.feet.w),vec2f(0.));
            contact=(1.-.68*blob(hull*12.))*(1.-.92*blob(toe*74.));
        }
        let energy=(.028+1.55*level)*mix(vec3f(1.),scene.lamp.rgb,vec3f(.41));
        var room=photo*photo*contact*energy;
        // Relight the inlaid strips and their existing indirect spill.
        // The side masks isolate the photographed teal and magenta light
        // from the grooves, cones and wood. The ledge faces the bottom edge.
        if era==10 {
            let pixel=uv*vec2f(1774.,887.);
            // Seven glazed bays wrap behind the seat. Resolve the frame
            // in the tangent plane of each bay, continuous across +/- pi.
            if ray.z>-.031*abs(ray.x) && textureDimensions(waterfront,0).x>1u {
                let angle=atan2(ray.x,ray.z);
                let bay=fract(angle/.44+.5)-.5;
                let height=ray.y/(length(ray.xz)*cos(.44*bay));
                let jamb=min(1.54-abs(angle),(.5-abs(bay))*.44);
                let gap=min(jamb,min(.437-height,.428+height));
                if gap>.011 {discard;}
                if height<.534 && height>-.514 {
                    let glint=exp(-abs(gap-.006)*640.)+.6*exp(-abs(gap+.011)*280.);
                    let bevel=.012+.017*smoothstep(.0,.01,gap);
                    let metal=vec3f(.63,.77,.94)*(bevel+glint*.072);
                    let cove=exp(-abs(height-.493)*236.)*level*vec3f(.86,.461,.193);
                    return vec4f(metal*(.63+level)+cove,1.);
                }
                if height<=-.514 {
                    // Project the upholstered return across the back, where
                    // the source panorama meets behind the camera.
                    let seat=vec2f(.5+angle*.159,.849+.147*smoothstep(.56,2.8,-height));
                    let cloth=tex(plate,seat);
                    photo=mix(photo,cloth,1.-smoothstep(.74,1.52,abs(angle)));
                }
            }
            if pane(pixel) && !(pixel.x<287. && pixel.y>352. && photo.g>photo.b+.023 && photo.g>photo.r+.017){
                if textureDimensions(waterfront,0).x>1u {discard;}
                return vec4f(photo,1.);
            }
            var visibility=1.;
            // Project one continuous, higher-resolution material over the
            // table, bouquet, reflected stems, contact shadows and carpet.
            // The reference view looks down 0.55556 radians from the seat.
            let depth=-.5274154*ray.y-.8496076*ray.z;
            let detail=.5+vec2f(.7858782*ray.x,1.4647192*(.5274154*ray.z-.8496076*ray.y))/max(.001,depth);
            let bounds=abs(detail-vec2f(.5,.482));
            let feather=(1.-smoothstep(.374,.494,bounds.x))*(1.-smoothstep(.282,.358,bounds.y));
            if depth>.001 && feather>.001 && textureDimensions(stillLife,0).x>1u {
                let stepSize=clamp(pitch*1.23,.00016,.0042);
                let du=vec2f(.29,.17)*stepSize;
                let dv=vec2f(-.09,.54)*stepSize;
                let still=.25*(tex(stillLife,detail+du)+tex(stillLife,detail-du)
                     +tex(stillLife,detail+dv)+tex(stillLife,detail-dv));
                visibility=.25*(textureSampleLevel(stillLife,linearSampler,detail+du,0.).a+textureSampleLevel(stillLife,linearSampler,detail-du,0.).a
                    +textureSampleLevel(stillLife,linearSampler,detail+dv,0.).a+textureSampleLevel(stillLife,linearSampler,detail-dv,0.).a);
                photo=mix(photo,still*vec3f(.962,.997,1.046),feather);
            }
            room=fixtures(pixel,photo,level,scene.lamp.rgb);
            // RGB channels hold left, middle, right transfer. Rows encode
            // the upper and lower halves of the display respectively.
            if hasPicture {
                let sample=vec2f(uv.x,clamp(uv.y*.5,.001,.499));
                let high=tex(transferMap,sample);
                let low=tex(transferMap,sample+vec2f(0.,.5));
                let scale=1.702*1.702/max(.001,-scene.aperture.x*scene.aperture.y*1.67*.94);
                let incident=(mat3x3f(i.cell0,i.cell1,i.cell2)*(high*high)
                             +mat3x3f(i.cell3,i.cell4,i.cell5)*(low*low))*(scale/3.);
                let reflectance=min(vec3f(.81),.013+.058*i.base+photo*.28+photo*photo*1.88);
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
                    if marble>.001 && ray.y<-.01 {
                        let samplePoint=scene.eye.xyz+ray*((.731-scene.eye.y)/ray.y);
                        let reflected=vec3f(ray.x,-ray.y,ray.z);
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
        if ray.z<-.001 && scene.media.w>.5 && scene.aperture.x>0. && abs(scene.eye.w)<.14 {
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
        a=tex(atlas,(vec2f(f32(m%4),f32(m/4))+clamp(q,vec2f(.003),vec2f(.997)))*.25);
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
    let table=abs(p.y-.722)<.002 && n.y>.94 && abs(p.x)<1.42 && p.z<0.;
    if era>=0 && !cinema && i.batch==0u {
        if m==25 || m==18 {baked=exposure(0,p.xz/vec2f(6.,5.)+.5);}
        else if p.y>3.189 && n.y<-.9 {baked=exposure(1,p.xz/vec2f(6.,5.)+.5);}
        else if m==32 {
            if abs(n.z)>.95 {baked=exposure(select(3,2,p.z<0.),vec2f(p.x/6.+.5,p.y/3.2));}
            else {baked=exposure(select(5,4,p.x<0.),vec2f(p.z/5.+.5,p.y/3.2));}
        } else if m==17 && table {baked=exposure(6,vec2f(p.x/2.83+.5,(p.z+2.28)/1.38));}
        else if p.y<.72 && abs(p.x)<1.42 && abs(p.z+.925)<.06 {baked=exposure(7,vec2f(p.x/2.83+.5,p.y/.72));}
        if m==32 && p.z< -2.49 {
            var st=vec2f(p.x/4.+.5,(3.15-p.y)*.244);
            if era==0 {st.x+=.044;if st.x>.305 && st.x<.782 && st.y<.248 {st.y=.499-st.y;}}
            a=mix(a,tex(plate,st)*1.45,smoothstep(0.,.09,min(st.x,1.-st.x))*smoothstep(0.,.08,.61-st.y));
        }
        if m==17 && table {
            let desk=vec4f(.645,.684,.679,.69)[era];
            a=tex(plate,vec2f(.5+p.x*.337,desk+(p.z+1.59)*.045))*1.29;rough=.39;
        }
        if m==24 && p.y<.655 && abs(p.x)<1.42 && p.z<0. {a=tex(plate,vec2f(.5+p.x*.342,.737+.23*uv.y))*1.85;}
    }
    var occlusion=.15+.85*baked.r*baked.r;
    if table && i.batch==0u {
        let c=cos(scene.eye.w);let s=sin(scene.eye.w);
        let q=abs(mat2x2f(vec2f(c,s),vec2f(-s,c))*(p.xz-vec2f(0.,-1.59))-vec2f(0.,scene.feet.y));
        let foot=max(abs(q-vec2f(scene.feet.x,0.))-scene.feet.zw,vec2f(0.));
        let body=max(q-vec2f(scene.feet.x+scene.feet.z,scene.feet.w),vec2f(0.));
        occlusion*=(1.-.76*blob(body*11.))*(1.-.94*blob(foot*90.));
    }
    let side=lamp(vec3f(-1.25,2.21,-2.03)-p,n,v,rough)+lamp(vec3f(1.25,2.21,-2.03)-p,n,v,rough)*.82;
    let key=lamp(vec3f(-.76,2.9,.56)-p,n,v,rough)*3.1;
    let l=side*mix(.09,1.,baked.b)+key*mix(.055,1.,baked.g)+lamp(vec3f(-1.68,1.32,1.83)-p,n,v,rough)*.75;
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
    let lit=(a*a*incident+shine*l.y*level*tint)*max(.035,occlusion)+emission;
    return vec4f(sqrt(lit/(1.+.37*lit)),1.);
}

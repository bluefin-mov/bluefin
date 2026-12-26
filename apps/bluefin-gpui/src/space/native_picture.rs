//! Native movie presentation avoids the room's complete material integrator.
//! Geometry, depth, decoder texture and the uniform layout remain shared.
use super::*;

const PICTURE: &str = r#"
override EXTENDED:bool=false;
fn surface(rgb:vec3f)->vec4f {
    if EXTENDED {
        let c=max(vec3f(0.),rgb);
        return vec4f(select(pow((c+.055)/1.055,vec3f(2.4)),c/12.92,c<=vec3f(.04045)),1.);
    }
    return vec4f(rgb,1.);
}
struct PictureVertex {
    @builtin(position) position:vec4f,
    @location(0) p:vec3f,
    @location(1) n:vec3f,
    @location(2) uv:vec2f,
    @location(3) base:vec3f,
    @location(4) light:vec4f,
    @location(5) @interpolate(flat) material:i32,
}
@vertex fn vs(@location(0) point:vec3f,@location(1) normal:vec3f,
    @location(2) uv:vec2f,@location(3) material:f32,@location(4) base:vec3f,
    @location(8) pathTint:vec4f,@builtin(instance_index) instance:u32)->PictureVertex {
    let angle=select(0.,scene.eye.w,(instance&7u)==1u);
    let c=cos(angle);let s=sin(angle);
    let turn=mat3x3f(vec3f(c,0.,-s),vec3f(0.,1.,0.),vec3f(s,0.,c));
    let off=select(vec3f(0.),vec3f(0.,.722,select(-1.59,-2.118,scene.media.x==5.)),(instance&7u)==1u);
    let p=turn*point+off;
    let n=turn*normal;
    var imaged=p;
    var perspective=1.;
    if(instance>=8u){
        if(scene.media.x==10.){
            let plane=.731+.004*step(.133,p.x);
            let height=max(0.,p.y-plane);let above=max(.005,scene.eye.y-plane);
            imaged.y=plane-height;
            perspective=(above+height)/(above-.00083+.0023*height);
        }else{imaged.x=2.*(-7.621)-p.x;}
    }
    var clip=scene.project*scene.view*vec4f(imaged-scene.eye.xyz,perspective);
    clip.z=(clip.z+clip.w)*.5;
    let id=i32(material+.5);
    if(id!=20 && id!=26){clip=vec4f(2.,2.,2.,1.);}
    let bulb=scene.bulbs[min(u32(pathTint.w*255.+.5),96u)];
    return PictureVertex(clip,p,n,uv,base,vec4f(bulb.rgb*bulb.rgb*bulb.a,bulb.a),id);
}
fn image(q:vec2f)->vec3f {
    return textureSampleLevel(movie,linearSampler,clamp(q,vec2f(0.),vec2f(1.)),0.).rgb;
}
fn probe(ray:vec3f,row:f32)->vec3f {
    let st=vec2f(.5+.159154943*atan2(ray.x,-ray.z),.5-.318309886*asin(clamp(ray.y,-1.,1.)));
    let at=vec2f(2.,2.+row*164.)+vec2f(320.,160.)*st;
    let encoded=textureSampleLevel(roomProbe,linearSampler,at/vec2f(976.,820.),0.).rgb;
    return (exp2(8.*encoded)-1.)*.0625;
}
@group(1) @binding(0) var aperture: texture_2d<f32>;
@fragment fn fs(i:PictureVertex)->@location(0) vec4f {
    let mask=textureLoad(aperture,vec2i(i.position.xy),0).r;
    return vec4f(shade(i).rgb,mask);
}
fn shade(i:PictureVertex)->vec4f {
    let n=normalize(i.n);let v=normalize(scene.eye.xyz-i.p);
    let sn=sin(scene.eye.w);let cs=cos(scene.eye.w);
    let inside=refract(-v,n,.65789474);
    let shift=inside/max(.2,-dot(inside,n))+n;
    let ratio=vec2f(max(.01,scene.aperture.x),max(.01,-scene.aperture.y));
    let path=vec2f(shift.x*cs-shift.z*sn,-shift.y)*.031*ratio/max(ratio.x,ratio.y);
    let beamUV=select(i.uv,i.base.rg+path,i.material==26 && scene.effects.x>.5);
    let du=dpdx(i.uv);let dv=dpdy(i.uv);
    let dx=dpdx(beamUV);let dy=dpdy(beamUV);
    if(i.material!=20 && i.material!=26){discard;}
    let tube=select(0.,1.,i.material==26);
    let heritage=i.material==26 && scene.media.x==5. && i.base.b>.5;
    var face=1.;
    if(i.material==26 && i.base.b<.5){
        let q=max((abs(i.uv-.5)-vec2f(.429,.407))/vec2f(.071,.093),vec2f(0.));
        let aa=max(.00001,2.*dot(q,(abs(du)+abs(dv))/vec2f(.071,.093)));
        face=1.-smoothstep(1.-.5*aa,1.+.5*aa,dot(q,q));
        if(face<=0.){return surface(vec3f(.039,.035,.033));}
    }
    let level=i.light.a;
    let lamp=sqrt(max(vec3f(0.),i.light.rgb)/max(.0000001,level));
    let tint=lamp*lamp;
    let gold=scene.sky.y*(.39+.61*clamp(.53+.47*scene.sky.w*clamp(i.p.x*.66,-1.,1.),0.,1.));
    let horizon=mix(vec3f(.034,.057,.105),vec3f(.73,.824,.974),scene.sky.x);
    let sky=horizon*vec3f(1.,1.-.24*gold,1.-.56*gold)+vec3f(.46,.086,.012)*gold+vec3f(.053,.083,.19)*scene.sky.z;
    let cosine=clamp(abs(dot(n,v)),0.,1.);
    let fresnel=.043+.957*pow(1.-cosine,5.);
    let reflected=reflect(-v,n);
    var source=vec3f(1.641,1.627,-2.228);var overhead=vec3f(0.,3.036,-1.48);
    if(scene.media.x==6.){source=vec3f(-1.59,2.73,-2.23);overhead=vec3f(0.,2.81,.02);}
    if(scene.media.x==7.){source=vec3f(-1.28,2.265,-1.911);overhead=vec3f(2.32,1.68,-1.53);}
    if(scene.media.x==8.){source=vec3f(sign(i.p.x)*1.66,2.12,-2.25);overhead=vec3f(0.,2.98,.12);}
    if(scene.media.x==9.){source=vec3f(sign(i.p.x)*3.99,2.5,-1.99);overhead=vec3f(0.,4.21,.51);}
    if(scene.media.x==10.){source=vec3f(-.69,1.977,-.64);overhead=vec3f(.69,1.977,-.64);}
    let bulb=pow(max(0.,dot(reflected,normalize(source-i.p))),68.);
    let shadeLight=pow(max(0.,dot(reflected,normalize(overhead-i.p))),31.);
    let glint=min(.19,level*fresnel*(.10+1.68*bulb+.97*shadeLight));
    let rolloff=length((i.uv-.5)*vec2f(1.52,1.35));
    let border=tube*smoothstep(.69,1.04,rolloff);
    let veil=(.012+.048*border+.19*pow(1.-cosine,3.))*level*tube;
    let glassCos=sqrt(1.-.4328255*(1.-cosine*cosine));
    let glass=(.9574-.9574*pow(1.-cosine,5.))*exp(-.048/glassCos);
    let through=mix(1.,sqrt(glass),tube);
    let rows=textureDimensions(movie,0).y;
    let fields=select(240.,288.,rows==576u || rows==288u);
    let raster=select(0.,1.,i.material==26 && scene.effects.y>.5);
    let footprint=length(vec2f(dx.y,dy.y))*fields;
    let modulation=raster*(1.-smoothstep(.28,.51,footprint));
    let beam=1.-.09*raster+.09*modulation*cos(beamUV.y*fields*6.2831853);
    let pictureUV=(beamUV-.5)*scene.rasterScale.xy+.5;
    let width=max(vec2f(.000001),(abs(dx)+abs(dy))*abs(scene.rasterScale.xy));
    let edge=smoothstep(-.5*width,.5*width,.5-abs(pictureUV-.5));
    let coverage=edge.x*edge.y;
    let transmission=select(1.,scene.feet.y,scene.effects.z>.5)*through*beam*(1.-glint)*(1.-.17*border-veil)*coverage*face;
    var reflection=glint*lamp+veil*vec3f(.86,.94,1.);
    if(heritage){
        let coating=textureSampleLevel(plate,linearSampler,(vec2f(352.5,40.5)+vec2f(111.,83.)*clamp(i.uv,vec2f(0.),vec2f(1.)))/vec2f(512.,1024.),0.).rgb;
        let wall=mix(vec3f(-3.8,0.,-2.68),vec3f(7.02,3.2,3.44),step(vec3f(0.),reflected));
        let t=abs(wall-i.p)/max(abs(reflected),vec3f(.00001));
        let ray=normalize(i.p+reflected*min(t.x,min(t.y,t.z))-vec3f(0.,1.38,1.30));
        let lip=max(abs(i.uv.x-.5),abs(i.uv.y-.5));
        let backing=coating*coating*(vec3f(.054)+.203*sky+level*(.52+.10*tint))*(1.-.60*smoothstep(.433,.511,lip));
        let reflectedRoom=level*(vec3f(.27)+.73*tint)*(.015+.62*probe(ray,0.))+sky*(.027+.41*probe(ray,1.));
        let spec=fresnel*reflectedRoom;
        reflection=sqrt(backing+spec/(1.+spec))+lamp*glint;
    }else{reflection+=vec3f(.012,.015,.014)*through*(1.-coverage);}
    reflection=mix(vec3f(.039,.035,.033),reflection,face);
    var signal=vec3f(.045,.061,.085);
    if(scene.media.y>.5 && coverage>0.){signal=image(pictureUV);}
    if(heritage && scene.media.y<=.5){return surface(reflection);}
    let shutdown=scene.rasterScale.z;
    if(shutdown>0.){
        let spot=abs(beamUV-.5);
        let h=.005+.495*(1.-smoothstep(0.,.49,shutdown));
        let w=.006+.494*(1.-smoothstep(.48,.84,shutdown));
        let residual=(1.-smoothstep(h,h+.006,spot.y))*(1.-smoothstep(w,w+.006,spot.x));
        let flash=residual*smoothstep(.20,.53,shutdown)*(1.-smoothstep(.8,1.,shutdown));
        signal=mix(signal*(1.-shutdown),signal*residual+vec3f(flash),tube);
    }
    // AVFoundation has already decoded the movie into linear light. Apply
    // the glass attenuation in energy units, preserving values above white.
    if EXTENDED && scene.media.y>.5 && coverage>0. {
        return vec4f(surface(reflection).rgb+signal*transmission*transmission,1.);
    }
    let emitted=signal*transmission;
    if(shutdown>0.){return surface(reflection+emitted);}
    if(heritage){return surface(sqrt(emitted*emitted+reflection*reflection));}
    return surface(emitted+reflection);
}
"#;

pub(super) fn pipeline(
    d: &g::Device,
    materials: &g::BindGroupLayout,
    format: g::TextureFormat,
) -> g::RenderPipeline {
    // Reuse the actual uniform definition, including future layout additions.
    // The native pass has no dependency on the room's material functions.
    let header = include_str!("interior.wgsl")
        .split("struct Vertex {")
        .next()
        .unwrap();
    let shader = d.create_shader_module(g::ShaderModuleDescriptor {
        label: Some("Native decoded picture"),
        source: g::ShaderSource::Wgsl(format!("{header}\n{PICTURE}").into()),
    });
    let aperture = d.create_bind_group_layout(&g::BindGroupLayoutDescriptor {
        label: Some("TV aperture"),
        entries: &[g::BindGroupLayoutEntry {
            binding: 0,
            visibility: g::ShaderStages::FRAGMENT,
            ty: g::BindingType::Texture {
                sample_type: g::TextureSampleType::Float { filterable: false },
                view_dimension: g::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    });
    let layout = d.create_pipeline_layout(&g::PipelineLayoutDescriptor {
        label: Some("Native decoded picture"),
        bind_group_layouts: &[Some(materials), Some(&aperture)],
        immediate_size: 0,
    });
    d.create_render_pipeline(&g::RenderPipelineDescriptor {
        label: Some("Native decoded picture"), layout: Some(&layout),
        vertex: g::VertexState {
            module: &shader, entry_point: Some("vs"), compilation_options: Default::default(),
            buffers: &[g::VertexBufferLayout {
                array_stride: geometry::STRIDE as u64, step_mode: g::VertexStepMode::Vertex,
                attributes: &g::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32,4=>Float32x3,5=>Unorm8x4,6=>Unorm8x4,7=>Unorm8x4,8=>Unorm8x4],
            }],
        },
        fragment: Some(g::FragmentState {
            module: &shader, entry_point: Some("fs"),
            compilation_options: super::native_raster::output_options(format),
            targets: &[Some(g::ColorTargetState { format, blend: Some(g::BlendState::ALPHA_BLENDING), write_mask: g::ColorWrites::ALL })],
        }),
        primitive: Default::default(), multisample: Default::default(), multiview_mask: None, cache: None,
        depth_stencil: None,
    })
}

#version 300 es
precision highp float;
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 texcoord;
layout(location=3) in float material;
layout(location=4) in vec3 albedo;
layout(location=5) in vec4 paths;
layout(location=6) in vec4 distribution;
layout(location=7) in vec4 remaining;
layout(location=8) in vec4 pathTint;
out vec4 transport;
uniform vec4 bulbs[97];
out vec4 bulbFlux;
out vec4 screenFlux;
uniform mat4 projection, view;
uniform vec3 eye;
uniform float spin, amplitude;
uniform vec4 fleet[10];
uniform vec4 solar;
uniform vec4 harbor,wick,wax;
uniform vec4 feet;
uniform vec4 westAxis,upAxis,northAxis;
uniform vec4 visitor;
uniform vec3 fabric;
uniform bool cabinet,lookingGlass;
out vec3 p,n,base;
out vec2 uv;
flat out int m;
uniform bool led,hasPicture;
uniform vec4 aperture,lamp;
uniform sampler2D zones;
vec3 zone(float row,float u){
    float count=row>1.5?8.:12.;
    return textureLod(zones,vec2(clamp(u*count,.5,count-.5)/12.,(row+.5)/5.),0.).rgb;
}
// Opal covers scatter neighbouring LED output along the extrusion.
// A normalized 1:4:6:4:1 kernel in linear light, folded into three
// bilinear taps. Clamp within this row at the end caps.
vec3 diffuser(float row,float u) {
    float pitch=row>1.5?1./8.:1./12.;
    float centre=clamp(u,.5*pitch,1.-.5*pitch);
    float delta=1.2*pitch;
    return .375*zone(row,centre)+.3125*(zone(row,centre-delta)+zone(row,centre+delta));
}
vec3 rimLight(vec2 q){
    vec2 d=abs(q-.5);
    float side=smoothstep(-.08,.08,d.x-d.y);
    return mix(diffuser(step(.5,q.y),q.x),diffuser(2.+step(.5,q.x),q.y),side);
}

out vec3 edgeLight;
uniform highp int finishId;
float cabinetZ(){return finishId==5?-2.118:-1.59;}
flat out vec3 cell0,cell1,cell2,cell3,cell4,cell5;
vec3 radiance(vec2 cell){
    vec3 encoded=textureLod(zones,vec2((cell.x+3.*cell.y+.5)/12.,.9),0.).rgb;
    return encoded*encoded;
}
// Individually sampled perimeter LEDs. Integrate in cabinet coordinates,
// with emitter cosine, receiver cosine, finite die size and inverse square
// falloff. This runs on the room vertices only. The transport bake supplies
// visibility and indirect light. Separate strip UVs drive the wall inlays.
uniform vec4 panelBox,stripBox;
out vec4 ledFlux;
uniform vec4 pendantShare[24];
mat2x3 ledBank(vec3 point,vec3 normal,bool spread){
    bool calibrated=stripBox.z==0.;
    vec2 size=calibrated?vec2(panelBox.w,-panelBox.w*aperture.x/aperture.y)*.957:stripBox.zw;
    vec3 pos=point-vec3(0.,.722,cabinetZ());
    float c=cos(spin),s=sin(spin);
    mat3 local=mat3(c,0.,s, 0.,1.,0., -s,0.,c);
    vec3 center=calibrated?panelBox.xyz-vec3(0.,0.,.055):vec3(0.,stripBox.x,stripBox.y);
    vec3 d=local*pos-center;
    if(d.z>=0. && !spread)return mat2x3(0.);
    vec4 indirect=vec4(0.);
    vec3 receive=local*normal;
    vec3 incident=vec3(0.);
    for(int j=0;j<40;j++){
        float u=(float(j%12)+.5)/12.;
        float v=(float(j%8)+.5)/8.;
        vec2 edge=j>=24?vec2(float((j-24)/8),v):vec2(u,float(j/12));
        float width=(j>=24?size.y/8.:size.x/12.)/(calibrated?.957:1.);
        vec2 l=(edge-.5)*size*vec2(1.,-1.);
        vec3 delta=vec3(l,0.)-d;
        float r2=dot(delta,delta)+.32*width*width;
        float row=j>=24?float(2+(j-24)/8):float(j/12);
        vec3 power=zone(row,j>=24?v:u);
        // Resolve individual dies close to the wall. Farther away the
        // opal extrusion is subpixel and the integral collapses to one tap.
        int count=1;
        if(r2<9.*width*width){count=6;}
        vec3 pitch=vec3(width,0.,0.);
        if(j>=24){pitch=vec3(0.,width,0.);}
        float stepWidth=width/float(count);
        for(int k=0;k<count;k++){
            vec3 ray=delta+pitch*((float(k)+.5)/float(count)-.5);
            float range2=dot(ray,ray)+.32*stepWidth*stepWidth;
            float weight=stepWidth*max(0.,dot(receive,ray))*ray.z/(range2*range2);
            incident+=power*max(0.,weight);
        }
        // Integrate overlapping footprints of the reflected strip in
        // linear light. The footprint widens naturally with distance.
        float footprint=r2+.028;
        indirect+=vec4(power,1.)*(width/(footprint*footprint));
    }
    return mat2x3(incident*.148,indirect.rgb/max(.00001,indirect.a));
}
vec3 perimeterColor(vec3 ray) {
    vec2 d=ray.xy*aperture.xy+(aperture.zw-.5)*max(0.,-ray.z);
    float radius=max(.00001,max(abs(d.x),abs(d.y)));
    vec2 edge=0.5+0.5*d/radius;
    return rimLight(edge);
}
vec3 ledColor(vec3 c) {
    return max(vec3(0.),c*1.11-vec3(.11*dot(c,vec3(.213,.715,.072))))*amplitude;
}
void main(){
    transport=paths;
    int profile=min(int(pathTint.w*255.+.5),96);
    vec4 bulb=bulbs[profile];
    ledFlux.w=0.;
    if(finishId==5 && profile>0){
        int id=profile-1;
        ledFlux.w=pendantShare[id/4][id%4];
    }
    bulbFlux=vec4(bulb.rgb*bulb.rgb*bulb.a,bulb.a);
    bool guest=visitor.w>0.;
    float angle=guest?-visitor.z:((material==56.||material>=84.)?0.:spin);
    float c=cos(angle),s=sin(angle);
    mat3 turn=mat3(c,0.,-s, 0.,1.,0., s,0.,c);
    p=cabinet?turn*position+vec3(0.,.722,cabinetZ()):position;
    n=cabinet?turn*normal:normal;
    if(guest){p=turn*position+vec3(visitor.x,0.,visitor.y);n=turn*normal;}
    if(material==52. && finishId==10 && abs(albedo.b*255.-166.5)<.75){
        p.y-=wax.x;
    }
    if(material==52. && finishId==10 && abs(albedo.b*255.-167.)<.5){
        // Keep the base pinned to the wick. The tip follows the draught.
        float t=texcoord.y;
        p+=vec3(wick.x*t*t,.018*t*(wick.z-1.),wick.y*t*t);
    }
    if(material==54.){
        float travel=feet.x*(panelBox.w*.5+.012);
        p.x+=sign(position.x)*(travel*(1.-texcoord.x)-.002);
        n=normalize(vec3(normal.x*2.96/(3.333-travel),0.,1.));
    }
    edgeLight=vec3(0.);
    ledFlux.rgb=vec3(0.);
    bool tube=finishId<=6 || (finishId==7 && stripBox.y<-.14);
    if(material==52. && led && hasPicture && aperture.x>0. && !tube && finishId!=9) {
        int finish=int(albedo.b*255.+.5);
        bool spread=stripBox.z>0. && (finish==0 || (finish>=195 && finish<=200) ||
            finish==220 || finish==221 || finish==234 || finish==235);
        mat2x3 bank=ledBank(p,n,spread);
        ledFlux.rgb=bank[0];
        if(finishId==10 && p.z< -1.38 && p.y<.67 && finish==255) {
            // Console lacquer reflects the covered strip along the shelf.
            edgeLight=diffuser(1.,.5+p.x/2.17);
        }
        else if(spread)edgeLight=bank[1];
        else edgeLight=perimeterColor(p-(finishId==10?vec3(0.,1.278,.13):vec3(0.,1.211,.714)));
    }
    ledFlux.rgb=ledColor(ledFlux.rgb);
    edgeLight=ledColor(edgeLight);
    // Two neighbouring skyline bearings yield a continuous shadow as
    // the sun clears the roof. Occlusion is interpolated up the wall.
    if(material==53. && albedo.r>.9){
        float bearing=8.+atan(solar.z,solar.x)*1.27323954;
        int j=int(bearing)%8;
        int a=j%4;
        int b=(j+1)%4;
        float left=paths[a];
        float rightEdge=paths[b];
        if(j>=4){left=distribution[a];}
        if(j>=3 && j<7){rightEdge=distribution[b];}
        ledFlux.rgb=vec3(mix(left,rightEdge,fract(bearing)),remaining.x,remaining.y*510.);
    }
    if(material==53. && albedo.r>.3 && albedo.r<.7){
        // Long gravity waves. Phase is shared with hull motion and normals.
        float t=max(0.,harbor.x)*.006135923;
        p.y+=.0026*sin(dot(p.xz,vec2(8.,-5.))-t*138.)+
             .0014*cos(dot(p.xz,vec2(3.,12.))-t*160.);
    }
    // Navigation lights move with their wheelhouse, even as the
    // hull pitches. Use the water phase under the keel in world units.
    if(material>=64. && material<=83.){
        int vessel=(int(material)-64)%10;
        vec4 pose=fleet[vessel];
        float signZ=sign(pose.z);
        float t=max(0.,harbor.x)*.006135923;
        float x=pose.x*.0076;
        float z=.13+pose.y*.0076;
        float sway=clamp(27./abs(pose.z),.22,1.);
        float roll=.029*sin(t*105.+x)*sway;
        float pitch=.013*sin(t*132.+z*.56)*sway;
        vec3 hull=position*.0076;
        float heave=.0026*sin(8.*x-5.*z-t*138.)+.0014*cos(3.*x+12.*z-t*160.);
        p=vec3(x,.82+heave*sway,z)+vec3(signZ*(hull.x-roll*hull.y),
               hull.y+roll*hull.x-pitch*hull.z,signZ*(hull.z+pitch*hull.y));
        n=vec3(signZ*normal.x,normal.y,signZ*normal.z);
    }
    // Exterior geometry uses one scene unit per 131.58 m. Translate
    // around the eye so a metre walked indoors is also a metre outdoors.
    if(material==53. || (material>=58. && material<=83.)){
        p+=(eye-vec3(0.,1.278,.13))*(1.-.0076);
    }
    // A finite angular footprint keeps distant point lights legible.
    // Depth testing at the fixture hides lights behind nearer roofs.
    if(material==63. || (material>=74. && material<=83.)){
        vec3 ray=normalize(p-eye);
        vec3 right=normalize(cross(ray,vec3(0.,1.,0.)));
        p+=length(p-eye)*.00317*(texcoord.x*right+texcoord.y*cross(right,ray));
    }
    if(material==57.){
        // Apply the two catalogue proper motions before Earth's rotation.
        // Refraction acts on altitude, leaving true azimuth unchanged.
        vec3 equatorial=normalize(normal+(position-vec3(31.,34.,62.))*harbor.w);
        vec3 geometric=vec3(dot(westAxis.xyz,equatorial),dot(upAxis.xyz,equatorial),dot(northAxis.xyz,equatorial));
        float h=max(-1.,degrees(asin(clamp(geometric.y,-1.,1.))));
        float lift=max(0.,.00029464/tan(radians(h+10.3/(h+5.11))));
        vec3 star=normalize(geometric+lift*normalize(vec3(0.,1.,0.)-geometric*geometric.y));
        vec3 right=normalize(cross(star,vec3(0.,1.,0.)));
        p=eye+30.*(star+.004*(texcoord.x*right+texcoord.y*cross(right,star)));
    }
    vec3 imaged=p;
    float projectiveScale=1.;
    if(lookingGlass){
        if(finishId==10){
            float plane=.731+.004*step(.133,p.x);
            float height=max(0.,p.y-plane);
            float above=max(.005,eye.y-plane);
            imaged.y=plane-height;
            projectiveScale=(above+height)/(above-.00083+.0023*height);
        }else{imaged.x=2.*(-7.621)-p.x;}
    }
    gl_Position=projection*view*vec4(imaged-eye,projectiveScale);
    if((material==62. || material==63. || material==53. || material==59.) && gl_Position.w>30.){
        gl_Position.z=gl_Position.w-.03003*(1.-(gl_Position.w-30.)/160.);
    }
    if(material==53. && albedo.r<.2)gl_Position.z=.999998*gl_Position.w;
    if(material==57.)gl_Position.z=.999988*gl_Position.w;
    cell0=cell1=cell2=cell3=cell4=cell5=vec3(0.);
    screenFlux=vec4(0.);
    if((material==52. || material==54. || material==55.) && hasPicture){
        cell0=radiance(vec2(0,0));cell1=radiance(vec2(1,0));cell2=radiance(vec2(2,0));
        cell3=radiance(vec2(0,1));cell4=radiance(vec2(1,1));cell5=radiance(vec2(2,1));
        vec3 avg=(cell0+cell1+cell2+cell3+cell4+cell5)/6.;
        float adaption=1.+1.88/(1.+28.*dot(avg,vec3(.213,.715,.072))+5.*lamp.w);
        cell0*=adaption;cell1*=adaption;cell2*=adaption;
        cell3*=adaption;cell4*=adaption;cell5*=adaption;
        vec3 source=distribution.x*cell0+distribution.y*cell1+distribution.z*cell2
                   +distribution.w*cell3+remaining.x*cell4+remaining.y*cell5;
        float coeff=finishId==5?paths.w:paths.z;
        float e=coeff*coeff;
        screenFlux=vec4(source*(e/max(.02,1.-e))*pathTint.rgb*(255./96.),remaining.z);
    }
    // Rigid TV and stereo surfaces carry their own transfer. Interpolate
    // energy, preserving the independent dimmer colour at each vertex.
    if((material>=84. || material==30. || material==29. || material==22. || (material>=12. && material<=16.)) && pathTint.w>0.){
        ledFlux.rgb=vec3(1.,remaining.w*remaining.w/128.,0.);
        screenFlux=paths*paths*vec4(2.,1.,.125,.03125);
    }
    uv=texcoord;
    m=int(material+.5);
    base=(guest && m==35)?fabric:albedo;
    if(material==52. && finishId==10){
        float flame=remaining.w*remaining.w;
        base.r=flame/max(.025,1.-flame);
    }
}

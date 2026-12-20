#version 300 es
precision highp float;
in vec3 p,n,base;
in vec2 uv;
flat in int m;
uniform bool lookingGlass;
uniform vec3 eye;
uniform vec2 rasterScale;
uniform sampler2D atlas, printTex, decoder, recordArt, chassis, interiorMap, lightmap, timber,hardware;
uniform highp int finishId;
float cabinetZ(){return finishId==5?-2.118:-1.59;}
uniform sampler2D waterfront,stillLife;
in vec4 screenFlux;
flat in vec3 cell0,cell1,cell2,cell3,cell4,cell5;
uniform vec4 fleet[10],navigation[10];
uniform vec4 harbor,solarFlux,lunarFlux,incidenceMoon,optics;
uniform vec4 lunarX,lunarY,lunarZ,earthShadow,wick,wax,celestial;
uniform vec4 lamp, feet,aperture;
uniform vec4 daylight,solar,luna,westAxis,upAxis;
uniform vec4 panelBox,stripBox,phosphor[12];
uniform float amplitude, spin;
uniform bool composite, auditorium, cabinet, hasPicture, led, lines, curved;
out vec4 color;
in vec3 edgeLight,ledFlux;
in vec4 transport;

uniform sampler2D zones, screenMap;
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
// The wall behind the panel is a second, broad emitter. Evaluate its
// nearest illuminated point in cabinet space. Light reflected by the
// plaster reaches the ceiling and returns in front of the LED plane,
// even though those faces cannot see the rear-facing diodes directly.
// RGB is integrated edge power. Alpha carries the matching footprint
// for browser-composited video. Never project picture UVs on the wall.
vec4 wallBounce(vec3 p,vec3 n,float cs,float sn,bool readable,vec3 edge) {
    vec3 d=p-vec3(0.,.722,cabinetZ());
    vec4 mount=stripBox;
    vec3 pos=vec3(cs*d.x-sn*d.z,d.y,sn*d.x+cs*d.z)-vec3(0.,mount.x,mount.y);
    vec2 halfPanel=mount.zw*.5;
    vec2 drift=abs(pos.xy)-halfPanel;
    vec2 spill=max(drift,vec2(0.));
    float depth=pos.z+.085;
    float range2=dot(spill,spill)+depth*depth;
    vec3 localN=vec3(cs*n.x-sn*n.z,n.y,sn*n.x+cs*n.z);
    vec3 toward=vec3(clamp(pos.xy,-halfPanel,halfPanel)-pos.xy,-depth);
    float cosine=max(0.,dot(localN,toward)*inversesqrt(.014+range2));
    float plaster=max(0.,localN.z)/(1.+54.*depth*depth);
    float gain=(.055+.88*cosine+.93*plaster)/(1.+5.8*range2);
    if (!readable) {return vec4(0.,0.,0.,gain);}
    return vec4(edge*gain,0.);
}
float noise(vec2 v){
    vec3 a=fract(vec3(v.xyx)*vec3(.1031,.103,.0973));
    a+=dot(a,a.yzx+33.33);
    return fract((a.x+a.y)*a.z);
}
float pattern(vec2 v){
    vec2 i=floor(v),f=fract(v); f=f*f*(3.-2.*f);
    return mix(mix(noise(i),noise(i+vec2(1.,0.)),f.x),mix(noise(i+vec2(0.,1.)),noise(i+1.),f.x),f.y);
}
vec3 board(vec2 st,inout vec3 N,inout float shine){
    vec2 tile=.003+.994*fract(st*vec2(.65,1.26));
    vec2 uv0=tile/vec2(1.,3.);
    vec2 dx=dFdx(st)*vec2(.65,.42),dy=dFdy(st)*vec2(.65,.42);
    vec3 albedo=textureGrad(timber,uv0,dx,dy).rgb;
    vec2 slope=textureGrad(timber,uv0+vec2(0.,1./3.),dx,dy).xy*2.-1.;
    float roughness=textureGrad(timber,uv0+vec2(0.,2./3.),dx,dy).r;
    vec3 tangent=abs(N.x)>.7?vec3(0,0,1):vec3(1,0,0);
    N=normalize(N+.68*(slope.x*tangent+slope.y*cross(N,tangent)));
    shine=.19*(1.-roughness)+.016;
    return mix(vec3(.76),albedo*vec3(2.8,3.7,4.3),.65);
}
float blob(vec2 q){return 1./(1.+dot(q,q));}
vec3 light(vec3 at,vec3 N,vec3 V,float gloss){
    vec3 d=at-p;
    vec3 L=normalize(d);
    float soft=.11+max(0.,dot(N,L));
    float specular=pow(max(0.,dot(N,normalize(L+V))),gloss);
    return vec3(soft,specular,1.)/(.42+dot(d,d));
}
// The panorama is 1774 x 887. These masks stay registered to the room
// when the camera rotates. The glazing is self-luminous, with cutouts
// for the reading lamp, the table and the foreground plant.
float footprint(vec2 p,vec2 centre,vec2 r){
    vec2 q=(p-centre)/r;
    return dot(q,q);
}
float pool(vec2 p,vec2 centre,vec2 r){
    float q=1.+footprint(p,centre,r);
    return 1./(q*q);
}
// Glossy surfaces resolve the reflected part of the screen. Broader
// lobes approach the same six integrated sources as the diffuse bake.
vec3 screenEnergy(vec2 uv) {
    vec3 encoded=textureLod(screenMap,uv,0.).rgb;
    return encoded*encoded;
}
vec3 displayRay(vec3 pos,vec3 dir,vec3 center,vec2 size,float rough) {
    if(dir.z>=-.001 || pos.z<=center.z){return vec3(0.);}
    float travel=(center.z-pos.z)/dir.z;
    vec2 q=(pos.xy+dir.xy*travel-center.xy)/size;
    vec2 radius=vec2(.012)+rough*travel/size;
    vec2 mask=vec2(1.)-smoothstep(vec2(.5)-radius,vec2(.5)+radius,abs(q));
    vec2 st=clamp(vec2(q.x*3.,.5-2.*q.y),vec2(-1.,0.),vec2(1.));
    vec3 left=mix(cell0,cell3,st.y);
    vec3 mid=mix(cell1,cell4,st.y);
    vec3 right=mix(cell2,cell5,st.y);
    vec3 source=mid+max(0.,st.x)*(right-mid)+max(0.,-st.x)*(left-mid);
    float detailWeight=1.-smoothstep(.075,.32,max(radius.x,radius.y));
    if(detailWeight*mask.x*mask.y>.001){
        vec2 uv=vec2(.5+q.x,.5-q.y);
        vec2 dx=vec2(radius.x*.58,0.);
        vec2 dy=vec2(0.,radius.y*.58);
        vec3 fine=(screenEnergy(uv)*2.+screenEnergy(uv-dx)+screenEnergy(uv+dx)
                  +screenEnergy(uv-dy)+screenEnergy(uv+dy))/6.;
        source=mix(source,fine,detailWeight);
    }
    return source*(mask.x*mask.y)/(1.+dot(radius,radius));
}
// Blurred image of a finite emitter. The angular radius includes the
// surface roughness and grows as the source approaches the receiver.
float glint(vec3 ray,vec3 delta,float radius,float roughness) {
    float d=max(.000001,dot(delta,delta));
    vec3 miss=ray-delta*inversesqrt(d);
    float area=radius*radius/d;
    float width=roughness*roughness+area;
    float tail=width/(width+dot(miss,miss));
    return (area/width)*tail*tail;
}
// The lens is fixed to the physical seat. Project a world-space point
// into the Cycles cache, then reject it if another surface was closer.
// Each layer stores one response at -1.65 EV in the sRGB transfer curve.
vec3 linearResponse(vec3 enc) {
    vec3 t=(enc+.055)/1.055;
    return mix(enc/12.92,pow(t,vec3(2.4)),step(vec3(.04045),enc))*3.13834;
}
// Cycles traces the actual filigree, wax meniscus, cut crystal and
// liquid columns. Interpolate irradiance in linear light, never sRGB.
vec3 burnRow(vec2 pix,float row) {
    vec2 coord=(vec2(1408.,480.*row)+clamp(pix,vec2(.5),vec2(319.5,479.5)))/vec2(2048.,1920.);
    vec3 a=linearResponse(textureLod(stillLife,coord,0.).rgb);
    vec3 b=linearResponse(textureLod(stillLife,coord+vec2(.15625,0.),0.).rgb);
    return mix(a,b,clamp(.5+wick.x/.0116,0.,1.));
}
vec3 burnResponse(vec2 pix,vec3 reference) {
    vec2 point=pix-vec2(944.,96.);
    vec2 edge=min(point,vec2(320.,480.)-point);
    float amount=smoothstep(0.,12.,min(edge.x,edge.y));
    if(amount<=0.){return reference;}
    // The nodes are heights of the centre of emission, in millimetres.
    float fall=1000.*wax.x+7.*(1.-wick.z);
    float row=0.;
    float t=(fall+1.82)/3.64;
    if(fall>1.82){row=1.;t=(fall-1.82)/7.18;}
    if(fall>9.){row=2.;t=(fall-9.)/17.;}
    vec3 energy=mix(burnRow(point,row),burnRow(point,row+1.),clamp(t,0.,1.));
    return mix(reference,energy,amount);
}
vec3 stillTable(vec3 pos,vec3 eyeDir,vec3 normal,vec2 st,int finish,vec3 outside,vec3 sunlit,float widthPx) {
    vec3 q=pos-vec3(0.,1.224,.108);
    float invDepth=1./max(.2,-.48*q.y-.8772685*q.z);
    vec2 pix=vec2(704.,320.)+vec2(q.x,.48*q.z-.8772685*q.y)*(1280.*invDepth);
    vec2 tile=clamp(pix,vec2(.5),vec2(1407.5,639.5))/vec2(2048.,1920.);
    vec4 layer=textureLod(stillLife,tile,0.);
    float mismatch=abs(.72+layer.a*.6375-invDepth);
    float visible=1.-smoothstep(.008,.029+widthPx*1.7,mismatch);
    if(pix.y>=640. || pix.y<=0. || finish==160){visible=0.;}
    vec3 ambient=linearResponse(layer.rgb);
    vec3 display=linearResponse(textureLod(stillLife,tile+vec2(0.,.33333333),0.).rgb);
    vec3 flame=burnResponse(pix,linearResponse(textureLod(stillLife,tile+vec2(0.,.66666667),0.).rgb))*wick.w*wax.yzw;
    vec3 center=panelBox.xyz+vec3(0.,.722,cabinetZ());
    vec2 size=vec2(panelBox.w,-panelBox.w*aperture.x/min(-.001,aperture.y));
    vec3 toFire=vec3(.363,.788,-.762)+vec3(wick.x*.32,.007*(wick.z-1.)-wax.x,wick.y*.32)-pos;
    vec3 fire=vec3(1.,.394,.092)*wick.w*wax.yzw;
    vec3 lampLight=lamp.rgb*lamp.w;
    vec4 coeff=transport*transport;
    vec4 energy=coeff/max(vec4(.02),1.-coeff);
    vec3 windowLight=outside*min(1.7,energy.y)+sunlit*2.1;
    vec3 back=displayRay(pos,normalize(center-pos),center,size,.32)*amplitude;
    vec3 picture=screenFlux.rgb*amplitude*(9.3-4.6*screenFlux.a)*min(1.2,size.x*size.y/1.57);
    vec3 candle=fire*min(4.,base.r);
    vec3 fill=vec3(.009)+lampLight*(.17+1.32*min(2.,energy.x))+windowLight+picture+candle;
    // The large warm fixtures are already balanced at their reference white.
    // Keep the votive out of both the playback and room dimmers.
    vec3 lit=ambient*(.021+lampLight/vec3(1.,.654902,.356863)+windowLight*vec3(.58,.87,1.21))
            +display*(.42*picture+1.19*back)+flame;
    vec3 mirror=reflect(-eyeDir,normal);
    float grazing=pow(1.-clamp(abs(dot(eyeDir,normal)),0.,1.),5.);
    vec3 reflection=displayRay(pos,mirror,center,size,.067)*amplitude;
    if(finish==167){
        float tip=smoothstep(.27,1.,st.y);
        vec3 plume=mix(vec3(9.1,4.8,1.06),vec3(2.1,.51,.044),tip);
        return wick.w*wax.yzw*mix(vec3(.21,.36,.66),plume,smoothstep(.015,.22,st.y));
    }
    if(finish>=151 && finish<=153){
        vec3 root=vec3(.932,.507,.329);
        vec3 edge=vec3(.999,.766,.558);
        if(finish==152){root=vec3(.936,.446,.148);edge=vec3(.991,.795,.538);}
        if(finish==153){root=vec3(.762,.421,.377);edge=vec3(.999,.72,.65);}
        float veil=smoothstep(.31,.91,st.y);
        vec3 petal=mix(root,edge,veil)*st.x;
        vec3 scatter=petal*(.72*fill+.18*back)*(.58+.42*abs(dot(normal,normalize(center-pos))));
        return mix(scatter,lit,visible)+petal*picture*(.075+.084*veil);
    }
    if(finish==154){return mix(vec3(.016,.043,.009)*fill,lit,visible);}
    if(finish==166){return vec3(.021,.007,.002);}
    if(finish==159 || finish==160 || finish==168){
        vec3 stone=vec3(.027,.018,.014);
        if(finish==160){stone=vec3(.025,.013,.008);}
        vec3 spec=reflection*(.048+.46*grazing);
        if(finish==168){
            stone=vec3(.174,.096,.046);
            spec=reflection*(stone+.28*grazing);
        }
        float flick=glint(mirror,toFire,.01,.059);
        return mix(stone*fill,lit,visible)+spec+fire*(.23*flick)+stone*picture*.36;
    }
    if(finish>=161 && finish<=164){
        vec3 paper=vec3(.112,.077,.055);
        if(finish==162){paper=vec3(.067,.038,.027);}
        if(finish==164){paper=vec3(.64,.43,.304);}
        return mix(paper*fill,lit,visible)+reflection*(.009+.022*grazing);
    }
    if(finish==165){
        // A lattice around a thick, luminous glass wall.
        vec3 d=pos-vec3(.362,.768,-.762);
        float a=10.*atan(d.x,d.z);
        float crosshatch=min(abs(cos(a+d.y*344.)),abs(cos(a-d.y*344.)));
        float diamond=smoothstep(.16,.41+widthPx*109.,crosshatch);
        vec3 core=vec3(1.,.405,.092)*(.08+diamond*.82)*wick.w*wax.yzw/(1.+850.*dot(toFire,toFire));
        return mix(core,lit,visible)+reflection*(.05+.44*grazing);
    }
    // The live reflection uses the instantaneous view and the facet normals.
    // For newly revealed glass, follow the eye ray through both interfaces.
    vec3 origin=vec3(.242,.8045,-.728);
    float radius=.052;
    float halfH=.0695;
    float liquid=.794;
    bool water=finish==156 || finish==169;
    if(water){origin=vec3(-.1,.764,-.781);radius=.044;halfH=.033;liquid=.769;}
    if(finish==157 || finish==158){origin=vec3(.014,.762,-.596);radius=.034;halfH=.031;liquid=.759;}
    vec3 offset=pos-origin;
    float height=offset.y/halfH;
    float azimuth=atan(offset.z+.00001,offset.x);
    float around=azimuth*12.;
    float rise=(pos.y-.742)*202.;
    float fine=1.-smoothstep(.002,.007,widthPx);
    float fresnel=.0426+.9574*grazing;
    float pattern=0.;
    if(finish==155){pattern=smoothstep(-.86,-.74,height)*(1.-smoothstep(.04,.10,height));}
    if(water){pattern=1.-smoothstep(-.42,-.21,height);}
    vec3 facetDir=vec3(-sin(azimuth),0.,cos(azimuth));
    float tilt=sin(around+rise)+sin(around-rise);
    vec3 bevel=normalize(normal+pattern*fine*(facetDir*tilt*.17+vec3(0.,.28*cos(around)*sin(rise),0.)));
    if(dot(eyeDir,bevel)<0.){bevel=-bevel;}
    vec3 specRay=reflect(-eyeDir,bevel);
    vec3 tv=displayRay(pos,specRay,center,size,.047)*amplitude;
    // Trace the curved entrance, a 3 mm wall, the liquid chord and
    // the far interface. The two fill heights use separate absorption.
    vec3 inGlass=refract(-eyeDir,bevel,1./1.52);
    vec3 start=pos+.003*inGlass;
    float filled=1.-smoothstep(liquid-.002,liquid+.002,start.y);
    float index=mix(1.,1.36,filled);
    if(water){index=mix(1.,1.333,filled);}
    vec3 ray=refract(inGlass,bevel,1.52/index);
    float slope=max(.00001,dot(ray.xz,ray.xz));
    float b=dot(start.xz-origin.xz,ray.xz);
    float c=dot(start.xz-origin.xz,start.xz-origin.xz)-(radius-.003)*(radius-.003);
    float side=max(0.,(-b+sqrt(max(0.,b*b-slope*c)))/slope);
    float cap=(halfH-sign(ray.y)*(start.y-origin.y))/max(.00001,abs(ray.y));
    float path=clamp(min(side,cap),0.,radius*2.3);
    vec3 farPoint=start+ray*path;
    vec3 inward=vec3(0.,-sign(ray.y),0.);
    if(side<cap){inward=normalize(vec3(origin.x-farPoint.x,.00001,origin.z-farPoint.z));}
    // Resolve both faces of the far wall. Never illuminate through
    // a ray lost to total internal reflection at either interface.
    vec3 returnGlass=refract(ray,inward,index/1.52);
    vec3 exitRay=refract(returnGlass,inward,1.52);
    float interfaceRatio=(1.52-index)/(1.52+index);
    float internalF=interfaceRatio*interfaceRatio;
    float innerPass=(1.-internalF)*(1.-pow(1.-clamp(abs(dot(inGlass,bevel)),0.,1.),5.));
    float farPass=(1.-internalF)*(1.-pow(1.-clamp(abs(dot(ray,inward)),0.,1.),5.));
    float escape=.9574*(1.-pow(1.-clamp(abs(dot(exitRay,inward)),0.,1.),5.));
    float valid=step(.5,dot(exitRay,exitRay))*step(.5,dot(ray,ray));
    float slopeY=max(.00001,abs(start.y-farPoint.y));
    float column=path*clamp((liquid-min(start.y,farPoint.y))/slopeY,0.,1.);
    vec3 extinction=vec3(5.2,27.,67.);
    if(water){extinction=vec3(.37,.185,.115);}
    vec3 absorption=exp(-column*extinction);
    float through=(1.-fresnel)*innerPass*farPass*escape*valid;
    vec3 refracted=displayRay(farPoint,exitRay,center,size,.082)*amplitude;
    vec3 transmitted=absorption*through*(refracted*.34+.062*back+.038*lampLight+.19*candle);
    float line=1.-smoothstep(.00045,.0025+widthPx*.55,abs(pos.y-liquid));
    float facets=pattern*fine*(1.-smoothstep(.036,.185+widthPx*48.,min(abs(cos(around+rise)),abs(cos(around-rise)))));
    float lip=smoothstep(.82,.98,abs(height));
    float glimmer=glint(specRay,toFire,.008,.054);
    vec3 flash=fire*glimmer*2.1+tv*(.055+.37*grazing);
    vec3 surface=(.011+.14*facets+.085*lip+.063*line)*(fire*.28+back+.31*lampLight);
    if(!water){surface+=vec3(.178,.032,.001)*filled*(.04+fill+.19*back);}
    return mix(surface+transmitted,lit+.17*transmitted,visible)+flash;
}
vec3 fixtures(vec2 p,vec3 photo,float level,vec3 balance){
    // Pools from the standing lamps, the votives and the ceiling cans.
    // Preserve the baked contact shadows and falloff in the materials.
    float left=pool(p,vec2(313.,469.),vec2(64.,90.));
    float right=pool(p,vec2(1460.,516.),vec2(115.,84.));
    float wash=pool(p,vec2(754.,319.),vec2(143.,221.))+pool(p,vec2(1020.,319.),vec2(143.,221.));
    float table=pool(p,vec2(877.,615.),vec2(350.,112.));
    float direct=0.;
    if(p.y<255.){
        float a=abs(p.x-887.);
        direct=pool(vec2(a,p.y),vec2(141.,186.),vec2(19.,12.))
            +pool(vec2(a,p.y),vec2(500.,199.),vec2(22.,14.))
            +pool(vec2(a,p.y),vec2(860.,106.),vec2(31.,16.));
    }
    float bulbs=direct+pool(p,vec2(313.,431.),vec2(33.,6.))
        +pool(p,vec2(1460.,486.),vec2(40.,7.))
        +pool(p,vec2(299.,526.),vec2(12.,13.));
    float local=left+right;
    vec3 diffuse=photo*photo;
    vec3 cold=vec3(.36,.58,.96)*(.009+.043*pool(p,vec2(347.,569.),vec2(205.,91.)));
    vec3 residual=min(diffuse,vec3(.105))*cold*(1.-smoothstep(.02,.4,bulbs));
    vec3 warm=mix(vec3(1.,.92,.82),balance,vec3(.38));
    float bounce=1.38+.79*wash+.99*local+.67*table;
    vec3 glow=vec3(1.,.63,.31)*(.028*local+(.043+diffuse.r*2.8)*bulbs);
    return residual+level*(diffuse*warm*bounce+glow);
}
vec3 samplePlate(vec2 q){return textureLod(interiorMap,q,0.).rgb;}
vec2 areaLight(vec3 delta,vec3 n,vec3 v,float r){
    vec3 l=normalize(delta);vec3 h=normalize(l+v);
    float nl=max(0.,dot(n,l));float nv=max(.001,dot(n,v));float nh=max(0.,dot(n,h));
    float a2=max(.016,r*r*r*r);
    float d=1.-nh*nh*(1.-a2);
    float k=(r+1.)*(r+1.)*.125;
    float g=1./((nl*(1.-k)+k)*(nv*(1.-k)+k));
    float spec=a2*g/(12.56637*d*d);
    return vec2(.09+nl,nl*spec)/(.42+dot(delta,delta));
}
// Transmission from the phosphor through the pressed faceplate. Use
// the refracted path length in glass (n=1.52) for absorption and the
// external angle for the reciprocal Fresnel term, for eye and room rays.
float glassThrough(float cosine){
    float c=clamp(cosine,0.,1.);
    float r=1.-c;
    float glassCos=sqrt(1.-.4328255*(1.-c*c));
    return (.9574-.9574*r*r*r*r*r)*exp(-.048/glassCos);
}
vec3 coveColor(vec3 p){
    // One arc length follows each short front return to its side.
    // Crossfade to the bottom edge samples as it turns behind the sofa.
    float front=.16*clamp((abs(p.x)-1.144)/.569,0.,1.);
    float run=.84*clamp((p.z+1.627)/2.87,0.,1.);
    float rear=smoothstep(-.145,.145,(p.z-1.243)-(abs(p.x)-1.713));
    vec3 side=diffuser(2.+step(0.,p.x),front+run);
    return mix(side,diffuser(1.,.5+p.x/3.426),rear);
}
float coveDistance(vec3 p){
    float front=length(vec2(max(0.,1.144-abs(p.x)),p.z+1.627));
    float side=length(vec2(abs(p.x)-1.713,max(0.,-1.627-p.z)));
    return length(vec2(min(front,min(side,abs(p.z-1.243))),p.y-2.027));
}
vec3 cityMap(vec2 q){return textureLod(waterfront,q,0.).rgb;}
vec3 facadeMap(vec2 q,float lod){
    // Three offline area-filtered scales keep fine windows stable as
    // their footprint changes without generating mipmaps during playback.
    vec3 middle=cityMap(vec2((2.+q.x)/3.,.5*q.y));
    if(lod<1.){return mix(cityMap(vec2(q.x*2./3.,q.y)),middle,lod);}
    return mix(middle,cityMap(vec2((4.+q.x)/6.,.5+.25*q.y)),lod-1.);
}
// Trace a finite disc back through the actual two banks of glazing.
// The penumbra widens with the distance from the frame.
float apertureLight(vec3 p,vec3 N,vec3 ray,float radius) {
    if(abs(ray.x)<.018){return 0.;}
    float bank=sign(ray.x);
    float span=(1.755*bank-p.x)/ray.x;
    if(span<=0.){return 0.;}
    vec3 hit=p+ray*span;
    float east=step(.0,bank);
    float left=mix(-1.786,.312,east);
    float pitchZ=mix(.6044,.462,east);
    float gap=min(min(hit.z-left,1.236-hit.z),min(hit.y-.449,2.011-hit.y));
    float frame=abs(fract((hit.z-left)/pitchZ+.5)-.5)*pitchZ;
    float blur=.002+radius*span;
    float beam=smoothstep(-blur,blur,gap)*smoothstep(.014-blur,.014+blur,frame);
    float pane=.92*(1.-pow(1.-abs(ray.x),5.));
    return pane*beam*max(0.,dot(N,ray));
}

// Unpolarized dielectric Fresnel reflectance at the air/water interface.
float waterF(float cosine) {
    float c=clamp(cosine,0.,1.);
    float eta=1.333;
    float ct=sqrt(1.-(1.-c*c)/(eta*eta));
    float rs=(c-eta*ct)/(c+eta*ct);
    float rp=(eta*c-ct)/(eta*c+ct);
    return .5*(rs*rs+rp*rp);
}
// The resolved swell and wakes tilt the local mean normal. Integrate
// the remaining wind ripples with a Gaussian slope distribution.
float glintPath(vec3 eyeRay,vec4 source,vec3 slope) {
    if(source.y< -source.w){return 0.;}
    vec3 h=eyeRay+source.xyz;
    float c=max(.04,dot(slope,h)*inversesqrt(max(1e-9,dot(h,h))));
    float c2=c*c;
    float variance=.003+.00512*1.1+source.w*source.w*.25;
    return exp((c2-1.)/(variance*c2))/(c2*c2);
}

// The reflected cone arrives from below, through the same apertures.
// Bound the specular footprint to the visible harbour grid at sea level.
// Integrate the wave slopes here so a still room does not shimmer.
vec3 throughGlass(vec3 p,vec3 N,vec4 source,vec4 power,float waterOpen) {
    if(source.y< -.01 || power.g<=.00001){return vec3(0.);}
    float direct=power.w*apertureLight(p,N,source.xyz,source.w);
    vec3 fromBay=source.xyz*vec3(1.,-1.,1.);
    float rangeX=.458*abs(source.x)/max(.001,source.y);
    float bay=smoothstep(1.54,2.1,rangeX)*(1.-smoothstep(22.,31.,rangeX));
    float fresnel=waterF(source.y);
    float bounce=waterOpen*bay*fresnel*apertureLight(p,N,fromBay,.047);
    return power.rgb*(direct+.39*bounce);
}

// Inverse vertical compression of the disc by differential refraction.
vec3 discOffset(vec3 ray,vec3 axis,float flatten) {
    vec3 top=vec3(0.,1.,0.)-axis*axis.y;
    vec3 q=ray-axis;
    return q+top*((flatten-1.)*q.y/max(.000001,dot(top,top)));
}

// LROC relative reflectance and LOLA relief in the Moon's rotating
// mean Earth frame. Only fragments inside the apparent disc visit here.
vec2 lunarGrid(vec2 uv,float w) {
    vec2 size=vec2(w,.5*w);
    vec2 pixel=clamp(uv*size,vec2(.5),size-.5);
    return cityMap((vec2(1284.,388.-w)+pixel)/vec2(1536.,512.)).rg*255.;
}
vec3 lunarSurface(vec3 offset,float pixelAngle) {
    // Exact nearest intersection in lunar radii. Subtracting two
    // squared astronomical distances would lose the entire limb in float.
    vec3 axis=luna.xyz;
    vec3 sight=normalize(axis+offset);
    vec3 tangent=(sight*dot(sight,axis)-axis)/sin(luna.w);
    vec3 sphere=normalize(tangent-sight*sqrt(max(0.,1.-dot(tangent,tangent))));
    vec3 q=vec3(dot(sphere,lunarX.xyz),dot(sphere,lunarY.xyz),dot(sphere,lunarZ.xyz));
    vec2 uv=vec2(.5+atan(q.y,q.x)*.15915494,.5-asin(clamp(q.z,-1.,1.))*.31830989);
    float w=exp2(clamp(floor(.5+log2(6.2831853*luna.w/pixelAngle)),4.,7.));
    vec2 grid=lunarGrid(uv,w);
    vec3 impact=tangent/(1.+(grid.g-128.)*(.08/1737.4));
    vec3 surface=normalize(impact-sight*sqrt(max(0.,1.-dot(impact,impact))));
    vec2 dx=vec2(1./w,0.);
    vec2 dy=vec2(0.,2./w);
    vec2 dh=vec2(lunarGrid(uv+dx,w).g-lunarGrid(uv-dx,w).g,
                        lunarGrid(uv-dy,w).g-lunarGrid(uv+dy,w).g)*(.08*w/(12.56637*1737.4));
    float latCos=max(.12,length(q.xy));
    vec3 east=(q.x*lunarY.xyz-q.y*lunarX.xyz)/latCos;
    vec3 north=(lunarZ.xyz-q.z*sphere)/latCos;
    vec3 face=normalize(surface-east*(dh.x/latCos)-north*dh.y);
    vec3 sunDir=incidenceMoon.xyz;
    float lit=max(0.,dot(face,sunDir));
    float seen=max(0.,dot(face,-sight));
    float ls=2.*lit/max(.001,lit+seen);
    vec3 shade=vec3(1.,.964,.884);
    float pen=earthShadow.w;
    if(pen>0.){
        float miss=length(surface-sunDir*dot(surface,sunDir)-earthShadow.xyz);
        float uncovered=smoothstep(3.671-pen,3.671+pen,miss);
        // Only sunlight transmitted through the atmospheric limb can
        // reach the central shadow. Approximate its red-biased spectrum.
        shade*=mix(exp(-vec3(.086,.155,.305)*76.),vec3(1.),uncovered);
    }
    // Both incident paths are reflected. The near-aligned Earth and
    // observer see almost the same hemisphere at every phase.
    vec3 earth=lunarY.w*vec3(.79,.9,1.)*seen;
    return (celestial.z*grid.r/128.)*(shade*ls*lunarX.w+earth);
}

// Surface radiance in units of the mean solar photosphere. Apply a
// common exposure and display curve only after atmospheric extinction.
vec3 exposeBody(vec3 energy,float night) {
    vec3 exposed=energy*mix(15000.,640000.,night);
    return sqrt(exposed/(1.+exposed));
}

// Relative optical path through the atmosphere. The horizon is finite
// because a grazing ray leaves Earth's curved shell.
float airMass(float height) {
    float h=clamp(height,0.,1.);
    return 1./(h+.50572*pow(6.07995+degrees(asin(h)),-1.6364));
}
// The four Cycles swatches contain measured yarn and pile relief.
float swatch(vec2 st,vec2 tile){
    vec2 q=(tile+.002+.996*fract(st))*.5;
    return textureLod(stillLife,q,0.).r;
}
// These material islands come from flat areas of the original Den.
// Only the prints use a complete chart. All furnishing coordinates are
// in object or room space and remain fixed when the camera moves.
vec3 denSample(vec2 origin,vec2 span,vec2 q) {
    vec2 st0=(origin+span*clamp(q,vec2(0.),vec2(1.)))/vec2(512.,1024.);
    return textureLod(interiorMap,st0,0.).rgb;
}
vec3 denRepeat(vec2 origin,vec2 span,vec2 q) {
    return denSample(origin,span,abs(2.*fract(q*.5)-1.));
}
// A square centimetre-scale light field for each room plane. Keep
// sampling inside the half-texel margins of the selected chart.
float denDirect(vec3 p,int finish0) {
    vec2 floor0=vec2((p.x+3.8)/7.6,(p.z+2.68)/6.12);
    vec2 lightPixel=vec2(-1.);
    if((finish0==57 || finish0==241) && p.y<.059){
        lightPixel=vec2(.5,384.5)+floor0*vec2(255.,223.);
        if(p.x< -3.8){
            lightPixel=vec2(256.5,864.5)+vec2((p.x+7.70)/3.9,(p.z+.2)/1.72)*vec2(255.,159.);
        }
        if(p.x>3.8){
            lightPixel=vec2(.5,864.5)+vec2((p.x-3.8)/3.22,(p.z+2.68)/6.12)*vec2(255.,159.);
        }
    }else if(finish0==195 && p.y>3.18 && abs(p.x)<3.8){
        lightPixel=vec2(256.5,384.5)+floor0*vec2(255.,223.);
    }else if(finish0==240 && p.x>= -3.801 && p.x<=7.021 && p.z>= -2.681 && p.z<=3.441){
        if(abs(p.z+2.68)<.005 || abs(p.z-3.44)<.005){
            lightPixel=vec2(.5+256.*step(0.,p.z),608.5)+vec2((p.x+3.8)/10.82,p.y/3.2)*vec2(255.,127.);
        }else if(p.x< -3.799 || p.x>7.019){
            lightPixel=vec2(.5+256.*step(0.,p.x),736.5)+vec2(floor0.y,p.y/3.2)*vec2(255.,127.);
        }
    }
    if(lightPixel.x<0.){return -1.;}
    vec2 st0=lightPixel/vec2(512.,1024.);
    float exposure0=textureLod(interiorMap,st0,0.).rgb.r;
    float power0=exposure0*exposure0;
    return 1.23*power0/max(.042,1.-power0);
}
// Hand-cut opalescent sheets. Heights follow the revolved profile.
// The same cut pattern filters the rays leaving the shade.
vec4 cameo(vec2 q,float blur) {
    float section=q.x*16.;
    float rib=abs(fract(section)-.5);
    float join=.5-rib;
    float cusp=.119+.146*(1.-4.*rib*rib);
    float gem=abs(q.y-.578)+rib*.22;
    float band=min(abs(q.y-.461),abs(q.y-.695));
    float sill=.020*(1.+cos(6.2831853*section));
    float edge=min(min(q.y-sill,1.-q.y),abs(q.y-.315));
    float radius=sqrt(max(.016,1.-q.y*q.y));
    float seam=min(min(abs(gem-.095),band),min(join*.437*radius,min(edge,abs(q.y-cusp))));
    float aa=max(.002,blur);
    float lead=1.-smoothstep(.009-aa,.009+aa,seam);
    float roll=.5+.5*cos(floor(section)*2.39+step(.69,q.y)*1.57);
    vec3 opal=mix(vec3(.863,.469,.169),vec3(.944,.763,.485),roll);
    vec3 ruby=mix(vec3(.317,.064,.015),vec3(.561,.111,.019),roll);
    vec3 caramel=mix(vec3(.655,.219,.044),vec3(.881,.42,.088),roll);
    vec3 arch=mix(caramel,ruby,smoothstep(cusp-aa,cusp+aa,q.y));
    vec3 sheets=mix(arch,opal,smoothstep(.315-aa,.315+aa,q.y));
    return vec4(mix(ruby,sheets,smoothstep(.094-aa,.094+aa,gem)),lead);
}
vec4 pendant(vec3 p0,vec3 normal,vec2 st,float pitch0) {
    vec3 eyeRay=normalize(eye.xyz-p0);
    float cosine=clamp(abs(dot(normal,eyeRay)),0.,1.);
    vec4 pane=cameo(st,min(.026,pitch0*1.88));
    float sector=floor(st.x*16.);
    vec2 vein=vec2(st.x*83.+sin(st.y*9.+sector)*.49,st.y*1.8+sector*13.);
    float swirl=pattern(vein*vec2(1.81,1.47))-.5;
    float streak=pattern(vein*vec2(5.,1.7)+swirl*1.9)-.5;
    float milk=clamp(.22+.46*swirl+.22*streak,.01,.5);
    vec3 pigment=mix(pane.rgb,vec3(.957,.826,.61),milk*sqrt(pane.g));
    float optical=(.99-.38*swirl-.16*streak)/sqrt(.567+.433*cosine*cosine);
    vec3 trans=exp(log(pigment)*optical);
    vec3 bulb=vec3(5.35,1.881,1.03)-p0;
    // Milk glass transmits irradiance diffusely. Depth stops the view
    // ray at the nearest pane, so only the open base reveals the lamp.
    vec3 lampPower=lamp.rgb*lamp.w;
    vec3 energy=lampPower*.41*abs(dot(normal,normalize(bulb)))/(.022+dot(bulb,bulb));
    float sheen=.038+.42*pow(1.-cosine,5.);
    float glint=pow(max(0.,dot(reflect(-eyeRay,normal),normalize(vec3(-2.,1.,-.2)))),32.);
    float roomLight=.009+.07*daylight.x+.072*lamp.w;
    vec3 flux=trans*(energy+roomLight)+sheen*roomLight*(1.+glint*4.);
    vec3 solder=vec3(.108,.066,.044)*roomLight*(1.+glint*2.);
    vec3 result=mix(flux,solder,pane.a);
    return vec4(sqrt(result/(1.+result*.69)),1.);
}
// Intersect a ray from the bulb with the revolved shade profile. Each
// interval is a truncated cone. Below the lip, light escapes untinted.
vec3 pendantBeam(vec3 p0) {
    vec3 ray0=p0-vec3(5.35,1.881,1.03);
    float slope0=ray0.y/max(.001,length(ray0.xz));
    float azimuth=fract(atan(ray0.x,ray0.z+.000001)/6.2831853+1.);
    float r0=1.;float r1=.995;float h0=0.;float h1=.17;
    if(slope0>-.188){h0=.17;h1=.38;r0=.995;r1=.953;}
    if(slope0>.0042){h0=.38;h1=.58;r0=.953;r1=.85;}
    if(slope0>.219){h0=.58;h1=.78;r0=.85;r1=.64;}
    if(slope0>.574){h0=.78;h1=.93;r0=.64;r1=.38;}
    if(slope0>1.327){h0=.93;h1=1.;r0=.38;r1=.09;}
    float t0=clamp((.121+slope0*.354*r0-.322*h0)/max(.001,.322*(h1-h0)-slope0*.354*(r1-r0)),0.,1.);
    vec4 pane=cameo(vec2(azimuth,mix(h0,h1,t0)),.068);
    vec3 through=mix(pane.rgb,vec3(.81,.481,.205),.75)*(1.-.077*pane.a);
    return mix(vec3(1.),through,smoothstep(-.46,-.23,slope0))*(1.-smoothstep(1.6,2.9,slope0));
}
void main(){
    vec3 N=normalize(n);
    vec3 observer=eye;
    if(lookingGlass)observer.x=2.*(-7.621)-observer.x;
    vec3 V=normalize(observer-p);
    vec3 a=base;
    vec3 emission=vec3(0.);
    vec3 tint=lamp.rgb*lamp.rgb;
    float shine=.026;
    float pitch=length(vec2(dFdx(uv.y),dFdy(uv.y)));
    float pixelWidth=max(length(dFdx(p)),length(dFdy(p)));
    float widthUV=max(length(dFdx(uv)),length(dFdy(uv)));
    vec3 cityPlane=cross(dFdx(p),dFdy(p));
    // Intersect the eye ray with the silver, in metres. Remove backing
    // only through the aperture. Ordinary depth then occludes the reflected
    // image at the moulding, lamp, table and both sides of the passage.
    if(lookingGlass || (finishId==5 && p.x<= -7.6209)){
        float distanceX=observer.x-p.x;
        float tGlass=(observer.x+7.621)/distanceX;
        vec2 pane=abs(observer.yz+tGlass*(p.yz-observer.yz)-vec2(1.546,.66));
        bool within=pane.x<=.384 && pane.y<=.247;
        if(lookingGlass){
            if(p.x<= -7.6209 || !within){discard;}
        }else if(within){discard;}
    }
    vec3 source=vec3(1.641,1.627,-2.228);
    vec3 overhead=vec3(0.,3.036,-1.48);
    if(finishId==6){source=vec3(-1.59,2.73,-2.23);overhead=vec3(0.,2.81,.02);}
    if(finishId==7){source=vec3(-1.28,2.265,-1.911);overhead=vec3(2.32,1.68,-1.53);}
    if(finishId==8){source=vec3(sign(p.x)*1.66,2.12,-2.25);overhead=vec3(0.,2.98,.12);}
    if(finishId==9){source=vec3(sign(p.x)*3.99,2.5,-1.99);overhead=vec3(0.,4.21,.51);}
    if(finishId==10){source=vec3(-.69,1.977,-.64);overhead=vec3(.69,1.977,-.64);}
    // Direct light follows solar altitude. The two banks receive different
    // amounts of low sun as the light moves from east to west.
    float sunSide=clamp(.53+.47*daylight.w*clamp(p.x*.66,-1.,1.),0.,1.);
    float gold=daylight.y*(.39+.61*sunSide);
    vec3 twilight=vec3(.053,.083,.19)*daylight.z;
    vec3 horizon=mix(vec3(.034,.057,.105),vec3(.73,.824,.974),daylight.x);
    vec3 skylight=horizon*vec3(1.,1.-.24*gold,1.-.56*gold)+vec3(.46,.086,.012)*gold+twilight;
    float lunarAltitude=smoothstep(-.009,.013,luna.y);
    float night=1.-smoothstep(-.205,-.035,solar.y);
    vec3 silver=vec3(.68,.798,1.);
    // Night adaptation after evaluating physical irradiances.
    vec4 adaptedMoon=vec4(lunarFlux.rgb*lunarZ.w,lunarFlux.w);
    float moonlight=adaptedMoon.g*night;
    vec3 windowSun=vec3(0.);
    if(finishId==10){
        // Exposure adapts after sunset. Diffuse skylight still reaches
        // the far wall when the directional source is behind a building.
        vec3 reflected=adaptedMoon.rgb*silver*night;
        skylight+=reflected*.088;
        if(m==52){
            windowSun=throughGlass(p,N,solar,solarFlux,celestial.x)
                +silver*(.145*night)*throughGlass(p,N,luna,adaptedMoon,celestial.y);
        }
    }
    // The curtained living rooms face south. The woven fabric and
    // finite opening spread the sunlight and soften the edges of the pool.
    if((finishId==5 || finishId==6 || finishId==7) && solar.y>0.){
        vec3 sun=vec3(-solar.x,solar.y,-solar.z);
        float denRoom=1.-step(.5,abs(float(finishId)-5.));
        float loftRoom=1.-step(.5,abs(float(finishId)-7.));
        float span=max(0.,(p.z+2.61)/max(.045,-sun.z));
        vec2 hit=p.xy+sun.xy*span;
        float centre=mix(2.48,2.09,denRoom)-.24*loftRoom;
        vec2 size=vec2(.435+.48*denRoom+.295*loftRoom,1.01+.24*denRoom-.2*loftRoom);
        vec2 gap=size-abs(hit-vec2(centre,1.68+.13*loftRoom));
        float blur=.062+span*(.23-.19*loftRoom);
        float apertureMask=smoothstep(-blur,blur,min(gap.x,gap.y))*smoothstep(.0,.22,-sun.z);
        vec3 sunshine=mix(vec3(.962,.89,.765),vec3(1.,.402,.126),daylight.y);
        float incidence=max(0.,dot(N,sun));
        windowSun=sunshine*apertureMask*incidence*(.126+.47*loftRoom)*smoothstep(.0,.135,sun.y);
    }
    // Virtual phosphor sits behind the pressed glass. Refract the eye ray
    // into the slab (index 1.52) and intersect its inner tangent plane.
    // Project the lateral path in cabinet coordinates, including rotation.
    float sn=sin(spin);
    float cs=cos(spin);
    vec3 inside=refract(-V,N,.65789474);
    vec3 shift=inside/max(.2,-dot(inside,N))+N;
    vec2 ratio=vec2(max(.01,aperture.x),max(.01,-aperture.y));
    vec2 path=vec2(shift.x*cs-shift.z*sn,-shift.y)*.031*ratio/max(ratio.x,ratio.y);
    vec2 beamUV=m==26&&curved?base.rg+path:uv;
    float fieldPitch=length(vec2(dFdx(beamUV.y),dFdy(beamUV.y)));
    // The light guides stay fixed to the console top and the two upper returns.
    if (m==56 || (finishId==10 && m==52 && int(base.b*255.+.5)==233)) {
        if (!led) {color=vec4(.035,.038,.041,1.);return;}
        if (!hasPicture) {
            float transmit=min(.98,.83*sqrt(amplitude));
            color=vec4(vec3(.105*sqrt(amplitude)),1.-transmit);return;
        }
        vec3 milk=vec3(0.);
        if(m==56){milk=diffuser(1.,.5+p.x/2.17);}else{milk=coveColor(p);}
        float cover=.87+.13*abs(dot(N,V));
        vec3 emissionRGB=1.55*amplitude*milk*cover;
        color=vec4(sqrt(emissionRGB/(1.+.55*emissionRGB)),1.);return;
    }
    if (auditorium && (m==52 || m==54 || m==55)) {
        // The room sees the front of a large diffuse screen. There are
        // no perimeter LEDs or illuminated borders behind a projection.
        int finish=int(base.b*255.+.5);
        vec3 lens=vec3(0.,3.27,3.596);
        vec3 centre=vec3(0.,1.79,-2.31);
        vec2 halfSize=stripBox.zw*.5;
        float opening=feet.x;
        float shutter=feet.y;
        float aisle=feet.z;
        vec3 film=vec3(.3,.33,.37);
        if (hasPicture) {
            film=mix(mix(cell0,cell3,.5),mix(cell2,cell5,.5),smoothstep(-2.5,2.5,p.x))*.56+(cell1+cell4)*.22;
        }
        // Each material receives its own baked occlusion and direct irradiance.
        vec4 energy=transport*transport;
        energy=energy/max(vec4(.025),1.-energy);
        float patternNoise=noise(floor((p.xy+p.z*vec2(.33,.76))*864.));
        float sheen=pow(1.-abs(clamp(dot(N,V),-1.,1.)),3.);
        vec3 pigment=vec3(.137,.083,.068);
        vec3 selfLight=vec3(0.);
        float metal=0.;
        if (finish==224) {
            vec3 mohair=samplePlate(vec2(.507,.005)+uv*vec2(.486,.489));
            // On the crown use the cloth's horizontal graiN. Front UVs
            // become nearly edge-on here and would smear the fabric.
            vec3 pile=samplePlate(vec2(.62,.22)+fract((p.xz+p.y*vec2(.1,.45))*.96)*.18);
            pigment=mix(mohair,pile*1.21,smoothstep(.28,.87,abs(N.y)))*(.98+.16*patternNoise+.32*sheen);
        } else if (finish==238 || finish==239) {
            pigment=samplePlate(vec2(.704,.115)+uv*.117)*.67;
            metal=.09;
        } else if (finish==236) {
            pigment=samplePlate(vec2(.004,.506)+.488*vec2(fract(uv.x*8.),1.-uv.y));
            metal=.23* pigment.r;
        } else if (finish==237) {
            vec3 drape=samplePlate(vec2(.01,.05)+vec2(uv.y*.27,uv.x*.381));
            pigment=drape*(.54+.68*max(0.,N.z));
        } else if (finish==225) {
            vec2 gilt=vec2(.008+.48*fract((p.y+p.z+p.x*.27)*.7),.507+.014*fract(p.x*5.));
            vec3 patina=samplePlate(gilt);
            float edge=pow(1.-abs(clamp(dot(N,V),-1.,1.)),2.);
            pigment=mix(vec3(.64,.382,.149),patina,.41)*(.78+.46*edge+.18*patternNoise);
            metal=.46;
        } else if (finish==226) {
            float weave=cos((p.x+p.z)*48.)*cos((p.x-p.z)*48.);
            pigment=vec3(.23,.065,.053)*(.73+.16*weave+.21*patternNoise);
        } else if (finish==227) {
            pigment=vec3(.024,.018,.022);
        } else if (finish==228) {
            float along=p.x+p.z;
            vec2 wallGrid=vec2(fract(along*.643),clamp(1.-p.y/4.6,0.,1.));
            pigment=samplePlate(vec2(.504,.505)+wallGrid*.49)*.81;
            metal=.22*smoothstep(.18,.55,pigment.g);
        } else if (finish==232) {
            vec2 moulding=vec2(fract((p.x+p.z)*.93),fract(p.y*.54+p.z*.62));
            vec3 walnut=samplePlate(vec2(.504,.505)+vec2(.016,.48)*moulding);
            pigment=mix(walnut*.81,vec3(.215,.147,.119),smoothstep(4.38,4.50,p.y));
        } else if (finish==229) {
            float opal=abs(dot(N,V));
            float pilot=(1.-smoothstep(3.,4.,p.y))*(.051+.19*opal*opal);
            selfLight=vec3(1.,.56,.216)*(pilot+lamp.w*(1.62+.75*opal));
        } else if (finish==230) {
            selfLight=vec3(.31,.093,.013)*(1.+2.4*aisle);
        } else if (finish==231) {
            // The frosted port shows only a broad reversed wash.
            vec2 q=(p.xy-lens.xy)/.154;
            vec3 portColor=mix(film,mix((cell2+cell5)*.5,(cell0+cell3)*.5,smoothstep(-1.,1.,q.x)),.5);
            selfLight=(portColor*1.78+.087)*shutter*(1.-.44*dot(q,q));
        }
        vec3 wallLamp=vec3(sign(p.x)*3.915,1.99,-2.015);
        vec3 ceilingLamp=vec3(sign(p.x)*.92,4.43,.53);
        // Lens falloff and fabric reflectance are in the traced transfer.
        // Masking, the moving curtain and the douser share the image cue.
        float reception=min(1.8,energy.z);
        float bounce=amplitude*shutter*opening*min(1.,halfSize.x*halfSize.y/2.565);
        vec3 reflectedFilm=screenFlux.rgb*bounce;
        if(!hasPicture){reflectedFilm=film*reception*bounce;}
        vec3 auditoriumLight=reflectedFilm*(16.5-8.1*screenFlux.a);
        vec3 house=tint*lamp.w*(.17+min(2.9,energy.x)*1.5);
        vec3 stage=pigment*pigment*(house+.015+auditoriumLight);
        stage+=metal*(tint*lamp.w*(.29*pow(max(0.,dot(reflect(-V,N),normalize(wallLamp-p))),18.)+.15*pow(max(0.,dot(reflect(-V,N),normalize(ceilingLamp-p))),32.))+.12*auditoriumLight);
        if(metal>.04 && hasPicture && screenFlux.a>0.){
            vec3 specular=displayRay(p,reflect(-V,N),centre,halfSize*2.,.18);
            stage+=specular*(metal*bounce*screenFlux.a)*(.067+.29*sheen);
        }
        // Low amber pilot lamps remain on after the main house cue.
        if (finish==225 || finish==236 || finish==228 || finish==232) {
            float trim=exp(-abs(p.y-3.72)*4.2)+.39*exp(-abs(p.y-1.17)*5.);
            float shaft=exp(-abs(abs(p.x)-3.91)*3.2);
            vec3 sideLamp=vec3(4.34,2.226,.565+clamp(round((p.z-.565)/1.99),-1.,1.)*1.99);
            vec3 rearLamp=vec3(1.39+2.45*step(2.615,abs(p.x)),2.24,3.89);
            vec3 atWall=vec3(abs(p.x),p.yz);
            float range=min(distance(wallLamp,p),min(distance(atWall,sideLamp),distance(atWall,rearLamp)));
            float local=.28/(1.+22.*range*range);
            stage+=pigment*pigment*vec3(1.,.59,.27)*(.045+.17*trim+.17*shaft+local);
            stage+=vec3(1.,.46,.16)*(.092*local+metal*.09*sheen);
        }
        if (m==54 || finish==237) {
            // Keep the material attached to its moving seam. Falloff is
            // evaluated in metres so the fabric moves through the light.
            vec2 woven=vec2(.004,.004)+uv*.492;
            vec3 cloth=samplePlate(woven);
            float foot=exp(-1.6*max(0.,p.y-.3));
            float graze=.22+.78*max(0.,N.z-.37*sign(p.x)*N.x);
            float key=.58+.42*cos(4.1*p.x+.2*p.y);
            float fall=.36+.66*foot+.67*key;
            vec3 wash=(.089+lamp.w*(.86+.37*(1.-opening)))*vec3(1.,.75,.59);
            vec3 diffuse=(wash*fall+(.19*film*bounce+.52*auditoriumLight))*(.4+.60*graze);
            if (m==54) {
                stage=cloth*cloth*diffuse+cloth*(.011+.049*sheen);
            } else {
                stage=pigment*pigment*diffuse*(.55+.45*max(0.,N.z));
            }
        }
        if (m==55) {stage=vec3(.00056,.00036,.00046)*(.21+lamp.w);}
        // Clip the eye segment against the six planes of the projector
        // frustum. Its length in the haze is the single-scattering weight.
        vec3 extent=centre-lens;
        vec3 ray=p-eye;
        vec3 rel=eye-lens;
        float low=0.;
        float high=1.;
        for (int j=0;j<6;j++) {
            vec3 plane=vec3(0.,0.,-1.);
            float bias=0.;
            if (j==1) {plane.z=1.;bias=-extent.z;}
            if (j>1) {
                vec2 dir=vec2(1.,0.);
                if (j>=4) {dir=vec2(0.,1.);}
                float spread=dot(dir,halfSize);
                if (j==3 || j==5) {dir=-dir;}
                plane=vec3(dir,(spread-dot(dir,extent.xy))/extent.z);
            }
            float dist=dot(plane,rel)+bias;
            float rate=dot(plane,ray);
            if (rate>.00001) {low=max(low,-dist/rate);}
            else if (rate<-.00001) {high=min(high,-dist/rate);}
            else if (dist<0.) {high=-1.;}
        }
        float thickness=max(0.,high-low)*length(ray);
        float aim=max(.0,dot(-V,normalize(lens-eye)));
        float forward=pow(aim,38.);
        vec3 haze=(film+.002)*shutter*opening*(thickness*(.0048+.036*forward)+.082*pow(aim,125.));
        // A cross-lit nap catches highlights along the top of each seat.
        if (finish==224) {
            float crown=max(0.,N.y-.27*N.z);
            // Grazing reflections from velour remain broad, while the metal
            // above picks up a narrower image of the projection surface.
            float facing=max(0.,dot(reflect(-V,N),normalize(centre-p)));
            stage+=auditoriumLight*(.034+.14*crown*crown+.089*sheen+.055*facing*facing);
        }
        if (finish==238 || finish==239) {
            stage+=vec3(.073,.023,.024)*(.3+lamp.w)*(.16+.94*sheen);
        }
        // The aisle circuit comes up before the house. Light fades
        // across the steps and catches the seat edges nearest the aisles.
        float floorWash=exp(-2.8*max(0.,p.y))*(.19+.81*smoothstep(1.8,3.64,abs(p.x)));
        stage+=aisle*floorWash*(.041+.42*pigment*pigment)*vec3(1.,.49,.18);
        if (finish==230) {stage+=vec3(.18,.074,.016)*(1.+1.1*aisle);}
        if (finish==229) {stage+=vec3(.082,.046,.021)*max(0.,N.y);}
        float radius=length((p.xy-lens.xy)/.154);
        if (p.z>3.56 && radius<2.1) {
            float ring=exp(-abs(radius-1.11)*92.)+.38*exp(-abs(radius-1.31)*64.);
            stage+=(film+.16)*(.082*ring+.024*exp(-radius*radius))*shutter;
        }
        stage+=selfLight+haze;
        // Compositor-only streams keep the native picture. Admit a faint
        // diffuse wash on nearby seats, away from the screen surround.
        float through=0.;
        if (!hasPicture && composite && p.z>-.9 && p.z<eye.z && finish==224) {
            through=min(.16,.08*reception*bounce);
        }
        color=vec4(sqrt(stage/(1.+stage*.67))*(1.-through),1.-through);return;
    }
    if(m==53 || (m>=57 && m<=83)){
        // Solar altitude sets the sky, and the position of the eye determines
        // the apparent scattering angle. No clock loop or moving sky texture.
        float day=daylight.x;
        float altitude=clamp(-V.y,0.,1.);
        float mu=clamp(dot(-V,solar.xyz),-1.,1.);
        float sunlit=smoothstep(-.014,.027,solar.y)*optics.z;
        float rim=1.-smoothstep(.0,.46,altitude);
        vec3 air=mix(vec3(.023,.042,.094),vec3(.134,.347,.641),sqrt(day));
        vec3 haze=mix(vec3(.099,.121,.194),vec3(.733,.812,.912),sqrt(day));
        vec3 copper=mix(vec3(1.,.333,.128),vec3(1.,.68,.373),smoothstep(-.08,.16,solar.y));
        float facingSun=.23+.77*max(0.,mu);
        vec3 tintSky=mix(haze,copper,daylight.y*facingSun*.86)+daylight.z*vec3(.405,.114,.163)*facingSun;
        vec3 mist=mix(air+twilight,tintSky,rim);
        vec3 radiance=mist;
        if(m==63 || m>=74){
            int kind=int(base.g*255.+.5);
            float metres=length(p-eye)/.0076;
            float dark=1.-smoothstep(-.096,.021,solar.y);
            vec3 source=vec3(1.,.966,.886);
            float cd=0.;
            if(m==63){
                // FAA obstacle file lighting class. Use nominal red L-864
                // and white L-865/L-856 intensities, with unsynchronised
                // tower phases. The file does not publish flash epochs.
                float daylightMode=smoothstep(-.015,.075,solar.y);
                float rate=.5;
                float duration=.255;
                if(kind==0 || kind==6 || (kind<3 && dark>.5)){
                    source=vec3(1.,.049,.016);
                    cd=2000.*dark;
                }else{
                    rate=.6666667;
                    duration=.098;
                    cd=mix(2000.,20000.,1.-dark);
                    if(kind==2 || kind==4){cd=mix(cd,270000.,daylightMode);}
                }
                float beat=abs(fract(harbor.x*rate+base.b)-.5)*2.;
                if(harbor.x>=0.){cd*=1.-smoothstep(.52*duration,duration,beat);}
            }else{
                // COLREGS sectors in vessel coordinates. Positive X is
                // port; a vessel seen from astern only shows stern white.
                vec4 pose=fleet[m-74];
                vec2 course=normalize(V.xz)*sign(pose.z);
                float large=step(50.,abs(pose.z));
                cd=mix(4.3,12.,large);
                if(kind==5){
                    // Shielded deck work lights.
                    source=vec3(1.,.808,.521);
                    cd=7.;
                }else if(kind==3){
                    if(course.y>=-.38268343){discard;}
                }else if(kind!=4){
                    if(course.y<-.38268343){discard;}
                    if(kind==1){
                        if(course.x<0.){discard;}
                        source=vec3(1.,.038,.009);
                    }else if(kind==2){
                        if(course.x>0.){discard;}
                        source=vec3(.013,1.,.236);
                    }else{cd=mix(52.,94.,large);}
                }
                cd*=dark;
            }
            // Point illuminance at the eye (lux), atmospheric extinction
            // and a display-referred lens spread. No luminous facade layer.
            float lux=cd*exp(-.00012*metres)/max(1.,metres*metres);
            float response=1.-exp(-lux*mix(57000.,135.,day));
            float r2=dot(uv,uv);
            float spread=response*(1.4*exp(-7.1*r2)+.117*exp(-2.85*r2));
            if(spread<.084){discard;}
            radiance=source*spread+mist*.14;
        }else if(m==62){
            float portLight=1.-smoothstep(-.107,.031,solar.y);
            // Earth curvature is baked in the survey mesh. Haze increases
            // with optical distance, including across the far harbour.
            float rangeKm=length(p-eye)/7.6;
            float fog=1.-exp(-rangeKm*mix(.068,.093,day));
            vec3 fogTone=mix(vec3(.146,.157,.216),tintSky,sqrt(day));
            vec3 terrain=mix(vec3(.036,.061,.106),vec3(.124,.209,.237),sqrt(day));
            vec2 station=(p.xz-eye.xz*.9924)*131.579;
            float patternSeed=noise(floor(station*.074));
            float facadeLight=noise(floor(vec2((station.y+station.x)*.14,uv.x*.29)));
            if(uv.y<.5){
                radiance=terrain*(.83+.29*patternSeed)+portLight*vec3(.91,.531,.234)*smoothstep(.87,1.,patternSeed)*.33;
            }else if(uv.y<3.5){
                float deck=1.-step(.25,abs(uv.y-1.));
                float cable=step(2.5,uv.y);
                float mark=fract((station.x+station.y)*.036);
                float bulb=smoothstep(.89,1.,mark);
                vec3 lamps=mix(vec3(1.,.628,.276),vec3(.829,.925,1.),cable);
                radiance=vec3(.23,.272,.319)*(.34+.82*day)+lamps*portLight*(.08+(deck+.67*cable)*bulb+.49*(1.-deck-cable));
            }else if(uv.y>4.5){
                // Port equipment rises above the lighter warehouse and container roofs.
                float truss=1.-step(5.5,uv.y);
                vec3 iron=mix(vec3(.294,.322,.359),vec3(.453,.228,.135),truss);
                float beacon=truss*smoothstep(57.,68.,uv.x)*smoothstep(.77,.92,facadeLight);
                radiance=iron*(.15+.83*day)*(.81+.32*patternSeed);
                radiance+=portLight*(vec3(.98,.296,.068)*beacon+vec3(.864,.591,.284)*smoothstep(.825,.958,facadeLight)*.55);
            }else{
                // Normals recovered from each shared-index plane reveal
                // the different sunlit and shaded sides of distant blocks.
                vec3 wallNormal=cityPlane*sign(dot(cityPlane,V))/max(length(cityPlane),.00000001);
                float sunFace=max(0.,dot(wallNormal,solar.xyz));
                float slope=abs(wallNormal.x);
                float block=noise(floor(station*.011));
                float cold=.5+.48*sin(block*17.+wallNormal.z*19.);
                float row=noise(vec2(floor(uv.x*.26),floor((station.x+station.y)*.044)));
                vec3 glass=mix(vec3(.117,.185,.242),vec3(.523,.478,.401),slope*.56+.44*block);
                vec3 lamps=mix(vec3(1.,.693,.381),vec3(.692,.841,1.),cold);
                float occupancy=1.-smoothstep(7.,14.,fract(harbor.z/24.+.5)*24.);
                float elevation=smoothstep(0.,243.,uv.x);
                vec3 rimGlass=mix(glass,mist,.29*elevation);
                radiance=rimGlass*(.09+sqrt(day)*(.41+.17*patternSeed+.218*row)+sunlit*.49*sunFace);
                radiance+=portLight*lamps*(.31+.61*occupancy)*(.061+.85*smoothstep(.36,.95,.47*row+.53*facadeLight));
            }
            if(uv.y>4.5){
                float rail=1.-smoothstep(.5,2.1,abs(uv.x-4.4));
                float pools=smoothstep(.57,.91,pattern(station*.022));
                radiance+=portLight*vec3(.971,.666,.341)*rail*pools*.77;
            }
            radiance=mix(radiance,fogTone,fog*.87);
        }else if(m==61){
            // The copper, granite and Fort Wood are separate receivers.
            // Model grazing floodlights rising from the plinth at night.
            float cloth=step(48.5,uv.x);
            float lawn=1.-step(.25,abs(uv.y-2.));
            vec3 pedestal=mix(base,vec3(.761,.697,.572),1.-step(.5,uv.y));
            vec3 patina=mix(pedestal,base,cloth);
            vec3 finish=mix(patina,vec3(.338,.448,.189),lawn);
            float facing=max(0.,dot(N,solar.xyz));
            vec3 skyLight=mix(vec3(.621,.73,.83),vec3(.91,.749,.611),gold);
            vec3 directSun=mix(vec3(1.,.945,.83),copper,gold);
            vec3 direct=directSun*sunlit*facing*.78+skyLight*(.32+.14*N.y)*sqrt(day);
            float grazing=max(.0,dot(N,normalize(vec3(-.55,-.82,.29))));
            vec3 wash=mix(vec3(1.,.772,.534),vec3(.762,1.,.917),cloth);
            float lamps=(.29+.72*grazing+.44*abs(N.x))*(1.-lawn)*smoothstep(2.,13.,uv.x);
            float flame=smoothstep(91.9,93.8,uv.x)*(1.-step(.5,uv.y));
            radiance=finish*(direct+.083+night*lamps*wash)+flame*vec3(1.38,.89,.213);
            vec3 local=p-(eye-vec3(0.,1.278,.13))*(1.-.0076);
            vec2 site=(local.xz-vec2(6.2745,1.43472))/.0076;
            float stoneJoint=abs(fract(uv.x*.685)-.5);
            float grit=pattern(site*.83+uv.x*.512);
            // Exposed copper has a cool patina. The gilt torch catches
            // the direct sun differently from the oxidised robe below.
            if(uv.y<.5 && uv.x>48.5){
                float oxide=pattern(site*.47+uv.x*.128);
                float fold=pow(max(.0,dot(reflect(-V,N),solar.xyz)),22.);
                radiance*=mix(vec3(.876,.95,.95),vec3(1.145,1.061,.94),oxide);
                radiance+=sunlit*fold*mix(vec3(.11,.137,.159),vec3(.982,.759,.311),flame);
            }
            if(uv.y<1.5 && uv.x<49.){
                radiance*=.764+.237*grit+.141*smoothstep(.036,.09,stoneJoint);
                radiance+=vec3(.09,.08,.075)*smoothstep(3.,25.,uv.x);
            }
            if(lawn>.5){
                float r=length(site);
                float walk=1.-smoothstep(3.,4.,min(abs(r-55.),min(abs(r-49.),abs(site.x)+max(0.,-site.y))));
                float grass=.71+.43*pattern(site*.206)+.12*grit;
                float shade=1.-.55*(1.-smoothstep(39.,58.,r));
                radiance=mix(radiance*grass*shade,vec3(.645,.585,.493)*(.17+.75*sqrt(day)),walk);
                radiance+=night*vec3(.355,.228,.074)*exp(-.046*abs(r-42.));
            }
            if(uv.y>3.5){
                float leaf=pattern(site*.62+uv.x*.55);
                float canopy=.48+.34*N.y+.49*leaf;
                radiance=base*canopy*(.21+.52*sqrt(day)+.6*facing*sunlit);
                radiance+=vec3(.086,.071,.037)*night*leaf;
            }
            radiance=mix(radiance,tintSky,.071);
        }else if(m>=64 && m<=73){
            float spec=pow(max(0.,dot(reflect(-V,N),solar.xyz)),57.)*sunlit;
            float facing=max(0.,dot(N,solar.xyz))*sunlit;
            vec3 sheen=vec3(.64,.78,.96)*(.088+.164*sqrt(day))*max(0.,N.y);
            radiance=base*(.119+.486*sqrt(day)+.58*facing)+sheen+.215*spec;
            if(distance(base,vec3(40.,71.,99.)/255.)<.002){
                float bay=uv.x*.658;
                float frame=smoothstep(.025,.13,abs(fract(bay)-.5))*smoothstep(.02,.16,min(uv.y,1.-uv.y));
                vec3 cabin=vec3(1.,.772,.442)*(.64+.33*noise(vec2(floor(bay),float(m))));
                radiance=mix(radiance,mix(cabin,vec3(.1,.194,.283)+spec,day),frame);
            }
            if(m==73){
                // Pools of deck light under the gantries of the anchored
                // tanker. Their stations are measured in its local frame.
                vec3 deckPoint=(p-(eye-vec3(0.,1.278,.13))*.9924-vec3(0.,.82,.13))/.0076;
                float stem=deckPoint.z-fleet[9].y;
                float bay=clamp(round((stem+34.)/24.),0.,3.);
                vec3 d=vec3(fleet[9].x-deckPoint.x,13.-deckPoint.y,bay*24.-34.-stem);
                float incidence=max(0.,dot(N,normalize(d)));
                radiance+=base*vec3(1.,.81,.516)*night*incidence*(112./(4.+dot(d,d)));
            }
            radiance=mix(radiance,tintSky,.035);
        }else if(m==59){
            if(base.r<.22 && uv.y>.52+.47*pattern(vec2(uv.x*.147,2.))){discard;}
            radiance=base*(.18+.74*sqrt(day))*(.71+.43*pattern(uv*vec2(.22,3.)));
        }else if(base.r<.2 && V.y<=0.){
            // Apparent angular radii in radians. Use the actual fragment ray
            // to shade a sphere, so the crescent always faces the Sun.
            vec3 ray=-V;
            vec3 offset=discOffset(ray,luna.xyz,optics.y);
            float sep=length(offset);
            float pixelAngle=clamp(pixelWidth/max(.01,length(p-eye.xyz)),.000035,.0035);
            float aa=.59*pixelAngle;
            float lunarDisk=1.-smoothstep(luna.w-aa,luna.w+aa,sep);
            float mass=airMass(ray.y);
            vec3 loss=exp(-vec3(.086,.155,.305)*(mass-1.));
            // Beer-Lambert extinction, Rayleigh angular response and
            // forward aerosol scattering (Henyey-Greenstein, g = .76).
            vec3 scatter=1.-exp(-vec3(.045,.108,.265)*mass);
            vec3 rayleigh=scatter*(.75+.75*mu*mu);
            float aerosol=.4224*pow(max(.0576,1.5776-1.52*mu),-1.5);
            vec3 forward=solarFlux.rgb*(.013+.011*rim)*aerosol*(1.-exp(-.116*mass));
            // Intersect the viewing ray with an 8 km molecular layer and
            // test the solar ray against the limb of the Earth from there.
            // Distances in Earth radii, h = (8 - .060) / 6378.137.
            float layer=sqrt(altitude*altitude+.002491)-altitude;
            float limb=optics.w+layer*mu+.0501;
            float illuminated=smoothstep(-.036,.026,limb);
            float twilightBand=daylight.z*pow(max(.0,mu),4.)*exp(-altitude*7.);
            vec3 scattered=mist+sqrt(day)*(.355*rayleigh+.023*rim)+forward+twilightBand*vec3(.39,.136,.025);
            vec3 atmosphere=scattered*(1.-.36*daylight.z*(1.-illuminated));
            vec2 q=ray.xz/(.135+ray.y);
            vec2 drift=vec2(q.x*.71+.71*q.y,q.x*.71-q.y*.71);
            float broad=pattern(drift*vec2(1.7,2.4));
            float vapour=.51*broad+.29*pattern(drift*vec2(4.7,8.1)+broad)+.135*pattern(q*18.)+.065*pattern(q*35.);
            float cirrus=smoothstep(.43,.735,vapour)*(.31+.16*rim)*smoothstep(.012,.11,ray.y);
            radiance=mix(atmosphere,mix(vec3(.65,.762,.893),copper,gold),cirrus*(.1+.9*day+gold*.53));
            vec3 sunOffset=discOffset(ray,solar.xyz,optics.x);
            float solarDisk=1.-smoothstep(solar.w-aa,solar.w+aa,length(sunOffset));
            float sunImpact=length(cross(solar.xyz,solar.xyz+sunOffset))/sin(solar.w);
            float photosphere=(.4+.6*sqrt(max(0.,1.-sunImpact*sunImpact)))/.8;
            float fogLoss=1.-cirrus*.54;
            // Soft shoulder on scattered light. Leave headroom for the
            // much brighter solar disc and its narrow forward aureole.
            float core=pow(max(0.,mu),3150.);
            radiance+=solarFlux.rgb*core*.42;
            vec3 excess=max(vec3(0.),radiance-.59);
            radiance=min(radiance,vec3(.59))+.395*excess/(.395+excess);
            if(solarDisk>0.){
                radiance+=solarDisk*exposeBody(celestial.w*photosphere*loss*fogLoss,night);
            }
            if(m==57){
                float magnitude=base.g*5.1-1.5;
                float index=clamp((base.b*255.-113.)/98.,0.,1.);
                vec3 white=mix(vec3(.68,.81,1.),vec3(1.,.72,.49),index);
                float spread=.205+.225*pixelAngle/.002;
                float point=exp(-dot(uv,uv)/(spread*spread));
                float clear=night*fogLoss*(1.-moonlight*(.29+.64*exp(-sep*6.)));
                radiance+=point*white*sqrt(loss)*clear*min(1.62,1.51*exp(-.46*magnitude));
            }
            float halo=exp(-sep*138.)*.88+exp(-sep*28.)*.161+exp(-sep*7.)*.049;
            radiance+=silver*adaptedMoon.rgb*halo*lunarAltitude*fogLoss*(1.-.97*day);
            if(lunarDisk>.0){
                vec3 disc=lunarSurface(offset,pixelAngle);
                vec3 veil=mist*(.16+.72*day);
                radiance=mix(radiance,veil+exposeBody(disc*loss*fogLoss,night),lunarDisk);
            }
        }else if(base.r<.7){
            // Gravity waves and band-limited capillary detail. Reflect into
            // the two banks baked from the same shoreline and tower faces.
            vec3 eyePos=mix(vec3(0.,1.278,.13),eye,.0076);
            float distanceToWater=(eyePos.y-.82)/max(.0001,V.y);
            vec3 waterPoint=eyePos-V*min(45.,distanceToWater);
            float t=max(0.,harbor.x)*.006135923;
            vec2 wave=waterPoint.zx*vec2(19.,47.);
            float clarity=1.-smoothstep(2.3,12.,distanceToWater);
            float swell=pattern(wave*.32+.58*vec2(sin(t*83.),cos(t*61.)))-.5;
            float chop=swell+.72*clarity*(pattern(wave+vec2(cos(t*168.),sin(t*153.)))-.5);
            float a=.0026*cos(dot(waterPoint.xz,vec2(8.,-5.))-t*138.);
            float b=-.0014*sin(dot(waterPoint.xz,vec2(3.,12.))-t*160.);
            float foam=0.;
            float wake=0.;
            vec3 hullMirror=vec3(0.);
            vec2 watch=(eyePos.xz-vec2(0.,.13))/.0076;
            vec2 at=(waterPoint.xz-eyePos.xz)/.0076;
            // Only vessels on this bank can cross the reflected ray.
            // Kelvin arms trail by asin(1/3), with a narrower propeller wash.
            for(int lane=0;lane<5;lane++){
                int k=lane;
                if(lane>=3){k+=3;}
                if(at.x>0.){
                    k=lane+3;
                    if(lane>=3){k+=2;}
                }
                vec4 route=fleet[k];
                float stern=(route.y-watch.y-at.y)*sign(route.z)-.46*abs(route.z);
                float beam=route.w;
                float lateral=abs(route.x-watch.x-at.x+chop*beam*.22);
                if(k!=9 && stern>0. && stern<beam*27. && lateral<beam+stern*.41){
                    float offset=lateral-.354*stern-.36*beam;
                    float arm=exp(-abs(offset)/(.19*beam+.025*stern));
                    float churn=exp(-lateral/(.36*beam+.048*stern));
                    float decay=exp(-stern/(beam*8.));
                    wake+=arm*sin(offset*1.65+t*99.)*decay;
                    foam+=(.58*arm+.68*churn)*decay*(.67+.63*chop);
                }
                // Intersect the mirrored sightline with the vessel plane.
                // Break up the returns by surface slope, not by ship time.
                float proj=(route.x-watch.x)/at.x;
                if(proj>.86 && proj<1.92){
                    float dir=sign(route.z);
                    float height=(eyePos.y-.82)/.0076*(proj-1.)+chop*13.;
                    float along=(watch.y+at.y*proj-route.y)*dir+swell*13.;
                    float frac=along/abs(route.z);
                    if(abs(frac)>.64){continue;}
                    vec4 lamp=navigation[k];
                    float stripe=.19+.81*smoothstep(-.28,.21,swell+chop*.61);
                    float coverage=1.-smoothstep(.38,.55,abs(frac));
                    float hull=exp(-abs(height-.43*beam)/(.55*beam+2.))*coverage;
                    vec2 course=normalize(watch-route.xy)*dir;
                    // Use the same lamp heights and stations as the mesh.
                    // The stern light is only visible in its aft sector.
                    vec3 lights=vec3(0.);
                    if(k==9){
                        float fore=exp(-abs(along-lamp.w)*.22-abs(height-lamp.z)*.093);
                        float aft=exp(-abs(along-lamp.y)*.22-abs(height-lamp.x)*.106);
                        float work=exp(-abs(height-13.)*.11)*exp(-abs(fract((along+46.)/24.)-.5)*6.);
                        lights=vec3(.501,.488,.454)*(fore+aft)+vec3(.71,.486,.311)*work*coverage;
                    }else if(course.y>=-.38268343){
                        vec3 side=mix(vec3(.012,.813,.182),vec3(.988,.035,.008),step(0.,course.x));
                        float atRail=exp(-abs(along-lamp.y)*.31-abs(height-lamp.x)*.153);
                        float atMast=exp(-abs(along-lamp.w)*.29-abs(height-lamp.z)*.107);
                        lights=side*atRail*.63+vec3(.89,.914,1.)*atMast*.418;
                    }else{
                        lights=vec3(.773,.756,.686)*exp(-abs(along+.5*abs(route.z))*.32-abs(height-3.76)*.153);
                    }
                    float cabin=exp(-abs(along-lamp.y)*.11);
                    float suites=.57;
                    if(k==2 || k==5){suites=.06+.51*cabin;}
                    if(k==9){suites=.08+.53*exp(-abs(along+52.)*.087);}
                    vec3 warm=vec3(.77,.542,.276)*suites*hull;
                    float redHull=step(.5,1.-min(abs(float(k)-1.),abs(float(k)-2.)));
                    vec3 paint=mix(vec3(.048,.063,.073),vec3(.158,.068,.024),redHull);
                    hullMirror+=stripe*mix(warm+lights,paint*hull,day);
                }
            }
            float breaker=.155+.685*clarity;
            vec3 slope=normalize(vec3((-8.*a-3.*b+chop*.115+.071*wake)*breaker,1.,(5.*a-12.*b+swell*.034)*breaker));
            vec3 bounced=reflect(-V,slope);
            vec2 tangent=bounced.zy/max(.12,abs(bounced.x));
            vec2 coord=clamp(vec2(.5+.25*tangent.x,2.3828*tangent.y),vec2(.011),vec2(.989));
            vec2 reflectUv=vec2(.5*(step(0.,bounced.x)+coord.x),.75+coord.y*.25);
            vec3 bank=facadeMap(reflectUv,1.48-.58*clarity);
            // The prefiltered bank carries diffuse return, radiance and
            // inverse distance. Use a directional footprint so distant
            // windows break into vertical streaks across moving wavelets.
            float lightField=1.-smoothstep(-.126,.042,solar.y);
            float clock=fract(harbor.z/24.+.5)*24.;
            float shift=1.-smoothstep(6.,13.,clock)+smoothstep(17.,21.,clock);
            // Project the cooler office cluster in the same bank frame.
            float cluster=step(0.,V.x)*(1.-smoothstep(.059,.102,abs(tangent.x+.159)));
            float warm=clamp(.78-.69*cluster+.15*cos(130.*tangent.x),.05,.94);
            vec3 lamps=mix(vec3(.64,.809,1.),vec3(1.,.713,.382),warm);
            float sparkle=smoothstep(-.12,.28,chop+.45*swell);
            float bankMask=smoothstep(.031,.242,bank.b);
            float waterGlow=(.42+.58*shift)*(.48+1.245*sparkle)*bank.g;
            vec3 wall=lamps*lightField*waterGlow+(.23+bank.r*.53)*vec3(.69,.821,1.)*sqrt(day);
            vec3 reflected=mix(mist,wall,bankMask);
            float shoreLights=lightField*bankMask*(.065+.19*sparkle)*exp(-12.*abs(tangent.y));
            // Integrate the finite highlight about the reflected wave
            // normal, with the same incident spectra as the room.
            float wind=pattern(wave*vec2(1.08,1.83)+vec2(sin(t*195.),cos(t*173.)))-.5;
            float facets=wind*(.32+.68*clarity);
            float path=glintPath(V,solar,slope)*celestial.x;
            float moonPath=glintPath(V,luna,slope)*celestial.y;
            float glossy=waterF(dot(V,slope));
            vec3 river=mix(vec3(.019,.041,.077)+day*vec3(.013,.081,.132),reflected,.093+.56*glossy);
            vec3 glitter=solarFlux.rgb*path*2.13+silver*adaptedMoon.rgb*moonPath*1.86*night;
            // Only the grazing angle sets the horizon blend. Using sky
            // RGB as opacity erased the reflected city after sundown.
            radiance=mix(tintSky*.88,river*(.98+.44*facets+(.18+.28*clarity)*chop)+lamps*shoreLights,smoothstep(.001,.012,V.y))+glossy*glitter;
            radiance+=foam*mix(vec3(.126,.168,.21),vec3(.82,.87,.88),day)+hullMirror;
        }else if(base.r<.9){
            float lampPower=noise(vec2(floor(uv.x/35.),7.));
            vec3 lampHue=mix(vec3(.44,.65,.98),vec3(1.,.547,.205),lampPower);
            vec2 delta=vec2(35.*(fract(uv.x/35.)-.5),uv.y-3.7);
            float glow=1./(1.+.163*dot(delta,delta));
            radiance=vec3(.045,.054,.072)+day*(.17+.084*pattern(uv))+lampHue*glow*(.99+.67*lampPower)*(1.-smoothstep(-.105,.02,solar.y));
        }else{
            // One stable material per footprint. 1-6 Lower Manhattan glass,
            // 7-10 Brookfield Place, 11 West Street, 12-17 landmark towers,
            // 18-25 masonry, offices, wharves, Winter Garden and apartments.
            int style=int(base.g*255.+.5)%26;
            float seed=base.b;
            float level=uv.y;
            float glass=0.;
            float granite=0.;
            float brick=0.;
            float residential=0.;
            float tile=7.;
            if(style<=6 || style==11 || style==19 || style==24 || style==25){glass=1.;tile=5.;}
            if(style>=7 && style<=10){granite=1.;tile=4.;}
            if(style==18 || style==23){brick=1.;tile=2.;}
            if(style==5 || style==6 || style==17 || style==18 || style==23 || style==25){residential=1.;}
            if(style==15 || style==20){tile=6.;}
            if(style==16 || style==22){tile=1.;}
            if(style==12 || style==13 || style==14 || style==21){tile=3.;}
            // The high part of the profile records the building's floor
            // pitch in 20 cm units. The finish selects its bay spacing.
            float floors=2.8+.2*floor((base.g*255.+.5)/26.);
            float finishKey=round(base.r*255.)-240.;
            float moduleWidth=fract(finishKey*.382+seed*.38);
            vec2 scaleUV=vec2((2.34-.72*glass+.39*brick)*(.83+.37*moduleWidth),floors);
            vec2 phase=uv/scaleUV;
            vec2 foot=clamp(vec2(widthUV,pitch)/scaleUV,vec2(.012),vec2(1.));
            vec2 aperture=vec2(.324+.065*moduleWidth,.248+.079*seed)+glass*vec2(.107,.106)+granite*vec2(.082,.025)-brick*vec2(.069,.04);
            vec2 mask=mix(1.-smoothstep(aperture-foot*.5,aperture+foot*.5,abs(fract(phase)-.5)),2.*aperture,foot*foot);
            float panes=mask.x*mask.y;
            float span=mix(45.,mix(21.,29.,glass),max(brick,glass));
            vec2 st=fract(uv*vec2(1.,-1.)/span+vec2(seed,0.));
            float lod=clamp(log2(max(1.,widthUV*107./span)),0.,2.);
            float pad=(.5*exp2(lod)+.4)/128.;
            vec2 at=(vec2(tile,0.)+pad+(1.-2.*pad)*st)/vec2(8.,4.);
            vec3 paint=facadeMap(at,lod);
            vec3 suiteMap=facadeMap(at+vec2(0.,.25),lod);
            float matte=facadeMap(at+vec2(0.,.50),lod).r;
            float clearance=solar.y-ledFlux.x;
            float sunlight=smoothstep(-.038,.052,clearance);
            float skyAccess=1.-.65*ledFlux.y;
            float cap=ledFlux.z-level;
            float face=max(0.,dot(N,solar.xyz))*sunlight;
            float heightFade=smoothstep(5.,245.,level);
            vec3 mirrorRay=reflect(-V,N);
            float glint=pow(max(0.,dot(mirrorRay,solar.xyz)),mix(196.,32.,matte))*sunlit*sunlight;
            vec2 az=mirrorRay.zy/max(.12,abs(mirrorRay.x));
            vec2 envUV=clamp(vec2(.5+.25*az.x,2.3828*az.y),vec2(.011),vec2(.989));
            vec3 farBank=facadeMap(vec2(.5*(step(0.,mirrorRay.x)+envUV.x),.75+envUV.y*.25),1.+matte);
            float occlusion=smoothstep(.024,.24,farBank.b)*(1.-smoothstep(.05,.42,az.y));
            float skyFacing=smoothstep(-.96,.9,mirrorRay.z+.35*mirrorRay.y);
            vec3 cool=mix(vec3(.206,.339,.447),tintSky,.18+.64*skyFacing);
            vec3 paneSky=mix(vec3(.027,.055,.098),cool,sqrt(day));
            vec3 skyline=mix(vec3(.11,.082,.066)*farBank.g,vec3(.53,.63,.715)*(.24+.81*farBank.r),sqrt(day));
            vec3 reflection=mix(paneSky,skyline,occlusion*.74)*(.74+.31*heightFade+.22*face)+glint*copper;
            vec3 limestone=mix(vec3(.51,.488,.449),vec3(.84,.755,.614),seed);
            vec3 fired=mix(vec3(.395,.194,.125),vec3(.787,.479,.316),seed);
            vec3 masonry=mix(mix(limestone,vec3(.751,.646,.491),granite),fired,brick);
            vec3 sunTint=mix(vec3(1.,.97,.903),copper,gold);
            vec3 solid=masonry*(.067+sqrt(day)*(.349+.147*abs(N.x)+.084*heightFade)+sunTint*face*sunlit*.713);
            vec3 lintel=mix(solid,reflection,.27*glass);
            vec3 glazing=reflection*(.48+.48*glass+.3*granite);
            // Recessed punched openings, vertical piers, and the metallic
            // or stone spandrels between rows of windows have different
            // responses at grazing incidence.
            float recessed=(1.-glass)*(.59+.25*brick-.23*granite);
            float panel=noise(vec2(floor(uv.x/4.3),seed*89.));
            float shade=.43+.43*abs(N.x)+.16*heightFade+.24*face;
            float facet=.58+.43*skyFacing+.18*seed;
            float shadow=mix(shade,facet,glass)*skyAccess;
            vec3 metal=vec3(.79,.806,.815)*(.32+.52*face)*sqrt(day);
            vec3 pier=mix(lintel,metal,.18+.58*glass);
            float band=smoothstep(.41,.49,abs(fract(phase.y)-.5))*(1.-foot.y);
            vec3 skin=glazing*(1.-.68*recessed);
            vec3 wall=mix(pier,skin,panes);
            wall*=shadow*(.661+.52*paint.g+.171*panel)*(1.-.25*band);
            // Reflect the opposite bank at the foot of each curtain wall.
            float revealSky=smoothstep(.04,.93,level/max(1.,ledFlux.z));
            float reflectedHorizon=mix(.48,1.12,revealSky);
            wall*=mix(1.,reflectedHorizon,glass*(1.-granite));
            wall+=sqrt(day)*skyAccess*vec3(.052,.066,.081)*(1.-heightFade);
            wall+=glass*sqrt(day)*(.31+.69*revealSky)*vec3(.042,.072,.105);
            // Stable runs of luminaires along shared floors. Integrate
            // unresolved suites so a pan does not sparkle at the horizon.
            float row=floor(phase.y);
            float floorKey=noise(vec2(row,17.+seed*127.));
            float suite=noise(vec2(floor(uv.x/(15.-8.*residential))+seed*128.,row));
            float clock=fract(harbor.z/24.+.5)*24.;
            float bay=noise(vec2(floor(uv.x/3.4),row)+seed*56.);
            // Some continuous services remain staffed overnight. Smooth
            // the transition at the edges of each bank of office windows.
            float service=smoothstep(.846,.94,suite)*(.79-.37*residential);
            float stop=mix(6.3+5.4*floorKey+1.42*suite,8.4+5.1*suite,residential);
            float wakeUp=mix(17.7+2.7*floorKey,17.+3.1*suite,residential);
            float occupied=1.-smoothstep(stop,stop+.45,clock)+smoothstep(wakeUp,wakeUp+.45,clock);
            float on=mix(.072+.16*suite,.878,max(occupied,service));
            float detail=1.-smoothstep(1.3,6.9,pitch);
            float occupiedBay=smoothstep(.318,.792,.59*bay+.41*suite);
            float blinds=mix(.34+.19*suite,.021+.145*floorKey+.123*suite+.22*suiteMap.g+.75*occupiedBay,detail);
            vec3 bulb=mix(vec3(1.,.797,.534),vec3(.762,.883,1.),.22+.78*seed);
            vec3 lamps=mix(bulb,vec3(1.,.706,.385),residential);
            float visible=(.056+panes)*(.79+glass*.07+granite*.21+.39*brick+.27*seed);
            float corridor=1.-smoothstep(4.,24.,level);
            float dusk=1.-smoothstep(-.126,.042,solar.y);
            float room=(.58+.56*abs(N.x))*(.75+.34*seed);
            // Cluster adjacent suites by tenancy. Recessed glass catches
            // less light at the head of each opening than at its sill.
            float reach=(1.-foot.y)*detail;
            float recess=smoothstep(.54,.93,fract(phase.y))*reach;
            float tenant=noise(vec2(floor(row/3.),seed*91.));
            float watts=dusk*on*blinds*visible*room*(.72+.78*tenant);
            float mullion=1.-smoothstep(.04,.22+foot.x*.5,abs(fract(phase.x*.25)-.5)*4.);
            vec3 glassTone=mix(vec3(.74,.903,1.08),vec3(.956,1.018,.912),moduleWidth);
            wall*=mix(vec3(1.),glassTone,glass);
            wall*=1.-.43*recessed*recess*panes-.26*mullion*(1.-foot.x);
            if(style==17){wall*=1.+.19*sin(.69*uv.x+sin(.071*level)*2.);}
            if(style==2 || style==4 || style==15){
                float truss=1.-smoothstep(.12,.52+.4*widthUV,abs(fract(uv.x/9.)-.5)*9.);
                wall+=truss*vec3(.162,.154,.147)*(.19+.81*day);
            }
            // Skylight in groups of recessed windows. The warm material
            // between windows and the sky in their panes change separately.
            float reveal=step(.5,brick+residential+.56*(1.-glass-granite));
            float bayGlass=detail*(.34+.66*bay)*panes*reveal;
            wall+=sqrt(day)*(.64*cool-wall)*bayGlass;
            wall*=1.+detail*(.365*bay+.19*floorKey-.28)*(1.-.63*glass);
            wall+=mix(lamps,vec3(1.,.81,.56),.55*suite)*watts;
            wall+=vec3(1.,.696,.374)*dusk*corridor*(.07+.49*bay*panes);
            // Ribbon windows and architectural lighting are attached to
            // the roof or setbacks. They do not blink with the aviation lamps.
            float attic=1.-smoothstep(1.3,3.8,abs(cap-1.7));
            float fascia=1.-smoothstep(2.,9.,abs(cap-5.));
            if(style>=18 && style!=24){
                vec3 trim=mix(vec3(1.,.718,.404),vec3(.797,.91,1.),glass);
                wall=mix(wall,solid*(.56+.44*face),.66*attic);
                wall+=trim*dusk*fascia*(.032+.15*smoothstep(.54,.94,seed));
            }
            // The financial centre uses warm stone piers, lit eaves and
            // deep bronze glazing. West Street faces the river in silver.
            if(style>=7 && style<=10){
                float seaLight=smoothstep(-.83,.92,N.x-.65*N.z);
                wall*=mix(vec3(.73,.72,.701),vec3(1.31,1.22,1.05),seaLight);
                wall+=dusk*vec3(.93,.781,.562)*(.228*panes+.62*attic);
            }
            if(style==11){
                wall+=vec3(1.,.808,.494)*sunlit*sunlight*(.1+.53*glint);
                wall+=dusk*vec3(1.,.892,.712)*(.149+.261*panes+.44*attic);
            }
            // The octagonal tower's podium, mechanical floors, parapet,
            // communications ring and spire have independent finishes.
            if(style==1){
                float diagonal=smoothstep(.01,.036,N.y);
                wall*=mix(vec3(.94,1.01,1.06),vec3(.439,.555,.67),diagonal);
                float belt=min(abs(level-195.),abs(level-391.));
                float liner=1.-smoothstep(5.,7.5,belt);
                float deck=1.-smoothstep(3.,5.,abs(level-416.));
                wall=mix(wall,vec3(.036,.069,.11)+day*reflection*.54,liner*.93);
                wall+=vec3(.84,.94,1.)*dusk*(.068+.81*deck+.47*smoothstep(422.,428.,level));
                if(level<57.){wall=vec3(.505,.645,.738)*(.39+.5*day);}
                if(level>=429.25){
                    float mast=step(442.,level);
                    float rimLight=smoothstep(.58,.98,cos(level*1.62));
                    vec3 steel=mix(vec3(.085,.118,.153),vec3(.365,.41,.476),day);
                    wall=steel+dusk*(vec3(.237,.508,1.)*(mast*1.23+rimLight*.55));
                }
            }
            // Copper roofs and stone crowns are opaque even at night.
            if((style==7 && level>163.) || (style==8 && level>180.5) || (style==9 && level>205.) || (style==10 && level>143.) || (style==12 && level>247.5)){
                wall=vec3(.216,.389,.332)*(.168+.56*sqrt(day)+.52*face*sunlit+.21*N.y);
                if(style==12){wall+=vec3(.144,.326,.245)*dusk*(.68+.39*abs(N.x));}
            }
            if(style==13 && level>226.){
                float lantern=1.-smoothstep(2.7,5.5,abs(level-256.));
                wall=mix(vec3(.91,.762,.568),vec3(.704,.764,.836),step(262.,level))*(.17+.49*day+.36*face*sunlit+.24*dusk+.75*dusk*lantern);
            }
            if((style==2 && level>319.) || (style==3 && level>294.) || (style==4 && level>221.) || (style==11 && level>215. && level<220.)){
                wall+=dusk*vec3(.62,.746,.873);
            }
            // Fade the glass into the surrounding air without filling
            // shadowed alleys with the full horizon colour.
            float fog=1.-exp(-length(p-eye)*(.003+.0016*day));
            radiance=mix(mix(wall,solid*.74,step(.995,N.y)),tintSky,fog);
        }
        // Scattered light above the two banks fades with elevation.
        // Limit the path by the depth of the first visible surface.
        if(night>.001 && V.y<.04){
            float urban=.36+.64*step(0.,V.x);
            float distanceFog=smoothstep(4.,35.,length(p-eye));
            float skyGlow=exp(-11.*abs(V.y+.012))*distanceFog*urban;
            radiance+=vec3(.109,.073,.055)*night*skyGlow;
        }
        // Tribute in Light, Battery Parking Garage roof (40.707310,
        // -74.014347). Use the Lower Manhattan sightline and scale, then
        // clip each column against the depth of the actual visible face.
        if(harbor.y>0. && V.x>.05){
            vec3 eyePos=mix(vec3(0.,1.278,.13),eye,.0076);
            for(int k=0;k<2;k++){
                vec2 delta=vec2(-17.51996,-5.08428)+(2.*float(k)-1.)*vec2(-.06156,.11876)-eyePos.xz;
                float along=dot(delta,-V.xz)/max(.00001,dot(V.xz,V.xz));
                float across=length(delta+V.xz*along);
                float height=eyePos.y-V.y*along-1.015;
                if(height>0. && along<length(p-eye)){
                    float radius=.0556+.009*height;
                    float core=1.-smoothstep(.48,1.32,across/radius);
                    float scatter=.21*exp(-.57*across/radius);
                    radiance+=vec3(.446,.57,.74)*(.85*core+scatter)*harbor.y*exp(-height*.148);
                }
            }
        }
        float fresnel=.043+.93*pow(1.-min(1.,abs(V.x)),5.);
        vec3 roomMirror=vec3(.014,.019,.029);
        if(finishId==10){
            // Trace back to the real side window, then intersect the
            // reflected interior ray with the ceiling and the opposite wall.
            float paneX=1.755*sign(-V.x);
            vec3 paneHit=eye.xyz-V*((paneX-eye.x)/(-V.x+.000001));
            vec3 backRay=vec3(V.x,-V.y,-V.z);
            float run=(2.035-paneHit.y)/max(.001,backRay.y);
            vec3 topHit=paneHit+run*backRay;
            float edgeDist=min(abs(abs(topHit.x)-1.713),abs(topHit.z-1.243));
            float edgeMask=step(.001,backRay.y)*step(abs(topHit.x),1.735)*step(abs(topHit.z+.19),1.45);
            float band=edgeMask*exp(-edgeDist*72.);
            float glow=.021+.046*lamp.w+.029*day;
            roomMirror=vec3(.78,.85,1.)*glow+band*(.22*lamp.w*lamp.rgb+.14*amplitude*diffuser(0.,.5+.28*topHit.x));
        }
        color=vec4(radiance*(1.-.64*fresnel)+roomMirror*fresnel,1.);return;
    }
    if(m==52){
        int materialId=int(base.b*255.+.5);
        if(finishId==10 && materialId>=151 && materialId<=170){
            vec3 table=stillTable(p,V,N,uv,materialId,skylight,windowSun,pixelWidth);
            color=vec4(sqrt(max(vec3(0.),table)/(1.+table*.73)),1.);return;
        }

        vec2 roomUV=uv;
        vec3 photo=textureLod(interiorMap,roomUV,0.).rgb;
        float seam=min(roomUV.x,1.-roomUV.x);
        if(seam<.022 && uv.x>=0. && uv.x<=1.){photo=mix(photo,textureLod(interiorMap,vec2(1.-roomUV.x,roomUV.y),0.).rgb,.5*(1.-smoothstep(0.,.022,seam)));}
        vec3 ray=p-(finishId==9?vec3(0.,1.54,.48):(finishId==10?vec3(0.,1.278,.13):vec3(0.,1.211,.714)));
        vec3 viewRay=p-observer;
        float contact=1.;
        if(abs(p.y-.722)<.002 && feet.x>0.){
            vec2 floorHit=p.xz-vec2(0.,cabinetZ());
            float c=cos(spin);float s=sin(spin);
            vec2 pos=abs(mat2(vec2(c,s),vec2(-s,c))*floorHit-vec2(0.,feet.y));
            vec2 toe=max(vec2(abs(pos.x-feet.x)-feet.z,pos.y-feet.w),vec2(0.));
            vec2 hull=max(pos-vec2(feet.x+feet.z,feet.w),vec2(0.));
            contact=(1.-.68*blob(hull*12.))*(1.-.92*blob(toe*74.));
        }
        bool yarn=abs(base.b-.235)<.002;
        bool cane=abs(base.b-.196)<.002;
        if(yarn||cane){
            vec2 q=fract(uv);
            float footprintUV=clamp(widthUV*.28,.001,.065);
            vec3 fibre=vec3(0.);
            for(int j=0;j<4;j++){
                vec2 d=vec2(float(j%2)-.5,float(j/2)-.5)*2.*footprintUV;
                fibre+=(yarn?vec3(swatch(q+d,vec2(0.))):textureLod(printTex,vec2(.001)+fract(q+d)*.998,0.).rgb)*.25;
            }
            // The bake is six courses high. Align dye changes to chain
            // spaces, with one row of interlocking scallops at each change.
            float fine=1.-smoothstep(.026,.173,widthUV);
            if(yarn){
                float row=uv.y*6.+.081*cos(uv.x*25.13274);
                float band=fract((row+.14)/12.);
                float feather=clamp(widthUV*.27,.005,.06);
                float cream=1.-smoothstep(.125-feather,.125+feather,abs(band-.29167));
                float rust=1.-smoothstep(.125-feather,.125+feather,abs(band-.54167));
                float tan=1.-smoothstep(.125-feather,.125+feather,abs(band-.79167));
                vec3 dye=mix(mix(mix(vec3(.289,.148,.061),vec3(.684,.293,.096),rust),vec3(.634,.416,.207),tan),vec3(.899,.756,.548),cream);
                float crease=abs(fract(row)-.5);
                float loft=1.-.093*fine*smoothstep(.26,.498,crease);
                photo=dye*loft*(1.+fine*(fibre.r-.54)*1.17);
            }else{
                vec2 panel=clamp(uv/vec2(8.,7.5),vec2(0.),vec2(1.));
                vec2 border=min(panel,1.-panel);
                float inset=smoothstep(0.,.081,min(border.x,border.y));
                photo=vec3(.456,.283,.121)*(.53+.47*inset)*(1.+fine*(fibre.r-.41)*1.11);
            }
        }
        // Feather the wallpaper repairs behind the two freestanding lamps.
        if(abs(base.b-.671)<.002){
            vec2 low=mix(vec2(289.,93.),vec2(219.,114.),step(6.5,float(finishId)));
            vec2 span=mix(vec2(23.,40.),vec2(46.,48.),step(6.5,float(finishId)));
            vec2 local=(uv*vec2(630.,315.)-low)/span;
            vec2 border=min(local,1.-local);
            vec2 start=mix(vec2(229.,88.),vec2(218.,65.),step(6.5,float(finishId)));
            vec2 extent=mix(vec2(24.,43.),vec2(48.,49.),step(6.5,float(finishId)));
            vec3 behind=samplePlate((start+local*extent)/vec2(630.,315.));
            photo=mix(behind,photo,smoothstep(.018,.19,min(border.x,border.y)));
        }
        // Reconstruct the backing behind free-standing furniture from the
        // neighbouring wall finish. Avoid a second lamp or palm at a distance.
        if(finishId==6 && abs(p.z+2.68)<.001 && p.x< -1.18){
            vec2 paper=abs(fract(p.xy*vec2(.76,.67))*2.-1.);
            vec3 pattern=samplePlate((vec2(307.,114.)+paper*vec2(22.,24.))/vec2(630.,315.));
            float fade=(1.-smoothstep(2.21,2.55,p.y))*(1.-smoothstep(-1.44,-1.18,p.x));
            photo=mix(photo,pattern*(.54+.39*smoothstep(0.,2.,p.y)),fade);
        }
        if(finishId==7 && abs(p.x-3.05)<.001 && uv.x<.873){
            vec2 wallChart=uv*vec2(630.,315.);
            float u=466.+abs(fract((wallChart.x-480.)/38.)*2.-1.)*17.;
            vec3 glazing=samplePlate(vec2(u,clamp(wallChart.y,84.,177.))/vec2(630.,315.));
            vec3 cladding=samplePlate(vec2(u,183.+.35*clamp(wallChart.y-176.,0.,36.))/vec2(630.,315.));
            float band=smoothstep(83.,90.,wallChart.y)*(1.-smoothstep(166.,171.,wallChart.y));
            photo=mix(photo,mix(cladding,glazing,band),1.-smoothstep(538.,550.,wallChart.x));
        }
        bool weave=abs(base.b-.412)<.004;
        bool rug=abs(base.b-.224)<.004;
        // A square patch is sampled in metres on the horizontal plane.
        // Mirror the repeat and rotate the second layer to conceal joins.
        if(rug){
            vec2 q=abs(fract(p.xz*1.18)*2.-1.);
            vec2 diag=vec2(p.x+p.z,p.x-p.z);
            vec2 r=abs(fract(diag*.694+.21)*2.-1.);
            vec4 chart=vec4(227.,245.,248.,266.);
            if(finishId==6){chart=vec4(292.,254.,309.,271.);}
            if(finishId==7){chart=vec4(228.,252.,246.,270.);}
            if(finishId==8){chart=vec4(179.,230.,198.,249.);}
            if(finishId==9){chart=vec4(303.,254.,321.,272.);}
            if(finishId==10){chart=vec4(185.,219.,205.,239.);}
            vec2 scale=vec2(630.,315.);
            vec3 coarse=textureLod(interiorMap,mix(chart.xy,chart.zw,q)/scale,0.).rgb;
            vec3 fine=textureLod(interiorMap,mix(chart.xy,chart.zw,r)/scale,0.).rgb;
            float pile=noise(floor(p.xz*259.));
            photo=(coarse*.55+fine*.45)*(1.+.33*(pile-.5)*(1.-smoothstep(.003,.01,pixelWidth)));

        }
        if(abs(base.b-.494)<.002){
            // The original den has slubbed, cinnamon and ochre checked
            // canvas. Keep yarn pitch independent from the check repeat.
            float ink=1.-smoothstep(.008,.033,widthUV);
            vec2 sett=uv*vec2(9.2,12.4);
            float warp=noise(floor(vec2(sett.x*4.,uv.y*2.)));
            float weft=noise(floor(vec2(uv.x*2.,sett.y*4.)));
            vec2 bands=abs(fract(sett+.014*vec2(weft,warp))-.5);
            float aa=clamp(5.*widthUV,.012,.24);
            vec2 stripe=1.-smoothstep(vec2(.122-aa),vec2(.122+aa),bands);
            vec2 flax=1.-smoothstep(vec2(.013),vec2(.039+aa),abs(bands-.217));
            float weaveMask=.54*stripe.x+.46*stripe.y;
            vec3 ground=mix(vec3(.512,.316,.161),vec3(.26,.128,.07),ink*weaveMask);
            vec3 canvas=ground*(.79+.21*(warp+weft))+.077*ink*(flax.x+flax.y);
            float damask=cos(61.*uv.x+1.7*sin(31.*uv.y))*cos(31.*uv.y);
            vec3 satin=vec3(.313,.182,.096)*(1.+.13*ink*damask);
            float nap=pow(1.-clamp(abs(dot(N,V)),0.,1.),2.);
            vec3 velvet=vec3(.343,.046,.052)+vec3(.163,.063,.053)*nap;
            float grainFade=1.-smoothstep(.0007,.0025,widthUV);
            float weaveY=cos(uv.y*3141.59);
            float weaveX=cos(uv.x*3696.);
            float slub=noise(floor(uv*vec2(294.,48.)))-.5;
            float yarn=1.+grainFade*(.055*weaveX+.073*weaveY+.074*slub)+.067*nap;
            float fall=.47+.53*max(0.,dot(N,normalize(vec3(-.35,.18,.92))));
            vec3 drape=mix(mix(canvas,satin,1.-step(.5,abs(float(finishId)-6.))),velvet,step(8.5,float(finishId)));
            float valley=clamp((p.z+2.601)*8.+.53,.07,1.);
            float pleat=mix(1.,.63+.41*valley,1.-step(.5,abs(float(finishId)-5.)));
            photo=drape*yarn*fall*pleat;
            if(finishId==5){
                vec3 bark=denRepeat(vec2(258.,258.),vec2(115.,107.),vec2(uv.x*.474,p.y*1.046));
                photo=mix(photo,bark*yarn*vec3(1.24,1.321,1.376)*(.77+.23*fall),.61);
            }
        }
        if(weave || rug){
            float fibre=noise(floor((p.xz+p.y*vec2(.47,1.))*660.));
            photo*=1.+.23*(fibre-.5)*(1.-smoothstep(.0006,.003,pixelWidth));
            if(weave){
                float edge=1.-abs(dot(N,V));
                float thread=cos(1560.*(p.x+p.z)+p.y*74.)*(1.-smoothstep(.001,.004,pixelWidth));
                vec3 cloth=finishId==10?mix(photo,vec3(.131,.143,.188),.41):photo;
                photo=cloth*(.73+.27*max(N.y,0.)+.057*thread)+.069*edge*edge;
            }
            if(rug && finishId==10){
                vec2 foot=vec2(abs(p.x),p.z)-vec2(1.246,-1.497);
                float shadow=blob(foot*vec2(5.,5.));
                float table=blob((p.xz-vec2(0.,-.776))*vec2(2.,4.));
                // Heathered wool with a pressed nap at the table plinth.
                vec2 woolUV=p.xz*vec2(11.,8.);
                float mottling=.14*pattern(woolUV)+.096*pattern(woolUV*3.8);
                float fleck=.17*(pattern(woolUV*15.)-.5)+.26*(noise(floor(woolUV*36.))-.5)*(1.-smoothstep(.002,.007,pixelWidth));
                vec3 clothTone=mix(vec3(.312,.283,.271),vec3(.538,.471,.402),mottling*3.2+.22);
                float radius0=length((p.xz-vec2(0.,-.776))/vec2(.553,.268));
                float skirt=.32+.68*smoothstep(.77,1.22,radius0);
                photo=clothTone*(.92+fleck)*skirt*(1.-.61*shadow-.19*table);
            }
        }
        vec4 paths=transport*transport;
        vec4 indirect=paths/max(vec4(.02),1.-paths);
        float brightness=clamp(.59+1.06*paths.x,.55,1.27);
        vec2 lens=ray.xy*vec2(1.,-12./7.)/max(.001,-ray.z*2.6);
        float weight=(1.-smoothstep(.44,.5,max(abs(lens.x),abs(lens.y))))*
            step(.001,-ray.z);
        if(weight>0. && finishId!=5){
            vec2 tile=vec2(float((finishId-5)%2),float((finishId-5)/2));
            vec3 field=textureLod(lightmap,(tile+clamp(.5+lens,.002,.998))/vec2(2.,3.),0.).rgb;
            vec3 flux=field*field;
            brightness=mix(brightness,.22+1.8*field.r,weight*.48);
            indirect.y=mix(indirect.y,flux.g*1.8,weight*.56);
        }
        // Reconstruct the rear finishes at architectural scale. The old
        // room charts included a second photograph of each pendant light.
        float rearCode=base.b*255.;
        if(abs(rearCode-191.)<.25 || abs(rearCode-192.)<.25 ||
           (finishId==5 && p.x>3.049 && p.z>1.4 && rearCode<.1)){
            vec2 lumber=p.xy+p.z*vec2(.34,.7);
            float board=floor(lumber.x*4.1);
            float streak=noise(vec2(board,2.));
            float whorl=.015*sin(lumber.y*3.+streak*21.)+.002*sin(lumber.y*13.);
            float rings=sin(281.*(lumber.x+whorl)+sin(lumber.x*111.));
            float seam=min(fract(lumber.x*4.1),1.-fract(lumber.x*4.1));
            float ridge=.68+.32*smoothstep(.002,.022,seam);
            float grainTint=noise(floor(lumber*vec2(557.,59.)))-.5;
            float timberTone=(.77+.29*streak+.066*rings+.19*grainTint);
            vec3 walnut=vec3(.441,.241,.116)*timberTone;
            float edgeFade=finishId==5 && p.x>3.049?smoothstep(1.4,1.68,p.z)*.78+.22:1.;
            photo=walnut*ridge*edgeFade*(.73+.27*smoothstep(.13,.72,p.y));
            if(finishId==6 && rearCode<191.5){
                vec2 motif=abs(fract(p.xy*vec2(.76,.67))*2.-1.);
                photo=textureLod(interiorMap,(vec2(307.,114.)+motif*vec2(22.,24.))/vec2(630.,315.),0.).rgb;
            }
            if(finishId==7 && rearCode<191.5){photo=vec3(.412,.312,.248)*(.89+.17*grainTint+.13*streak);}
            if(finishId==8 || finishId==9){
                float inset=1.-step(191.5,rearCode);
                vec3 trim=mix(vec3(.286,.192,.111),vec3(.475,.237,.109),step(8.5,float(finishId)));
                vec3 cloth=mix(vec3(.118,.123,.14),vec3(.272,.107,.081),step(8.5,float(finishId)));
                photo=mix(trim,cloth,inset)*timberTone;
            }
        }
        if(finishId==5 && p.y>3.199 && rearCode<.5){
            float stipple=noise(floor(p.xz*287.))-.5;
            photo=vec3(.447,.326,.223)*(.95+.16*stipple);
        }
        if(abs(rearCode-193.)<.25){
            float seed=floor(uv.x*.5);
            float tone=noise(vec2(seed,12.));
            float size=.16+.22*noise(vec2(seed,17.));
            vec3 leather=mix(vec3(.154,.132,.093),vec3(.441,.213,.097),tone);
            vec3 cloth=mix(leather,vec3(.26,.274,.167),step(.73,tone));
            float head=abs(uv.y-size);
            float ruling=1.-smoothstep(.003,.008+pixelWidth,abs(head-.079));
            float foil=(1.-smoothstep(.031,.055,head))*noise(floor(vec2(uv.x*7.,uv.y*65.)));
            float spine=pow(max(0.,finishId==5?-N.x:-N.z),3.);
            photo=mix(cloth,vec3(.746,.558,.312),.83*max(ruling,foil))*(.41+.59*spine);
        }
        // Solid panelling behind the den's floor lamp and fern. The
        // original artwork contains the same lamp at a different depth.
        if(finishId==5 && p.x< -3.799 && p.z> -1.82 && p.z<.31 && rearCode<.5){
            float stave=p.z*4.8;
            float ridge=smoothstep(.0,.022,abs(fract(stave)-.5));
            float fibres=.97+.073*sin(stave*56.+1.9*sin(3.*p.y))+.14*noise(floor(p.zy*vec2(398.,57.)));
            photo=vec3(.36,.186,.089)*fibres*(.52+.48*ridge);
        }
        // Dedicated speaker materials. No colour or reflections are copied
        // from the photographed baffle. All source vectors are world-space.
        int finish=int(base.b*255.+.5);
        if(finishId==10 && (finish==105 || finish==223)){
            // Nap changes direction in the folds and catches window light.
            float accent=step(222.5,float(finish));
            vec3 shade=mix(vec3(.144,.161,.202),vec3(.301,.16,.212),accent);
            vec2 velvet=vec2(p.x+.66*p.z,p.y+.54*p.z-.21*p.x);
            float nap=pattern(velvet*66.)-.5;
            float tow=pattern(velvet*vec2(181.,33.))-.5;
            float detail=1.-smoothstep(.0009,.005,pixelWidth);
            float fuzz=(noise(floor(velvet*725.))-.5)*detail;
            float grazing=pow(1.-clamp(abs(dot(N,V)),0.,1.),2.5);
            float direction=.92+.09*N.y+.16*nap+.135*tow+.24*fuzz;
            float join=min(abs(abs(p.x)-.425),abs(abs(p.x)-1.275));
            float seam=1.-.39*exp(-join*84.)*smoothstep(.36,.53,p.z);
            photo=shade*direction*seam+vec3(.091,.105,.134)*grazing;
        }
        // Metre-scale finishes for the architectural shell. Neither the
        // sample coordinates nor the irradiance depend on camera position.
        float spillMask=0.;
        if(!hasPicture && composite && led && finishId==10 && viewRay.z<0. && abs(spin)<.14){
            vec2 size=vec2(panelBox.w,-panelBox.w*aperture.x/aperture.y);
            vec3 center=panelBox.xyz+vec3(0.,.722,cabinetZ());
            vec3 pos=eye+viewRay*((center.z-eye.z)/viewRay.z);
            vec2 border=abs((pos.xy-center.xy)/size)-.5;
            float outer=1.-smoothstep(.56,.627,max(border.y,border.x*.91));
            spillMask=outer*smoothstep(.001,.021,max(border.x,border.y))*sqrt(amplitude);
        }
        vec4 bounce=vec4(0.);
        if(led && stripBox.z>0. && !auditorium && phosphor[1].w==0. &&
            (hasPicture || spillMask>0.) && (finish==0 || (finish>=195 && finish<=200) || finish>=220)) {
            bounce=wallBounce(p,N,cs,sn,hasPicture,edgeLight);
        }
        // Screen exposure is independent of room lighting and the
        // perimeter diffusers. Account for the active picture area.
        float panelArea=panelBox.w*panelBox.w*aperture.x/max(.001,-aperture.y);
        float refArea=1.1097;
        if(finishId==10){refArea=1.5698;}
        vec3 pictureLight=screenFlux.rgb*amplitude*min(1.3,panelArea/refArea)
                         *(10.8-5.53*screenFlux.a);
        bool crt=phosphor[1].w>0.;
        vec3 tubeLight=vec3(0.);
        vec3 tubeSpec=vec3(0.);
        vec3 highlight=vec3(0.);
        // Integrate the visible phosphor area in cabinet space. Each patch
        // emits into its outward hemisphere. Cosines at both ends and the
        // projected solid angle stop the face shining through its own case.
        float transmitted=0.;
        if (crt && led && (hasPicture || composite)) {
            vec3 offset=p-vec3(0.,.722,cabinetZ());
            vec3 pos=vec3(cs*offset.x-sn*offset.z,offset.y,sn*offset.x+cs*offset.z);
            vec3 recv=vec3(cs*N.x-sn*N.z,N.y,sn*N.x+cs*N.z);
            // Finite-area GGX highlights on the tube's receivers. Rough
            // cloth remains diffuse, polished metal reflects tinted light.
            bool metal=finish==216;
            bool polished=finish==255 || finish==217;
            float roughness=metal?.34:(polished?.28:.69);
            vec3 f0=metal?vec3(.68,.40,.16):vec3(.04);
            vec3 viewDir=vec3(cs*V.x-sn*V.z,V.y,sn*V.x+cs*V.z);
            vec3 lights[6]=vec3[6](cell0,cell1,cell2,cell3,cell4,cell5);
            vec3 incident=vec3(0.);
            vec3 bounced=vec3(0.);
            float visible=0.;
            for(int j=0;j<6;j++){
                vec3 toLight=phosphor[j*2].xyz-pos;
                vec4 face=phosphor[j*2+1];
                float r2=max(.00001,dot(toLight,toLight));
                vec3 dir=toLight*inversesqrt(r2);
                float omega=face.w/(3.14159*r2+face.w);
                float emissionCos=max(0.,-dot(face.xyz,dir));
                float through=glassThrough(emissionCos);
                float fall=omega*max(0.,dot(recv,dir))*emissionCos*through;
                vec3 halfRay=viewDir+dir;
                vec3 halfDir=halfRay*inversesqrt(max(.00001,dot(halfRay,halfRay)));
                float nh=clamp(dot(recv,halfDir),0.,1.);
                float vh=clamp(dot(viewDir,halfDir),0.,1.);
                float nv=max(.001,dot(recv,viewDir));
                float nl=max(.001,dot(recv,dir));
                float alpha=roughness*roughness;
                float a2=min(1.,alpha*alpha+omega);
                float denom=1.-nh*nh*(1.-a2);
                float vis=.5/max(.001,nl*sqrt(nv*nv*(1.-a2)+a2)+nv*sqrt(nl*nl*(1.-a2)+a2));
                vec3 fresnel=f0+(1.-f0)*pow(1.-vh,5.);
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
            float fixedView=1.-smoothstep(.0,.64,abs(spin));
            float den=1.-step(.5,abs(float(finishId)-5.));
            float shadow=mix(1.,min(1.,indirect.z),den*fixedView);
            float returnLight=mix(.83*min(1.,indirect.z)+.16*min(1.,indirect.w),
                15.6*min(.124,indirect.w),den);
            vec3 side=mix((cell0+cell3)*.5,(cell2+cell5)*.5,smoothstep(-1.4,1.4,pos.x));
            vec3 mean=mix((cell1+cell4)*.5,side,.66);
            vec3 vent=vec3(pos.x,pos.y-panelBox.y,pos.z+.31);
            float leak=smoothstep(.34,.58,-pos.z)*max(0.,recv.z)/(.45+dot(vent,vent));
            if (hasPicture) {
                // The reference cabinet has its own traced return. As it
                // turns, crossfade to the rotating patches for the near field.
                vec3 transfer=mix(screenFlux.rgb*(1.-screenFlux.a)*9.2,screenFlux.rgb*75.,den);
                vec3 bounceLight=mix(bounced*1.14,transfer,.57+.43*fixedView);
                float gain=amplitude*mix(21.,54.,den);
                tubeLight=gain*shadow*incident+amplitude*(bounceLight+mean*.19*leak);
                tubeSpec=gain*shadow*highlight;
            }else{
                // Only the browser sees these pixels. Weight its filtered
                // edge colours by the same receiving surfaces and distance.
                vec2 extents=vec2(panelBox.w,-panelBox.w*aperture.x/aperture.y);
                vec2 border=abs((pos.xy-panelBox.xy)/extents);
                float fade=1.-smoothstep(.63,1.08,max(border.x,border.y));
                float wall=.105*leak+.19*returnLight;
                transmitted=min(.32,sqrt(amplitude)*fade*(1.42*visible*shadow+wall));
            }
        }
        if(finish>=195 && finish<=200){
            float wall=step(.5,abs(N.x));
            float wide=step(.5,abs(N.y));
            vec2 st=mix(vec2(mix(p.x,p.z,wall),p.y),p.xz,wide);
            float fade=1.-smoothstep(.0007,.0045,pixelWidth);
            float speckle=noise(floor(st*479.))-.5;
            float nap=noise(floor(st*vec2(151.,92.)))-.5;
            float timberAxis=st.x+.0019*sin(st.y*8.6+st.x*3.1);
            float stave=timberAxis*4.6;
            float joint=1.-smoothstep(.006,.017+pixelWidth*3.,abs(fract(st.x*4.6)-.5));
            float grainTone=.88+.24*noise(vec2(floor(stave+.5),83.));
            float veins=.072*sin(56.3*stave+2.7*sin(stave*8.4))+.08*nap+.19*speckle*fade;
            vec3 wood=vec3(.406,.228,.128)*grainTone*(1.+veins);
            vec3 paint=vec3(.57,.526,.439);
            float gloss=.78;
            if(finish==195){
                if(finishId==5){paint=vec3(.538,.461,.372);}
                if(finishId==6){paint=vec3(.79,.716,.612);}
                if(finishId==7){paint=vec3(.413,.35,.30);}
                if(finishId==8){paint=vec3(.335,.307,.284);}
                if(finishId==9){paint=vec3(.198,.137,.103);}
                paint*=1.+.23*fade*speckle+.071*nap;
                if(finishId==10){paint=vec3(.354,.347,.331)*(1.+.04*fade*speckle);}
            }
            if(finish==196){
                paint=wood*(1.-.54*joint);
                if(finishId==6){
                    vec2 tile=abs(fract(st*vec2(1.45,1.21))*2.-1.);
                    paint=samplePlate((vec2(307.,114.)+tile*vec2(22.,24.))/vec2(630.,315.));
                    if(p.y<1.06){paint=wood*.71;}
                }
                if(finishId==7){
                    vec2 unit=vec2(st.x*3.4+floor(st.y*12.)*.5,st.y*12.);
                    vec2 edge=abs(fract(unit)-.5);
                    float grout=smoothstep(.42,.498,max(edge.x*.97,edge.y)+nap*.052);
                    vec3 brick=vec3(.451,.252,.167)*(.7+.63*noise(floor(unit)));
                    paint=mix(brick,vec3(.425,.371,.316),grout*.82)*(1.+.18*nap);
                }
                if(finishId==8){paint=vec3(.159,.145,.134)*(1.+.16*nap);}
                if(finishId==9){paint=vec3(.34,.058,.043)*(.96+.11*nap);}
            }
            if(finish==197 || finish==198){
                gloss=.47;
                paint=wood*.844;
                if(finishId==6 && p.y>3.){paint=vec3(.754,.669,.554);}
                if(finishId==7){paint=vec3(.136,.13,.122)*(1.+.1*speckle);}
                if(finishId==9){paint=vec3(.262,.119,.069)*(1.+.2*nap);}
                if(finishId==10){
                    float axis=mix(p.x,p.z,smoothstep(.72,.94,abs(N.x))*step(1.65,abs(p.x)));
                    float cut=noise(vec2(floor(axis/.06+.5),17.));
                    vec2 veneerUV=vec2(.07+.81*abs(fract(p.y*.32+.26*cut)*2.-1.),.012+.29*fract(axis*.86+.59*cut+.004*sin(4.4*p.y)));
                    vec3 walnut=textureLod(timber,veneerUV,0.).rgb;
                    float striping=sin(axis*345.+cut*95.+.38*sin(3.1*p.y+cut*21.))*fade;
                    float ao=.72+.28*smoothstep(.0,.091,min(abs(p.y-.425),abs(2.035-p.y)));
                    paint=(vec3(.169,.094,.052)+walnut*vec3(.51,.41,.27))*ao*(.89+.207*cut+.047*striping);
                }
                if(finish==198){
                    paint=vec3(.61,.421,.237)*(1.+.083*nap);
                    gloss=.294;
                    if(finishId==7 || finishId==10){paint=vec3(.173,.17,.176);}
                }
            }
            float gain=min(2.38,indirect.x);
            vec3 white=lamp.rgb*lamp.w;
            vec3 light=white*(.072+gain*1.24)+skylight*min(indirect.y,1.36);
            if(crt){light+=tubeLight;}else if(hasPicture){light+=pictureLight;}
            vec3 reflected=reflect(-V,N);
            vec3 flux=paint*paint*(light+2.48*windowSun+.002);
            if(finish==200){
                float filament=.48+.52*abs(dot(N,V));
                flux+=white*vec3(4.72,4.24,3.625)*filament;
            }
            if(finish==197 || finish==198){
                vec2 key=areaLight(source-p,N,V,gloss)+areaLight(overhead-p,N,V,gloss);
                float grazing=pow(1.-clamp(abs(dot(N,V)),0.,1.),5.);
                vec3 fresnel=mix(paint*paint,vec3(1.),grazing);
                flux+=fresnel*(white*min(.83,key.y*gain)*.7+light*(.057+.12*grazing));
                float facing=pow(max(0.,dot(reflected,normalize(vec3(0.,1.26,-1.57)-p))),12.);
                if(crt){flux+=tubeSpec;}else if(hasPicture){flux+=fresnel*pictureLight*screenFlux.a*facing;}
            }
            // The nearby plaster sees the same colour as the opal cover.
            float coveDist=coveDistance(p);
            if(led && finishId==10 && hasPicture && coveDist<.48){
                float fall=(1.-smoothstep(.26,.48,coveDist))/(1.+152.*coveDist*coveDist);
                flux+=amplitude*coveColor(p)*(.35*fall);
            }
            if(led && hasPicture){
                flux+=paint*paint*(ledFlux*.8+edgeLight*.51*min(indirect.w,1.6));
            }
            if(finish!=200){flux+=bounce.rgb*(.037+paint*.68);}
            float trimMask=min(.97,spillMask*(.38*bounce.a+.21/(1.+103.*coveDist*coveDist)));
            color=vec4(sqrt(flux/(1.+flux*.69))*(1.-trimMask),1.-trimMask);return;
        }
        if(finish==191 || finish==192 || finish==193){brightness=.24+1.61*paths.x;}
        if(finish==194){
            vec3 bulbLight=.03+lamp.rgb*lamp.w*(3.8+2.6*max(dot(N,V),0.));
            color=vec4(sqrt(bulbLight/(1.+bulbLight*.73)),1.);return;
        }
        if(finish==189){color=pendant(p,N,uv,pixelWidth);return;}
        if(finish==250){
            // Warm pressed opal under the pendant, brighter on axis.
            vec2 d0=p.xz-vec2(5.35,1.03);
            float r0=length(d0);
            float prism=.986+.014*sin(297.*r0)*(1.-smoothstep(.002,.012,pixelWidth));
            float fall0=prism*(.45+.93*exp(-19.*dot(d0,d0)))*(1.-.5*smoothstep(.279,.315,r0));
            vec3 milk0=vec3(.93,.732,.461)*(.013+lamp.rgb*lamp.w*fall0);
            color=vec4(sqrt(milk0/(1.+.72*milk0)),1.);return;
        }
        if(finish==190){
            float fleck=noise(floor(uv*vec2(340.,102.)));
            float mu=clamp(abs(dot(N,V)),0.,1.);
            float thickness=(.887+.182*fleck+.046*sin(145.*uv.x+27.*uv.y))/sqrt(.567+.433*mu*mu);
            vec3 surface=exp(log(vec3(.94,.763,.53))*thickness);
            float bulb=2.13*lamp.w/(1.+4.84*(uv.y-.49)*(uv.y-.49));
            vec3 lit=surface*lamp.rgb*bulb;
            vec3 reflected=surface*surface*(.024+.15*brightness*lamp.w+skylight*indirect.y);
            float rim=.035+.965*pow(1.-mu,5.);
            vec3 glassLight=lit+reflected+surface*surface*tubeLight+tubeSpec+rim*(.179*lamp.w+.081*skylight);
            color=vec4(sqrt(glassLight/(1.+glassLight*.41)),1.);return;
        }
        if(finish>=208 && finish<=212){
            // RGB represents linear diffuse reflectance, roughness and F0.
            vec3 surface=vec3(.016,.345,.041);
            if(finish==209){surface=vec3(.068,.49,.052);}
            if(finish==210){surface=vec3(.012,.78,.023);}
            if(finish==211){surface=vec3(.023,.29,.51);}
            if(finish==212){surface=vec3(.032,.51,.046);}
            float r=surface.y;
            float f0=surface.z;
            float fleck=(noise(floor((p.xy+p.z*vec2(.4,.82))*920.))-.5)*(1.-smoothstep(.0004,.002,pixelWidth));
            vec3 albedo=surface.x*vec3(.97,.98,1.)*(1.+.11*fleck);
            vec3 shine=mix(vec3(f0),vec3(1.),pow(1.-clamp(dot(N,V),0.,1.),5.));
            vec2 spot=areaLight(vec3(-.69,1.977,-.64)-p,N,V,r)+areaLight(vec3(.69,1.977,-.64)-p,N,V,r);
            vec2 local=areaLight(vec3(1.56,1.11,-.996)-p,N,V,r)+areaLight(vec3(-1.485,.956,-.98)-p,N,V,r);
            vec2 key=.48*spot+.078*local;
            vec3 warm=mix(vec3(1.),lamp.rgb,.48)*lamp.w;
            vec3 ambient=skylight;
            vec2 windowLight=areaLight(vec3(-1.755,1.29,-.44)-p,N,V,max(.48,r));
            vec3 result=warm*(albedo*(.16+.68*brightness+key.x)+shine*min(1.4,key.y));
            result+=ambient*(albedo*(.024+min(1.4,indirect.y))+shine*windowLight.y*.19);
            if(hasPicture){
                vec3 screen=mix((cell0+cell3)*.5,(cell2+cell5)*.5,step(0.,p.x));
                vec2 tv=areaLight(vec3(sign(p.x)*.71,1.278,-1.572)-p,N,V,max(.45,r));
                result+=albedo*pictureLight+screen*amplitude*screenFlux.a*shine*.24*tv.y;
                if(led){
                    vec2 ledLight=areaLight(vec3(sign(p.x)*1.54,1.12,-1.669)-p,N,V,max(.39,r));
                    result+=ledFlux*albedo+edgeLight*(albedo*(min(indirect.w,1.)+.11*ledLight.x)+shine*.17*ledLight.y);
                }
            }
            // The dark baffle reflects broad bands of the room at grazing
            // angles. A bright ceiling is visible low in each concave cone.
            vec3 refl=reflect(-V,N);
            float ceiling=smoothstep(.18,.93,refl.y);
            float rim=1.-smoothstep(.0003,.0031,abs(abs(p.x)-1.246)-.112);
            float bevel=(1.-rim)*step(-1.351,p.z)*step(.534,p.y);
            float occlusion=1.-.41*smoothstep(.54,.78,uv.x);
            float cabinet=1.-step(.5,abs(base.b*255.-208.));
            float accent=1.-step(.5,abs(base.b*255.-211.));
            float diaphragm=1.-step(.5,abs(base.b*255.-209.));
            float cavity=mix(1.,.44+.56*occlusion,diaphragm);
            vec3 indirectSpec=warm*(.038+.57*ceiling+.18*max(0.,refl.y));
            result*=cavity*(1.-.34*diaphragm);
            result+=shine*indirectSpec*(.61+.39*diaphragm);
            result+=warm*(.048*bevel*cabinet+.046*accent);
            result+=ambient*.038*shine*smoothstep(.23,.93,abs(refl.x));
            color=vec4(sqrt(result/(1.+result*.2)),1.);return;
        }
        // Continuous surface coordinates across the three wall panels.
        // No led masks, plant shadows or city pixels from the old panorama
        // belong on the window mullions or on the plaster behind the seats.
        if(finish==220 || finish==221){
            // Seamless warm mineral plaster, with a fine matte tooth that
            // disappears below a pixel. The window frames are brushed metal.
            float frame=1.-step(.5,abs(float(finish)-220.));
            float aggregate=noise(floor(vec2(p.x+p.z,p.y)*325.))-.5;
            float top=max(0.,2.035-p.y);
            float foot=max(0.,p.y-.425);
            float occlusion=(1.-.27*exp(-27.*top))*(1.-.36*exp(-18.*foot));
            vec3 pigment=mix(vec3(.388,.377,.357),vec3(.093,.097,.103),frame);
            vec3 finishColor=pigment*pigment*occlusion*(1.+.046*(1.-smoothstep(.001,.005,pixelWidth))*aggregate);
            vec3 outside=skylight*(.052+indirect.y+.09*max(0.,1.-abs(p.z+.2)*.68));
            vec3 lamps=mix(vec3(1.),lamp.rgb,.57)*(.16+brightness);
            vec3 result=finishColor*(outside+3.1*windowSun+lamp.w*lamps+.015);
            float fresnel=pow(1.-clamp(abs(dot(N,V)),0.,1.),4.);
            result+=frame*(.003+.026*fresnel)*(lamp.w*lamps+outside*.32);
            vec3 canRay=vec3(1.44*sign(p.x),1.994,.735)-p;
            float canD=length(canRay);
            float beam=pow(clamp(canRay.y/max(.001,canD),0.,1.),3.)*max(0.,dot(N,canRay))/(.088+canD*canD);
            float jamb=abs(abs(p.x)-1.755);
            float lining=exp(-36.*jamb)*smoothstep(.16,.62,p.z);
            result+=finishColor*lamp.rgb*lamp.w*.63*beam;
            result*=1.-.23*lining;
            // The cove returns stop at the battens. Only the TV illuminates
            // the centre panel. Keep its falloff continuous at the corners.
            float cove=smoothstep(-1.68,-1.38,p.z);
            float wash=cove*exp(-10.*top);
            // Integrate the finite diffuser above the console. The actual
            // cover is separate geometry. Only its spill lands on plaster.
            float dx=clamp(p.x,-1.085,1.085);
            vec3 delta=vec3(dx,.666,-1.669)-p;
            float r2=dot(delta,delta);
            float shelf=max(0.,dot(N,delta))*inversesqrt(.00005+r2)/(1.+240.*r2);
            if(hasPicture){
                result+=finishColor*pictureLight;
                if(led){
                    result+=finishColor*ledFlux*.49+edgeLight*(.155*wash+.025*min(1.,indirect.w))*(1.-.73*frame);
                    if(shelf>.001){result+=diffuser(1.,.5+dx/2.17)*amplitude*shelf*.34;}
                }
            }
            result+=bounce.rgb*(.05+pigment*.56)*(1.-.72*frame);
            float rim=min(.94,spillMask*(.39*bounce.a+.42*shelf+.23*wash)*(1.-.8*frame));
            color=vec4(sqrt(result/(1.+result*.2))*(1.-rim),1.-rim);return;
        }
        if(finishId==5 && !yarn && !cane && finish!=126 && finish!=193){
            // Solid walnut panels with book-matched grain and a narrow
            // shadow bevel. Grain and seams share world-space coordinates.
            float vertical=abs(N.x);
            float x=mix(p.x,p.z,vertical);
            float sheet=step(.5,abs(N.y));
            float across=mix(x,p.x,sheet);
            float along=mix(p.y,p.z,sheet);
            float index=floor((across+.123)/.287);
            float seed=noise(vec2(index,1.+vertical*7.));
            float board=fract((across+.123)/.287);
            float rib=1.-smoothstep(.003,.014+pixelWidth*2.2,min(board,1.-board));
            float cut=board*.37+seed*.56+.009*sin(along*2.1+seed*5.3);
            vec2 st=vec2(.08+.84*abs(fract(along*.23+seed)*2.-1.),.002+.325*cut);
            vec3 wood=textureLod(timber,st,0.).rgb;
            float fibre=(.061*sin(128.*cut+sin(37.*cut))+.032*sin(275.*cut))*(1.-smoothstep(.001,.007,pixelWidth));
            vec3 stain=(vec3(.227,.121,.051)+vec3(.459,.351,.216)*wood)*(.89+.21*seed+fibre);
            photo=stain;
            if(finish==252){
                // Paired pinnae share an arching rachis. Narrow the gaps
                // as a leaflet approaches a single pixel in the distance.
                float span0=abs(uv.x*2.-1.);
                float rank0=uv.y*22.-.84*pow(span0,1.6)+step(.5,uv.x)*.43;
                float blade0=abs(fract(rank0)-.5);
                float width0=.438*(1.-.754*span0*span0);
                float far0=smoothstep(.004,.021,pixelWidth);
                if(blade0>mix(width0,.47,far0) && span0>.052){discard;}
                float vein0=1.-smoothstep(.014,.083,min(blade0,span0));
                float pair0=noise(vec2(floor(rank0),step(.5,uv.x)));
                float bloom0=1.-smoothstep(.05,.33,blade0);
                photo=vec3(.351,.417,.086)*(.63+.411*pair0+.271*bloom0+.194*span0)+vec3(.119,.092,.021)*vein0;
            }else if(finish==240 || finish==191){
                // Quarter-cut veneer. Bend the long grain around the
                // cathedral figure without bending the physical board edges.
                float run0=along*.75+seed*8.;
                float wave0=pattern(vec2(board*1.7,run0));
                float delta=board-.5+.078*sin(run0*3.)+.16*(seed-.5);
                float arc=sqrt(delta*delta+.014+.091*wave0);
                float growth=arc*38.+4.2*wave0+.28*sin(31.*board+run0);
                float fade0=1.-smoothstep(.0018,.013,pixelWidth);
                float medulla=.045*(sin(growth*2.14)+.44*sin(3.34*growth));
                float pores=pattern(vec2(board*53.+wave0*2.,along*3.71))-.5;
                float sap=.83+.19*seed+.23*wave0+medulla+fade0*(.15*pores+.43*fibre);
                float bevel=1.-smoothstep(.002,.014+pixelWidth,min(board,1.-board));
                vec3 colour=vec3(.398,.242,.131)+vec3(.148,.126,.095)*(wood-.42);
                photo=colour*sap*(1.-.41*rib+.114*bevel*sign(board-.5))*(.48+.52*smoothstep(.018,.225,p.y));
                vec3 veneer=denRepeat(vec2(2.,130.),vec2(191.,91.),vec2(across*.97,along*.71+seed));
                vec3 warmOak=veneer*vec3(.969,1.154,1.416);
                photo=mix(photo,warmOak*sap*(1.-.45*rib),.45)*vec3(1.047,1.,.944);
                if(p.z< -2.675){
                    vec2 outside=max(abs(p.xy-vec2(.012,2.39))-vec2(.738,.455),vec2(0.));
                    photo*=1.-.41*exp(-length(outside)*29.);
                }
            }else if(finish==243 || finish==247){
                float grain0=pattern(uv*vec2(4.,311.));
                photo=vec3(.244,.132,.068)*(.71+.47*grain0+.16*abs(N.y));
                if(finish==247){photo=vec3(.218,.155,.087)*(.72+.28*grain0);}
            }else if(finish==244){
                photo=vec3(.701,.515,.248)*(.91+.16*N.y);
            }else if(finish==249 || finish==253){
                // Rust mohair scatters light at the edges of the pillow.
                float pile0=pattern(p.xy*44.+p.z*18.)-.5;
                float fold0=pattern(p.xz*17.+p.y*6.)-.5;
                float brushed0=pow(1.-clamp(abs(dot(N,V)),0.,1.),2.5);
                photo=vec3(.593,.249,.091)*(.847+.193*N.y+.153*fold0+.163*pile0)+vec3(.119,.061,.024)*brushed0;
                if(finish==253){
                    float inset0=min(min(uv.x,1.-uv.x),min(uv.y,1.-uv.y));
                    float seam0=1.-smoothstep(.003,.011+pixelWidth,abs(inset0-.015));
                    float nap0=noise(floor(uv*vec2(189.,161.)))-.5;
                    photo*=.73+.27*smoothstep(.015,.117,inset0)+.136*nap0+.274*seam0;
                }
            }else if(finish==245 || finish==246){
                float linen=noise(floor(uv*440.))-.5;
                photo=vec3(.744,.589,.389)*(.79+.19*smoothstep(.046,.064,uv.y)+.048*linen);
                if(finish==246){photo=vec3(.631,.499,.344)*(.85+.31*N.y);}
            }else if(finish==241 || rug){
                float radius=length((p.xz-vec2(0.,.16))/vec2(1.36,1.));
                float lay=pattern(p.xz*7.2);
                vec2 st=p.xz+.009*vec2(lay,pattern(p.zx*11.));
                float brushed=abs(dot(V,normalize(N+vec3(.18*lay,.11,.08))));
                float relief=1.-smoothstep(.0016,.0087,pixelWidth);
                // Contact shadows follow the two different seat footprints.
                vec2 rightFoot=p.xz-vec2(2.05,-1.205);
                vec2 leftFoot=p.xz-vec2(-2.01,-1.193);
                vec2 localFoot=vec2(dot(rightFoot,vec2(.793,.609)),dot(rightFoot,vec2(-.609,.793)));
                vec2 overhang=max(abs(localFoot)-vec2(.39,.337),vec2(0.));
                float baseShade=blob(overhang*9.)+blob(max(0.,length(leftFoot)-.354)*vec2(8.1,0.));
                vec2 pedestal=p.xz-vec2(1.641,-2.228);
                float weight=(1.-.67*min(1.,baseShade))*(1.-.78*blob(pedestal*3.78));
                float fade=1.-smoothstep(.001,.005,pixelWidth);
                float loopPile=swatch(st/.096,vec2(0.,1.));
                float edge=1.-.61*exp(-abs(radius-1.315)*56.);
                photo=vec3(.471,.369,.269)*weight*edge*(.918+.174*lay+.078*(1.-brushed)+(.18+.82*fade)*.97*(loopPile-.58));
                if(finish==241){
                    float deep=swatch(st/.192,vec2(1.,0.));
                    float tips=swatch((st+vec2(-st.y,st.x)*.063)/.188,vec2(1.,0.));
                    float loft=(deep*.74+tips*.26-.54)*relief;
                    float flax=.14+.29*lay+.081*pattern(p.xz*39.)+loft;
                    vec3 colour=mix(vec3(.459,.16,.042),vec3(.844,.397,.082),clamp(flax,0.,1.));
                    photo=colour*(.912+.097*brushed+.74*loft)*(.76+.24*abs(N.y))*weight;
                }
                if(finish==241){
                    // Two offset, nonparallel tufts keep the long pile from
                    // forming regular combs. The rim is separate geometry.
                    vec2 yaw0=vec2(st.x*.88+st.y*.475,st.y*.88-st.x*.475);
                    vec3 locks=denRepeat(vec2(258.,130.),vec2(239.,59.),st*vec2(1.29,3.86));
                    vec3 tips0=denRepeat(vec2(258.,130.),vec2(239.,59.),yaw0*vec2(1.98,5.062));
                    vec3 dye0=(.71*locks+.29*tips0)*vec3(1.179,1.219,1.513);
                    photo=mix(photo,dye0*weight,.76)*(.94+.139*lay);
                }else{
                    vec3 loops=denRepeat(vec2(354.,2.),vec2(103.,27.),st*vec2(1.89,5.27));
                    photo=mix(photo,loops*vec3(1.233,1.35,1.476)*weight*edge,.75);
                }
            }else if(weave || (p.x< -1.73 && p.x> -2.91 && p.y<.536 && p.z> -2.09 && p.z< -1.01 && finish==0)){
                float inChair=step(p.z,.006)*step(1.22,p.x);
                vec2 local=mix(p.xz,vec2(dot(p.xz,vec2(.793,.609)),dot(p.xz,vec2(-.609,.793))),inChair);
                vec2 cloth=vec2(local.x+.007*sin(local.y*7.+p.y*3.),p.y-local.y);
                float facing=abs(dot(N,V));
                float ribs=swatch(cloth/.096,vec2(1.));
                float ripple=pattern(cloth*31.)-.5;
                float down=pow(max(0.,1.-facing),3.);
                float grainFade=1.-smoothstep(.0012,.006,pixelWidth);
                float plush=.92+.093*max(N.y,0.)+grainFade*(ribs-.57)*.76+.116*ripple;
                float chairZone=step(abs(p.z+1.14),1.31)*step(1.16,abs(p.x));
                vec3 cotton=mix(vec3(.367,.246,.113),vec3(.418,.336,.161),chairZone);
                vec3 ribs0=denRepeat(vec2(2.,258.),vec2(187.,43.),cloth*vec2(1.83,3.16));
                vec3 honey=mix(cotton,ribs0*vec3(1.46,1.68,1.63),.21);
                float raised=cos(6.28318*cloth.x/.005)*(1.-smoothstep(.001,.005,pixelWidth));
                photo=honey*(plush+.104*raised)+vec3(.156,.098,.046)*down;
            }else if(finish==216){photo=vec3(.456,.324,.164);}
            else if(finish==217){photo=vec3(.367,.184,.083);}
            else if(finish==218){photo=vec3(.319,.411,.093)*(.79+.28*noise(floor(p.xy*11.)));}
            else if(finish==188){photo=vec3(.876,.726,.519)*(.96+.04*cos(uv.x*250.));}
            else if(finish==219){
                float stock=noise(vec2(floor(uv.x*850.),floor(p.y*1.72)));
                float label=1.-smoothstep(.009,.031,abs(fract(p.y*1.7)-.23));
                photo=mix(vec3(.151,.083,.044),vec3(.86,.769,.58),stock)*(.76+.24*abs(N.z))+.11*label;
                float mill0=noise(floor(uv*vec2(3478.,647.)));
                float foil0=step(.67,stock)*step(.64,mill0)*smoothstep(.47,.48,fract(p.y*1.70));
                photo=photo*vec3(1.049,.919,.773)*(.946+.115*mill0)+vec3(.21,.102,.031)*foil0;
            }else if(finish==242){
                vec3 ink=denSample(vec2(1.),vec2(207.,111.),uv);
                float tooth=noise(floor(uv*vec2(816.,536.)))-.5;
                photo=ink*vec3(1.19,1.32,1.43)*(.98+.052*tooth)+.011;
            }else if(finish==145){
                vec2 framed=clamp((uv*vec2(630.,315.)-vec2(272.,87.))/vec2(46.,31.),vec2(0.),vec2(1.));
                photo=textureLod(waterfront,framed,0.).rgb;
            }else if(finish==248){
                photo=denSample(vec2(0.),vec2(512.,384.),uv)*vec3(1.44,1.57,1.67);
            }
        }
        if(finish==219 && finishId!=5){
            // The atlas records are tilted in the photograph. Pick the ink
            // from the same spine at a fixed height to avoid a second tilt.
            float refY=mix(.482,.364,step(6.5,float(finishId)));
            float paper=noise(floor(vec2(p.x+p.z,p.y)*275.));
            vec3 ink=samplePlate(vec2(uv.x,refY));
            photo=mix(ink,photo,.24)*(.93+.13*paper);
        }
        if(finishId==5){
            // Use the visibility and interreflection of the actual mesh.
            // Lamp pools and contact shadows must stay put as the eye moves.
            vec3 desk=source-p;
            vec3 reading=vec3(-3.177,1.205,-.78)-p;
            vec3 shelf=vec3(-2.135,2.91,-2.19)-p;
            float spill=max(0.,dot(N,desk))*inversesqrt(.18+dot(desk,desk))/(.31+dot(desk,desk));
            float fill=max(0.,dot(N,reading))*inversesqrt(.16+dot(reading,reading))/(.27+dot(reading,reading));
            float bay=max(0.,dot(N,shelf))*inversesqrt(.074+dot(shelf,shelf))/(.17+dot(shelf,shelf));
            vec3 credenza=vec3(4.212,1.184,-2.477)-p;
            float pictureLight=max(0.,dot(N,credenza))*inversesqrt(.015+dot(credenza,credenza))/(.093+dot(credenza,credenza));
            float key=min(2.492,2.86*indirect.x/(1.+.957*indirect.x));
            // Preserve the local falloff of individual practicals. Baked
            // visibility damps the analytic lobes behind shades and furniture.
            float halo=clamp(.081+.42*key,0.,.701);
            vec3 dining0=vec3(5.35,1.881,1.03)-p;
            float diningFall=max(0.,dot(N,dining0))*inversesqrt(.01+dot(dining0,dining0))/(.12+dot(dining0,dining0));
            float pool=smoothstep(-.32,.57,shelf.y/max(.03,length(shelf)));
            brightness=.037+.385*key+halo*(1.48*spill+1.59*fill+(1.+pool)*bay+1.01*pictureLight+1.53*diningFall);
            if(finish==240 || finish==191){
                float cornice=smoothstep(.034,.52,3.2-p.y);
                brightness*=.63+.37*cornice;
            }
            if(finish==248 || finish==245 || finish==246){brightness+=.13;}
            if(p.x< -3.81){
                vec3 farLamp=vec3(-7.565,1.063,.432)-p;
                brightness+=.139*max(0.,dot(N,normalize(farLamp)))/(.073+dot(farLamp,farLamp));
            }
            if(finish==188){brightness=.22;}
            // The hallway runner has a flat woven border and a small lozenge repeat.
            if(finish==241 && p.x< -3.8){
                float band=abs(p.z-.66);
                float braid=cos(p.x*76.+p.z*68.)*cos(p.x*76.-p.z*68.);
                float hem=1.-smoothstep(.007,.015,abs(band-.394));
                photo=mix(vec3(.352,.119,.043),vec3(.684,.464,.216),.23+.26*braid+.45*hem+.21*abs(cos(p.x*27.))*smoothstep(.316,.356,band));
            }
            if(finish==252){brightness=.299+.57*brightness+.38*min(4.,bay+fill+spill);}
            if(rug && p.x>3.){
                vec2 recess0=p.xz-vec2(5.35,1.03);
                float radial0=length(recess0);
                float chair0=length(vec2(max(abs(recess0.x),abs(recess0.y))-.65,min(abs(recess0.x),abs(recess0.y))));
                photo*=1.-.52*exp(-radial0*radial0*3.1)-.45*exp(-chair0*chair0*13.);
                brightness+=.38*exp(-radial0*radial0*.83);
            }
            float direct0=denDirect(p,finish);
            if(direct0>=0.){
                float wall0=step(239.5,float(finish))*(1.-step(240.5,float(finish)));
                float bounce0=.051+.158*key;
                float area0=direct0*1.52/(1.+direct0*.47);
                float occlusion0=.092+.908*smoothstep(.003,.302,direct0);
                brightness=(.26*brightness+bounce0)*occlusion0+area0*(.73+.416*wall0);
                if(finish==195){
                    float plaster0=pattern(p.xz*46.);
                    float grit0=noise(floor(p.xz*316.))-.5;
                    photo=vec3(.693,.513,.333)*(.906+.199*plaster0+.096*grit0);
                    // Warm reflected light on the stippled plaster next to the gallery.
                    float spread=length(p.xz-overhead.xz);
                    float ceilingBounce=exp(-2.21*max(0.,spread-.33));
                    brightness=brightness*.831+.078+1.42*ceilingBounce;
                    photo*=vec3(1.045,1.,.94);
                }
            }
            if(finish==193){
                // The spines face along the room, beneath a brass downlight.
                vec3 dCase=vec3(6.56,2.773,1.92)-p;
                brightness+=.28+.73*key+.43*max(0.,dot(N,dCase))/(.41+dot(dCase,dCase));
            }
            if(finish==219 && p.x< -1.){
                float deck0=fract((p.y-.0375)/.587);
                float shadow0=smoothstep(.0,.109,deck0)*(1.-.57*smoothstep(.47,.87,deck0));
                brightness=(.22+brightness*1.36)*(.42+.58*shadow0);
            }
            if(finish==255 || finish==243){
                float endgrain0=pattern(vec2((p.x+p.z)*61.,p.y*4.+p.z*2.));
                float pores0=pattern(vec2((p.x+p.z)*143.,p.y*7.+p.x*2.));
                float edge0=min(min(uv.x,1.-uv.x),min(uv.y,1.-uv.y));
                float chamfer0=1.-smoothstep(.001,.011,edge0);
                photo*=.799+.23*endgrain0+.139*pores0+.125*chamfer0;
            }
            if(finish==242 || finish==248){brightness*=1.31;}
            if(yarn){brightness*=.872+.188*max(0.,N.y);}
            if(finish==242 || yarn){brightness+=.139;}
        }
        vec3 energy=(.009+1.55*lamp.w*brightness)*mix(vec3(1.),lamp.rgb,vec3(.41));
        vec3 room=photo*photo*contact*energy;
        float facing=clamp(abs(dot(N,V)),0.,1.);
        float shade=.82+.18*max(N.y,max(0.,N.z));
        float grazing=pow(1.-facing,4.)*((finish==255 || finish==217)?.58:.09);
        room=room*shade+lamp.w*grazing*vec3(.041,.032,.025);
        // Relight the inlaid strips and their existing indirect spill.
        // The side masks isolate the photographed teal and magenta light
        // from the grooves, cones and wood. The ledge faces the bottom edge.
        if(finishId==10 && finish!=222 && finish!=218 && finish!=216 && finish!=188){
            vec2 pixel=roomUV*vec2(1774.,887.);
            room=fixtures(pixel,photo,lamp.w,lamp.rgb)*shade*brightness+lamp.w*grazing*vec3(.041,.032,.025);
            float panel=abs(roomUV.x-.5);
            float overhead=1.-smoothstep(.235,.324,roomUV.y);
            float side=smoothstep(.136,.174,panel)*(1.-smoothstep(.32,.395,panel)*(1.-overhead));
            float chroma=roomUV.x<.5?min(photo.g,photo.b)-photo.r:min(photo.b,photo.r)-photo.g;
            float luminous=side*smoothstep(.012,.105,chroma);
            float trim=(1.-smoothstep(.134,.157,panel));
            float consoleGlow=trim*exp(-abs(roomUV.y-.590)*51.);
            float cove=side*exp(-abs(roomUV.y-.251-(panel-.15)*.54)*15.);
            float wallGlow=side*exp(-abs(panel-.208)*31.)*(1.-smoothstep(.59,.72,roomUV.y))*smoothstep(.16,.32,roomUV.y);
            float floorStrip=trim*exp(-abs(roomUV.y-.644)*172.);
            float reflection=trim*exp(-abs(roomUV.y-.66)*42.)*smoothstep(.035,.19,photo.r);
            float mask=max(luminous,consoleGlow);
            float value=max(photo.r,max(photo.g,photo.b));
            room=mix(room,vec3(.003+.045*value*value)*energy,mask);
            float strength=mask*value*value*1.35+.051*cove+.028*wallGlow+.14*consoleGlow+.18*floorStrip+.067*reflection;
            if(led && strength>.001){
                room+=strength*(hasPicture?edgeLight:lamp.rgb*lamp.w*.4);
            }
        }
        if(finish==188){
            if(finishId==5){
                vec2 axis=vec2(1.641,-2.228);
                vec2 radius=p.xz-axis;
                float outputLux=1.14;
                if(p.x< -3.8 && p.y<1.3){
                    float height0=(p.y-1.003)/.145;
                    float crease1=atan(p.z-.432,p.x+7.565)*42.;
                    float trim1=smoothstep(.017,.056,min(height0,1.-height0));
                    float core1=exp(-11.*(height0-.41)*(height0-.41));
                    float cloth1=(.088*cos(crease1)+.033*cos(crease1*2.))*(1.-smoothstep(.002,.013,pixelWidth));
                    outputLux=(.45+1.21*core1)*(.23+.77*trim1)*(.64+.36*facing+cloth1);
                }else if(p.y>2.06){
                    float bowl1=clamp(abs(N.y),0.,1.);
                    float ring1=smoothstep(.025,.17,bowl1);
                    float opal1=pattern(p.xz*89.+p.y*15.);
                    outputLux=(.44+1.25*bowl1)*(.92+.16*opal1)*(.137+.863*ring1);
                    if(abs(p.x)<.32 && p.y>2.89){
                        float grooves=cos(72.*atan(p.z+1.48,p.x));
                        float flute=grooves*(1.-smoothstep(.004,.019,pixelWidth))*smoothstep(.05,.2,1.-bowl1);
                        outputLux=(.63+1.49*bowl1)*(.92+.18*opal1+.12*flute);
                    }
                }
                if(dot(radius,radius)<.098 && p.y>1.44 && p.y<1.93){
                    // Ivory knife-pleat linen, warmest over the filament.
                    float phase=atan(radius.y,radius.x)*64.;
                    float pleat=(.141*cos(phase)-.031*cos(2.*phase))*(1.-smoothstep(.005,.019,pixelWidth));
                    float thread=(noise(floor(vec2(phase*5.,p.y*442.)))-.5)*.096;
                    float diffuseCore=exp(-37.*(p.y-1.66)*(p.y-1.66));
                    float binding=smoothstep(.0,.022,min(p.y-1.466,1.91-p.y));
                    outputLux=(.356+1.546*diffuseCore)*(.78+.22*facing+pleat+thread)*(.37+.63*binding);
                }
                room+=vec3(1.31,.881,.461)*outputLux*lamp.w*lamp.rgb;
            }else{
                room+=(photo*photo+.19)*lamp.w*lamp.rgb*vec3(1.86,1.71,1.47);
            }
        }
        if(abs(base.b-.608)<.003)room*=.58+.63*abs(dot(N,normalize(vec3(-.42,.83,.32))));
        vec3 diffuse=photo*photo*.94+vec3(.004);
        vec3 sky=skylight;
        room+=diffuse*(sky*min(indirect.y,1.3)+windowSun*2.95);
        if(finishId==10){room+=diffuse*vec3(1.,.394,.092)*base.r*wick.w*wax.yzw;}
        if(finish==218){
            // Light penetrates the thin blade near the margin. Keep the
            // back of the leaf darker, with a soft waxy lobe on the face.
            float face=abs(dot(N,V));
            vec3 green=mix(photo*vec3(.55,.93,.48),vec3(.211,.263,.083),.39);
            float rim=pow(1.-clamp(face,0.,1.),3.);
            vec3 glow=green*green*(.16+1.53*brightness+rim*.47);
            if(finishId==5){
                float tip=fract(uv.y);
                float veins=cos((tip+.33*abs(uv.x-.5))*54.);
                float edge=1.-smoothstep(.0,.034,abs(uv.x-.5));
                glow*=vec3(1.51,.94,.64)*(.79+.36*max(0.,N.y)+.22*edge+.073*veins+.36*rim);
            }
            room=glow*lamp.rgb*lamp.w+green*green*sky*indirect.y;
            room+=lamp.rgb*lamp.w*rim*.006;
            photo=green;
        }
        if(finishId==7 && ((p.x>1.43 && p.z< -2.665 && p.y>1.1) || (abs(p.x-3.05)<.001 && uv.x<.855 && uv.y>.282 && uv.y<.526))){
            vec3 pane=photo*vec3(.91,.94,1.);
            vec3 skyTint=vec3(.287,.451,.624)*(1.-smoothstep(1.65,3.2,p.y)*.22);
            vec3 outside=mix(pane,skyTint*vec3(1.,1.-.24*gold,1.-.51*gold)+min(photo,vec3(.35))*.33,daylight.x)+.7*twilight+vec3(.27,.084,.018)*gold;
            room=outside*outside;
        }
        if(finishId==5 && lamp.w>.001 && p.x>3.80 && p.z> -1.12){
            // Spectral correction of the traced, neutral practical. Other
            // sources and the direct cone below the shade stay independent.
            vec3 toBulb=vec3(5.35,1.881,1.03)-p;
            float flux=max(0.,dot(N,normalize(toBulb)))/(.12+dot(toBulb,toBulb));
            vec3 through=pendantBeam(p);
            float visibility=min(1.,2.03*indirect.x);
            float factor=min(.86,flux*1.35)*visibility;
            vec3 warm=lamp.rgb*lamp.w*diffuse;
            room=max(vec3(0.),room+warm*(through-vec3(.49))*factor);
        }
        // Approximate the broad brass highlights by reflecting the actual
        // lamp positions and the bright table beneath the reading dome.
        if(finishId==5 && (finish==216 || finish==217 || finish==244 || finish==247)){
            vec3 ray1=reflect(-V,N);
            float edge1=pow(1.-clamp(abs(dot(V,N)),0.,1.),4.);
            float metal0=step(.5,abs(float(finish)-217.));
            float gloss0=.26+metal0*.08;
            vec3 br=mix(vec3(1.),vec3(.937,.721,.318),metal0);
            float practical=areaLight(vec3(-3.177,1.205,-.78)-p,N,V,gloss0).y+areaLight(vec3(5.35,1.881,1.03)-p,N,V,gloss0).y;
            float rail0=.014+.049*edge1+.068*pow(max(0.,1.-abs(ray1.y+.42)),6.);
            float strip0=pow(max(0.,dot(ray1,normalize(vec3(.14,.16,-1.)))),38.);
            float rim0=pow(max(0.,dot(ray1,normalize(vec3(-.7,.53,-.4)))),57.);
            room+=lamp.rgb*lamp.w*br*(min(.62,practical*.32)+(rail0+.48*strip0+.38*rim0)*(.21+.79*metal0));
        }
        if(finishId==5 && finish==216 && p.x< -2.2 && p.y>.71 && p.y<1.44 && p.z> -1.03 && p.z< -.535){
            // Polished dome. The bright lower rolled edge catches the
            // reflected table, with a narrow highlight from the ceiling.
            vec3 refl0=reflect(-V,N);
            float apex0=pow(max(0.,dot(refl0,normalize(vec3(2.46,1.85,.11)))),21.);
            float horizon0=exp(-13.*abs(refl0.y+.38));
            float lip0=exp(-abs(p.y-1.211)*210.);
            room+=lamp.w*lamp.rgb*vec3(1.,.679,.27)*(1.97*apex0+.225*horizon0+.56*lip0);
        }
        if(finishId==5 && (finish==216 || finish==217)){
            // The short lamp stem, glazed pottery and rolled brass foot
            // collect different highlights from the linen shade and dome.
            vec3 br0=reflect(-V,N);
            float brass0=step(.5,abs(float(finish)-217.));
            vec3 light0=normalize(vec3(-3.177,1.205,-.78)-p);
            vec3 light1=normalize(vec3(1.641,1.627,-2.228)-p);
            float glaze0=pow(max(0.,dot(br0,light0)),60.)+pow(max(0.,dot(br0,light1)),33.);
            float glaze1=pow(max(0.,dot(br0,normalize(vec3(-.62,.39,.484)))),91.);
            float streak0=pow(max(0.,1.-abs(br0.y-.11)),11.);
            float sweep0=pow(max(0.,1.-abs(br0.x-.16)),9.)*smoothstep(-.39,.42,br0.z);
            float dazzle0=.27*streak0+.19*sweep0+1.16*glaze0+.83*glaze1;
            vec3 metal1=mix(vec3(1.,.87,.766),vec3(1.,.717,.291),brass0);
            room+=lamp.rgb*metal1*lamp.w*dazzle0*(.355+.813*brass0);
            if(p.x< -2.29 && p.y>.698 && p.y<1.43 && p.z> -1.03 && p.z< -.535){
                float band1=exp(-abs(p.y-1.214)*133.)+exp(-abs(p.y-.713)*101.);
                float column1=exp(-abs(br0.x+.36)*17.)+exp(-abs(br0.x-.61)*29.);
                room+=lamp.rgb*lamp.w*metal1*(.44*band1+column1*(.529+.51*band1));
            }
        }
        // Use the calibrated practicals for varnish, aged brass and glaze.
        // Woven cane has a much broader and weaker lobe than the lacquer.
        if(finish==255 || finish==216 || finish==217 || finish==218 || finish==219 || cane){
            vec3 properties=vec3(.47,.035,.046);
            if(cane){properties=vec3(.81,.012,.009);}
            if(finish==216){properties=vec3(.35,.32,.22);}
            if(finish==217){properties=vec3(.27,.055,.17);}
            if(finish==218){properties=vec3(.54,.036,.022);}
            if(finish==219){properties=vec3(.62,.026,.014);}
            vec2 key=areaLight(source-p,N,V,properties.x)+areaLight(overhead-p,N,V,properties.x);
            vec3 specTint=mix(vec3(1.),vec3(1.,.68,.32),1.-step(.5,abs(base.b*255.-216.)));
            room+=specTint*lamp.rgb*lamp.w*min(properties.z,key.y*properties.y);
            // A polished surface can catch the window and the moving picture
            // even with the house lights at zero. Occlusion follows the bake.
            vec3 reflected=reflect(-V,N);
            float gloss=1.-properties.x;
            float rim=pow(1.-clamp(abs(dot(N,V)),0.,1.),5.);
            float response=gloss*mix(properties.y,1.,rim);
            float windowAxis=abs(reflected.x);
            room+=skylight*response*min(indirect.y,.78)*windowAxis*windowAxis;
            if(hasPicture && !crt){
                vec3 center=panelBox.xyz+vec3(0.,.722,cabinetZ());
                vec2 size=vec2(panelBox.w,-panelBox.w*aperture.x/aperture.y);
                vec3 glossRay=displayRay(p,reflected,center,size,.034+.32*properties.x);
                room+=specTint*response*glossRay*screenFlux.a*amplitude;
            }
        }
        if(hasPicture && !crt){
            vec3 pigment=mix(diffuse,photo*vec3(.59,.63,.7),.29);
            room+=pigment*pictureLight;
            if(led)room+=diffuse*(edgeLight*min(indirect.w,2.)*.47+ledFlux*min(1.,.18+3.*indirect.w));
        }
        if(crt && hasPicture){
            // Correct the colour cast of tungsten-lit reference materials
            // before modulating them by light from the playing picture.
            vec3 pigment=mix(diffuse,photo*vec3(.53,.74,.95),.46);
            room+=pigment*tubeLight*contact+tubeSpec;
            if(finishId==5 && (weave || yarn || rug || finish==241)){
                float grazed=pow(1.-clamp(abs(dot(N,V)),0.,1.),3.);
                room+=photo*tubeLight*(.022+.17*grazed)*contact;
            }
        }
        if(finishId==10 && (finish==105 || finish==223 || rug)){
            // Soft grazing light on short fibres, with the same visibility
            // and angular energy distribution as the diffuse receiver.
            float fuzz=pow(1.-clamp(abs(dot(N,V)),0.,1.),3.);
            vec3 clothLight=pictureLight*.44+skylight*min(indirect.y,.84)+lamp.rgb*lamp.w*min(indirect.x,1.4);
            room+=photo*clothLight*(.074+.22*fuzz);
        }
        // The lower diffuser rests on the shelf. Use the closest point on
        // its finite length for short-range spill onto plaster and walnut.
        if (finishId==10 && led && abs(p.y-.666)<.38 && p.z< -1.38) {
            float dx=clamp(p.x,-1.085,1.085);
            vec3 d=vec3(dx,.666,-1.669)-p;
            float r2=dot(d,d);
            float receive=max(0.,dot(N,d))*inversesqrt(r2+.00005);
            float fall=receive*(1.-smoothstep(.04,.1444,r2))/(1.+240.*r2);
            if (hasPicture && fall>.0001) {
                vec3 flux=diffuser(1.,.5+dx/2.17);
                room+=flux*amplitude*fall*(.23+diffuse*.89);
            }else{
                transmitted=min(.54,spillMask*fall*.67);
            }
        }
        // Flat panels also have wall-facing emitters behind the frame.
        if(!crt && hasPicture && led && stripBox.z>0.){
            // Resolve the diffuser on the receiving surface in metres.
            vec3 off=p-vec3(0.,.722,cabinetZ());
            float ca=cos(spin),sa=sin(spin);
            vec3 local=vec3(ca*off.x-sa*off.z,off.y,sa*off.x+ca*off.z);
            float gap=stripBox.y-local.z;
            float scatter=finishId==10?.037:.105;
            room+=ledFlux*scatter*(.57+photo)*(.76+.24*min(1.,indirect.w));
            if(gap>0. && gap<1.65){
                float fan=auditorium?.19:.49;
                vec2 span=stripBox.zw*.5*(1.+fan*gap);
                vec2 e=abs(local.xy-vec2(0.,stripBox.x))-span;
                float dist=length(max(e,vec2(0.)))+min(0.,max(e.x,e.y));
                float width=auditorium?.103+.18*gap:.067+.187*gap;
                float cosIn=max(0.,sa*N.x+ca*N.z);
                float flux=cosIn/((1.+gap*gap)*(1.+dist*dist/(width*width)));
                vec3 pigment=mix(vec3(.61),photo,.44);
                room+=edgeLight*pigment*flux*(finishId==10?.195:.285);
            }
        }else if(!crt && p.z < -1.62 && led && aperture.x>0. && abs(spin)<.14){
            vec2 st=ray.xy/(-ray.z)*aperture.xy+aperture.zw;
            vec2 edge=clamp(st,vec2(0.),vec2(1.));
            float ratio=-aperture.y/aperture.x;
            float distance=length((st-edge)*vec2(ratio,1.));
            // Lambertian diffuse reflection of a finite strip just behind the bezel.
            float falloff=1./(1.+107.*distance*distance);
            if(finishId==10){
                // The plaster ends at the wooden reveals, cove and credenza.
                vec2 limits=abs(roomUV-vec2(.5,.42));
                float plaster=(1.-smoothstep(.14,.158,limits.x))*(1.-smoothstep(.151,.178,limits.y));
                falloff*=plaster;
                room*=1.-.45*exp(-distance*49.)*plaster;
            }else if(finishId==8){
                falloff*=(1.-smoothstep(.106,.14,abs(roomUV.x-.5)))*(1.-smoothstep(.568,.597,roomUV.y));
            }
            if(distance<.47 && distance>.0 && falloff>.0001){
                if(hasPicture){
                    vec3 spill=edgeLight;
                    room+=spill*falloff*(.09+photo*.14)*(1.-smoothstep(.27,.47,distance));
                }else if(composite){
                    float through=min(.94,.62*sqrt(amplitude))*falloff*(1.-smoothstep(.12,.32,distance));
                    color=vec4(sqrt(room)*(1.-through*.48),1.-through);return;
                }
            }
        }
        float diffuseSpill=0.;
        if(finish==0 && p.z< -1.58){
            room+=bounce.rgb*(.081+photo*.30);
            diffuseSpill=.27*bounce.a;
        }
        if (finish==234 || finish==235) {
            // Quarter-sawn walnut, with a deep shadow between the battens.
            float lip=step(234.5,float(finish));
            float boardNumber=floor((abs(p.x)-1.146)/.048);
            // Continuous vertical fibres follow each board around its edge.
            float cut=noise(vec2(boardNumber,step(0.,p.x)));
            float trace=(abs(p.x)+.43*p.z)*344.+cut*93.+.38*sin(3.1*p.y+cut*21.);
            float line=(.054*sin(trace)+.035*sin(2.71*trace))*(1.-smoothstep(.001,.006,pixelWidth));
            vec3 albedo=vec3(.452,.293,.186)*(.93+.14*cut+line);
            float recess=(1.-.85*lip)*(.37+.63*max(0.,N.z));
            float falloff=exp(-17.*abs(p.y-1.986));
            float edge=pow(1.-min(1.,abs(dot(N,V))),4.);
            vec3 direct=lamp.rgb*lamp.w*(.18+1.55*min(1.,indirect.x))+.055;
            float grainResponse=(1.-.83*lip)*(.38+.62*max(0.,N.z)+.81*abs(N.x));
            room=albedo*albedo*direct*recess+bounce.rgb*grainResponse*(.054+.48*albedo);
            room+=albedo*albedo*pictureLight*recess;
            diffuseSpill=bounce.a*grainResponse*.31;
            if (hasPicture) {
                room+=edgeLight*recess*(.012+falloff*(.59+.36*edge)+albedo*.17);
            }
        }
        float lower=exp(-abs(p.y-.666)*32.)*step(p.z,-1.415);
        float reflection=max(transmitted,spillMask*min(.47,diffuseSpill+.22*lower+.086*min(1.,indirect.z)+.06*min(1.,indirect.w)));
        if(lookingGlass){room*=vec3(.89,.913,.893);}
        color=vec4(sqrt(room/(1.+room*.2))*(1.-reflection),1.-reflection);return;
    }
    if(m<16){
        vec2 tile=vec2(float(m-12),0.);
        vec2 local=uv;
        if(m==14)local.y=.134+.866*uv.y;
        a=texture(atlas,(tile+clamp(local,.003,.997))/vec2(3.,1.)).rgb;
        if(m==8||m==9||m==12||m==13||m==15)shine=.15;
        if(m==10) emission=lamp.w*tint*2.7;
    }
    if(m==35){float v=sin(uv.y*150.)*cos(uv.x*100.);a*=.94+.06*v;emission=.047*a;}
    if(m==30){a=texture(chassis,uv).rgb;shine=.06;}
    if(m==17||m==25){
        vec2 st=abs(N.y)>.6?p.xz:vec2(p.x+p.z,p.y);
        a*=board(st,N,shine);
        if(m==25){float joint=abs(fract(st.y*6.)-.5);a*=1.-.4*smoothstep(.475,.5,joint);}

    }
    if(m==32){
        float u=p.x+p.z;
        a*=.97+.044*pattern(vec2(u,p.y)*24.)+.035*noise(floor(vec2(u,p.y)*380.));
        if(base.r>base.g+.1){
            a*=board(vec2(p.y,u),N,shine);
            a*=1.-.6*smoothstep(.47,.50,abs(fract(u*5.)-.5));
        }
        // Crown and baseboard occlusion.
        a*=.64+.36*smoothstep(.04,.57,min(p.y,3.17-p.y));
    }
    if(m==18||m==24){
        vec2 f=(uv-.5)*2.;
        float thread=cos(uv.y*600.)*cos(uv.x*430.);
        a*=.83+.14*thread;
        if(m==18){float band=max(abs(f.x),abs(f.y));a*=.86+.16*cos(band*44.);if(band>.85&&band<.92)a=vec3(.73,.52,.34)*(.77+.2*thread);}
    }
    if(m==19){a=texture(printTex,uv).rgb;emission=a*a*.24;}
    if(m==21){a=texture(recordArt,uv).rgb;emission=a*a*.23;}
    if(m==31){
        vec2 d=uv-.5;float r=length(d);if(r>.5)discard;
        a=vec3(.071+.017*sin(r*670.)+.15*pow(abs(dot(normalize(d),vec2(.85,.527))),21.));
    }
    if(m==22){shine=.43;a*=.93+.07*noise(floor(uv*vec2(20.,460.)));}
    if(m==23)emission=tint*lamp.w*2.;
    if(m==27){
        float tick=step(.87,fract(uv.x*66.))*step(.32,uv.y);
        a=vec3(.12,.105,.09);
        emission=(.1+.64*tick)*lamp.rgb*(.12+lamp.w);
        emission+=vec3(1.,.18,.03)*step(abs(uv.x-.416),.005);
    }
    if(m==33){
        vec2 xy=vec2(fract(uv.x*2.)-.5,uv.y-1.07);
        float phi=atan(xy.x,-xy.y);
        float arc=step(.12,uv.y)*step(uv.y,.34)*step(.84,fract(phi*17.));
        float needle=step(abs(phi-(amplitude-.5)*.60-.04*step(.5,uv.x)),.013)*step(.19,uv.y);
        float mask=(1.-needle)*(1.-arc)*step(.02,fract(uv.x*2.));
        emission=lamp.rgb*mask*(.041+.85*lamp.w)*(.85-.42*uv.y);
        a=vec3(.31,.255,.166)*mask;
    }
    if(m==36){
        float grazing=pow(1.-abs(dot(V,N)),3.);
        a*=.83+.26*noise(floor(p.xy*420.));
        a+=vec3(.19,.052,.025)*grazing;
        shine=.012;
    }
    if(m==37) emission=base*vec3(1.,.75,.36)*(.18+3.8*lamp.w);
    if(m==38) {shine=.36;a*=.94+.06*noise(floor(uv*450.));}
    if(m==39) emission=a*(.23+lamp.w*1.9);
    if(m>=40&&m<52){
        int tile=m-40;
        a=texture(hardware,(vec2(float(tile%3),float(tile/3))+clamp(uv,.004,.996))/vec2(3.,4.)).rgb;
        emission=a*a*(.18+lamp.w*.55);shine=.12;
    }
    if(m==20 || m==26){
        if(m==26 && base.b<.5){
            vec2 q=max((abs(uv-.5)-vec2(.429,.407))/vec2(.071,.093),vec2(0.));
            if(dot(q,q)>1.){color=vec4(.039,.035,.033,1.);return;}
        }
        // One raster per field. Suppress frequencies beyond the local
        // Nyquist limit instead of changing the tube when the viewer moves.
        int rows=textureSize(decoder,0).y;
        float fields=rows==576||rows==288?288.:240.;
        float raster=lines&&m==26?1.:0.;
        // The spot broadens with the projected pixel footprint. Average
        // unresolved lines instead of producing a slow beat or moire.
        float footprint=fieldPitch*fields;
        float modulation=raster*(1.-smoothstep(.28,.51,footprint));
        float scan=beamUV.y*fields;
        float delta=fract(scan)-.5;
        float sigma2=.064+footprint*footprint/12.;
        float beam=exp(-.5*delta*delta/sigma2);
        float shade=(1.-.046*raster)*mix(1.,.60+.40*beam,modulation);
        vec2 phosphor=beamUV-vec2(0.,modulation*delta/fields);
        float fresnel=.043+.957*pow(1.-clamp(abs(dot(N,V)),0.,1.),5.);
        vec3 reflected=reflect(-V,N);
        float bulb=pow(max(0.,dot(reflected,normalize(source-p))),68.);
        float shadeLight=pow(max(0.,dot(reflected,normalize(overhead-p))),31.);
        float glint=min(.19,lamp.w*fresnel*(.10+1.68*bulb+.97*shadeLight));
        float rolloff=length((uv-.5)*vec2(1.52,1.35));
        float rimLight=pow(1.-clamp(abs(dot(N,V)),0.,1.),3.);
        float tube=1.-step(.5,abs(float(m)-26.));
        float border=tube*smoothstep(.69,1.04,rolloff);
        float veil=(.012+.048*border+.19*rimLight)*lamp.w*tube;
        float paneThrough=mix(1.,sqrt(glassThrough(abs(dot(N,V)))),tube);
        float transmission=(auditorium?feet.y:1.)*paneThrough*shade*(1.-glint)*(1.-.17*border-veil);
        vec2 pictureUV=(phosphor-.5)*rasterScale+.5;
        bool outside=any(greaterThan(abs(pictureUV-.5),vec2(.5)));
        bool heritage=m==26 && finishId==5 && base.b>.5;
        vec3 reflection=glint*lamp.rgb+veil*vec3(.86,.94,1.);
        if(heritage){
            // The original glass island follows the faceplate, never the
            // distorted beam, line pitch, film crop or decoder's UVs.
            vec3 coating=denSample(vec2(352.5,40.5),vec2(111.,83.),uv);
            // Box-correct the reflected eye ray to the Den probe. Use the
            // actual point on the crown, including cabinet rotation.
            vec3 wall=mix(vec3(-3.8,0.,-2.68),vec3(7.02,3.2,3.44),step(vec3(0.),reflected));
            vec3 t=abs(wall-p)/max(abs(reflected),vec3(.00001));
            vec3 ray=normalize(p+reflected*min(t.x,min(t.y,t.z))-vec3(-.12744,1.227,-1.743));
            vec2 angle=vec2(atan(ray.x,ray.z)*.15915494,-asin(clamp(ray.y,-1.,1.))*.31830989)+.5;
            float env=denSample(vec2(261.,196.5),vec2(246.,55.),angle).r;
            float reflectedLux=.22*env*env/max(.055,1.-env*env);
            vec3 house=lamp.w*(vec3(.27)+.73*tint);
            // The phosphor backing sees diffuse room light. The polished
            // surface above it preserves the contrast of lights and shade.
            float lip=max(abs(uv.x-.5),abs(uv.y-.5));
            float visible=1.-.60*smoothstep(.433,.511,lip);
            vec3 fill=vec3(.054)+.203*skylight+lamp.w*(.52+.10*tint);
            vec3 backing=coating*coating*fill*visible;
            vec3 reflectedRoom=house*(.015+8.5*reflectedLux)+.13*skylight;
            vec3 spec=fresnel*reflectedRoom;
            reflection=sqrt(backing+spec/(1.+spec))+lamp.rgb*glint;
        }
        if(outside){
            if(heritage){color=vec4(reflection,1.);return;}
            color=vec4(reflection+vec3(.012,.015,.014)*paneThrough,1.);return;
        }
        if(composite){
            // The browser composites a protected decoder underneath this
            // surface. Keep its reflected colour valid premultiplied alpha.
            float opacity=max(reflection.r,max(reflection.g,reflection.b));
            color=vec4(reflection,max(1.-transmission,opacity));return;
        }
        vec3 signal=hasPicture?texture(decoder,clamp(pictureUV,0.,1.)).rgb:vec3(.045,.061,.085);
        if(heritage){
            // Only the phosphor emits. Ambient return is additive in linear
            // light and is identical in an unscanned band and at video black.
            if(!hasPicture){color=vec4(reflection,1.);return;}
            vec3 emitted=signal*transmission;
            color=vec4(sqrt(emitted*emitted+reflection*reflection),1.);return;
        }
        color=vec4(signal*transmission+reflection,1.);return;
    }
    float floorAO=1.;
    if(m==17||m==24)floorAO*=.57+.43*smoothstep(.1,.79,p.y);
    if(m==17&&abs(N.y)<.05)floorAO*=.67+.33*smoothstep(0.,.17,abs(p.y-.679));
    // Localised soft light pools, a broad neutral key and low indirect fill.
    vec3 side=light(vec3(-1.25,2.21,-2.03),N,V,38.)+light(vec3(1.25,2.21,-2.03),N,V,38.)*.82;
    vec3 key=light(vec3(-.76,2.9,.56),N,V,54.)*3.1;
    vec3 l=side+key+light(vec3(-1.68,1.32,1.83),N,V,48.)*.75;
    vec3 bounce=vec3(.031,.04,.065)+lamp.w*vec3(.17,.13,.095);
    vec3 incident=bounce+lamp.w*(.22+tint)*l.x*1.44;

    if(!auditorium){
        // Amber sconce pools on plaster and a sheen along polished edges.
        vec2 offset=vec2(abs(p.x)-1.25,p.y-2.14);
        float pool=blob(offset*vec2(3.,2.))*smoothstep(1.76,2.49,-p.z);
        incident+=tint*lamp.w*pool*2.8;
        float rim=pow(1.-clamp(abs(dot(V,N)),0.,1.),4.);
        incident+=shine*rim*lamp.w*vec3(.8,.61,.43);
    }else{
        float lampDistance=abs(fract((p.z+1.98)/1.02+.5)-.5);
        float glow=blob(vec2(lampDistance*5.,(p.y-1.78)*1.8))*smoothstep(2.24,2.97,abs(p.x));
        float curtain=blob(vec2((abs(p.x)-2.42)*4.,(p.y-.26)*1.18))*smoothstep(1.88,2.16,-p.z);
        float cove=blob(vec2((p.y-3.08)*12.,0.));
        incident=vec3(.055,.048,.06)+lamp.w*vec3(.30,.19,.15)*(.42+.8*max(0.,N.y));
        incident+=tint*(.05+lamp.w)*(glow*1.3+curtain*2.2+cove*1.5);
        if(hasPicture && m==36){
            vec3 reflected=diffuser(1.,p.x*.2+.5);
            incident+=reflected*(.26+.48*max(0.,N.y-N.z));
        }
    }
    float lipGlow=0.;
    // The inner lip sees the nearby phosphor through the edge of the glass.
    // Measure from the face in cabinet space, including the asymmetric bezel.
    if (cabinet && (hasPicture || composite) && led && phosphor[1].w>0.) {
        vec3 d=p-vec3(0.,.722,cabinetZ());
        vec3 local=vec3(cs*d.x-sn*d.z,d.y,sn*d.x+cs*d.z)-panelBox.xyz;
        vec2 size=vec2(panelBox.w,-panelBox.w*aperture.x/aperture.y);
        vec2 outside=max(abs(local.xy)-size*.5,vec2(0.));
        float gap=length(vec3(outside,.74*local.z));
        if (gap<.146) {
            vec2 uvEdge=clamp(.5+local.xy*vec2(1.,-1.)/size,vec2(.035),vec2(.965));
            vec2 normal2=vec2(cs*N.x-sn*N.z,N.y);
            float inward=clamp(-dot(normal2,local.xy)/max(.001,length(local.xy)),0.,1.);
            float scatter=(1.-smoothstep(.035,.146,gap))/(1.+1500.*gap*gap);
            vec3 tinting=(.014+.16*inward+.18*a*a)*scatter;
            if (hasPicture) {
                emission+=amplitude*rimLight(uvEdge)*tinting;
            }else{
                lipGlow=min(.39,sqrt(amplitude*dot(tinting,vec3(.333))));
            }
        }
    }else if(cabinet && hasPicture && led && !auditorium && m!=30){
        vec3 rim=diffuser(1.,.5+p.x/max(.1,panelBox.w));
        float polish=m==22?.059:.01;
        float reflected=pow(1.-min(1.,abs(dot(N,V))),2.);
        emission+=rim*(polish*(.18+.82*reflected))*amplitude;
        incident+=amplitude*vec3(.082,.074,.066);
    }
    float occlusion=max(.035,floorAO);
    vec3 linear=(a*a*incident+shine*l.y*lamp.w*tint)*occlusion+emission;
    color=vec4(sqrt(linear/(1.+.37*linear))*(1.-lipGlow),1.-lipGlow);
}

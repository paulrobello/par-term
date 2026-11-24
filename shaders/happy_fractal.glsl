/*! par-term shader metadata
name: happy_fractal
author: null
description: null
version: 1.0.0
defaults:
  animation_speed: 0.5
  brightness: 0.1
  channel0: ''
  channel1: null
  channel2: null
  channel3: null
  cubemap: ''
  cubemap_enabled: false
  use_background_as_channel0: null
  uniforms:
    iBorder: false
    iDetail: 0.00029999999
    iGamma: 2.5
    iHappyFace: true
    iRaySteps: 80
    iSaturation: 0.65
    iShowOnlyEdges: false
    iWaves: true
*/

// "Happy Fractal" - based on "Fractal Cartoon" by Kali
// Modified: Nyan Cat replaced with happy face, music replaced with wave pattern
// Optimized for performance

// The animation repeats exactly every LOOP seconds of iTime (384*pi, about 20 minutes): every
// time-driven frequency is a whole number of cycles per LOOP and the camera's z travel per LOOP
// is a whole number of fractal periods (6), so iTime is folded into [0, LOOP) without a seam
// and f32 precision no longer decays with uptime. 2*pi/LOOP is exactly 1/192 rad/s.
const float LOOP = 1206.3715789784806;
#define LOOPED(w) (floor((w) * 192.0 + 0.5) / 192.0)
// Camera z travel per LOOP: 377 fractal periods (unfolded speed 1.875/s -> 2261.95).
const float Z_SCALE = 2262.0 / (1.875 * LOOP);
// Wave speed (unfolded 3 rad/s) chosen so the wave phase closes over LOOP after the z fold.
const float WAVE_W = (936.0 * 6.2831853071795865 - 2262.0) / LOOP;
const float SUN_W = 4524.0 * 0.4 / LOOP;   // unfolded 1.5, sun pattern period 0.4
const float FACE_W = 101.0 * 6.0 / LOOP;   // unfolded 0.5, face sweep period 6
float T = 0.0;          // mod(iTime, LOOP)
float wavePhase = 0.0;  // wave phase in the camera-local, z-folded frame
#define t (T*.5)

// control checkbox label="Show Only Edges"
uniform bool iShowOnlyEdges;
// control checkbox label="Happy Face"
uniform bool iHappyFace;
// control checkbox label="Waves"
uniform bool iWaves;
// control checkbox label="Border"
uniform bool iBorder;
// control int min=1 max=160 step=1 label="Ray Steps"
uniform int iRaySteps;
// control slider min=0.2 max=3 step=0.01 label="Gamma"
uniform float iGamma;
// control slider min=0 max=1 step=0.01 label="Saturation"
uniform float iSaturation;
// control slider min=0.0001 max=0.01 step=0.0001 scale=log label="Detail"
uniform float iDetail;

const vec3 origin=vec3(-1.,.7,0.);
const mat2 ROT35 = mat2(0.81915, 0.57358, -0.57358, 0.81915); // precomputed rot(radians(35))
const int MAX_RAY_STEPS = 160;
const float BRIGHTNESS = 1.2;
float det=0.0;

// Procedural wave pattern (simplified from 6 to 3 sine calls)
// time is the folded T; k scales every frequency, as the unfolded wavePattern(iTime * k) did.
float wavePattern(float time, float k) {
    float wave1 = sin(time * LOOPED(3.14159 * k)) * 0.15 + 0.15;
    float wave2 = sin(time * LOOPED(5.77 * k) + 1.618) * 0.1;
    float wave3 = sin(time * LOOPED(1.41 * k) + 0.577) * 0.12 + 0.08;
    return clamp(wave1 + wave2 + wave3, 0.0, 1.0);
}

// 2D rotation function
mat2 rot(float a) {
    float c = cos(a), s = sin(a);
    return mat2(c, s, -s, c);
}

// "Amazing Surface" fractal (uses precomputed ROT35)
vec4 formula(vec4 p) {
    p.xz = abs(p.xz+1.)-abs(p.xz-1.)-p.xz;
    p.y-=.25;
    p.xy*=ROT35;
    p=p*2./clamp(dot(p.xyz,p.xyz),.2,1.);
    return p;
}

// Distance function
float de(vec3 pos) {
    if (iWaves) {
        pos.y+=sin(pos.z-wavePhase)*.15; //waves!
    }
    float hid=0.;
    vec3 tpos=pos;
    tpos.z=abs(3.-mod(tpos.z,6.));
    vec4 p=vec4(tpos,1.);
    for (int i=0; i<4; i++) {p=formula(p);}
    float fr=(length(max(vec2(0.),p.yz-1.5))-1.)/p.w;
    float ro=max(abs(pos.x+1.)-.3,pos.y-.35);
          ro=max(ro,-max(abs(pos.x+1.)-.1,pos.y-.5));
    pos.z=abs(.25-mod(pos.z,.5));
          ro=max(ro,-max(abs(pos.z)-.2,pos.y-.3));
          ro=max(ro,-max(abs(pos.z)-.01,-pos.y+.32));
    float d=min(fr,ro);
    return d;
}

// Camera path
vec3 path(float ti) {
    ti*=1.5;
    vec3  p=vec3(sin(ti),(1.-sin(ti*2.))*.5,-ti*5.*Z_SCALE)*.5;
    return p;
}

// Calc normals, and here is edge detection, set to variable "edge"
float edge=0.;
vec3 normal(vec3 p) {
    vec3 e = vec3(0.0,det*5.,0.0);

    float d1=de(p-e.yxx),d2=de(p+e.yxx);
    float d3=de(p-e.xyx),d4=de(p+e.xyx);
    float d5=de(p-e.xxy),d6=de(p+e.xxy);
    float d=de(p);
    edge=abs(d-0.5*(d2+d1))+abs(d-0.5*(d4+d3))+abs(d-0.5*(d6+d5));
    edge=min(1.,pow(edge,.55)*15.);
    return normalize(vec3(d1-d2,d3-d4,d5-d6));
}

// Rainbow trail behind the happy face (optimized with step functions)
vec4 rainbow(vec2 p)
{
    float s = sin(p.x*7.0+t*70.0)*0.08;
    p.y = (p.y + s) * 1.1;

    // Early exit if past the face
    if (p.x > 0.0) return vec4(0.0);

    // Rainbow colors as constants
    const vec3 colors[6] = vec3[6](
        vec3(1.0, 0.169, 0.055),   // red
        vec3(1.0, 0.659, 0.024),   // orange
        vec3(1.0, 0.957, 0.0),     // yellow
        vec3(0.2, 0.918, 0.02),    // green
        vec3(0.031, 0.639, 1.0),   // blue
        vec3(0.478, 0.333, 1.0)    // purple
    );

    // Calculate which band we're in
    float band = p.y * 6.0;
    int idx = int(floor(band));

    vec4 c = vec4(0.0);
    if (idx >= 0 && idx < 6) {
        c = vec4(colors[idx], 1.0);
    }

    // Edge borders
    float edgeDist = min(abs(p.y), abs(p.y - 1.0));
    if (edgeDist < 0.05) c = vec4(0.0, 0.0, 0.0, 1.0);

    c.a *= 0.8 - min(0.8, abs(p.x * 0.08));
    c.rgb = mix(c.rgb, vec3(length(c.rgb)), 0.15);
    return c;
}

// Happy face function - replaces nyan cat (optimized)
vec4 happyFace(vec2 p)
{
    vec2 uv = p * 3.0;

    // Combined bounce + wobble animation
    uv += vec2(sin(T * 6.0) * 0.03, -sin(T * 8.0) * 0.05);

    vec4 color = vec4(0.0);
    float faceLen = length(uv);

    // Face background (yellow circle) - inline SDF
    float face = faceLen - 0.5;
    if (face < 0.0) {
        color = vec4((1.0 - faceLen * 0.3) * vec3(1.0, 0.85, 0.0), 1.0);
    }

    // Face outline
    if (abs(face) < 0.04) {
        color = vec4(0.8, 0.5, 0.0, 1.0);
    }

    // Eyes (both at once using symmetry)
    vec2 eyePos = abs(uv - vec2(0.0, 0.12)) - vec2(0.18, 0.0);
    eyePos.x = abs(eyePos.x); // mirror
    float eye = length(uv - vec2(sign(uv.x) * 0.18, 0.12)) - 0.08;
    if (eye < 0.0) {
        color = vec4(0.1, 0.1, 0.1, 1.0);
        // Eye shine
        vec2 shineOff = vec2(-0.02, 0.02);
        float shine = length(uv - vec2(sign(uv.x) * 0.18, 0.12) - shineOff) - 0.025;
        if (shine < 0.0) color = vec4(1.0);
    }

    // Smile - arc shape
    vec2 smilePos = uv - vec2(0.0, -0.05);
    float smileR = length(smilePos);
    if (smileR < 0.28 && smileR > 0.22 && smilePos.y < -0.05) {
        color = vec4(0.1, 0.1, 0.1, 1.0);
    }

    // Rosy cheeks (blush) - combined
    if (face < 0.0) {
        float waveIntensity = wavePattern(T, 1.0) * 0.3 + 0.5;
        vec2 cheekPos = abs(uv - vec2(0.0, -0.02)) - vec2(0.32, 0.0);
        float blush = length(uv - vec2(sign(uv.x) * 0.32, -0.02)) - 0.08;
        if (blush < 0.0) {
            float blushAlpha = (1.0 + blush / 0.08) * 0.5 * waveIntensity;
            color.rgb = mix(color.rgb, vec3(1.0, 0.4, 0.4), blushAlpha);
        }
    }

    return color;
}

// Raymarching and 2D graphics
vec3 raymarch(in vec3 from, in vec3 dir)
{
    edge=0.;
    vec3 p, norm;
    float d=100.;
    float totdist=0.;
    for (int i=0; i<MAX_RAY_STEPS; i++) {
        if (i >= iRaySteps) break;
        // Once a step misses this test nothing changes, so the remaining steps are no-ops.
        if (!(d>det && totdist<25.0)) break;
        p=from+totdist*dir;
        d=de(p);
        det=iDetail*exp(.13*totdist);
        totdist+=d;
    }
    vec3 col=vec3(0.);
    // Background pixels are overwritten with the sky below, so they skip the normal.
    bool hitSky = totdist>25.;
    if (!hitSky) {
        p-=(det-d)*dir;
        norm=normal(p);
        if (iShowOnlyEdges) {
            col=1.-vec3(edge); // show wireframe version
        } else {
            col=(1.-abs(norm))*max(0.,1.-edge*.8); // set normal as color with dark edges
        }
    }
    totdist=clamp(totdist,0.,26.);
    dir.y-=.02;

    // Use wave pattern instead of music texture for sun size
    float waveValue = wavePattern(T, 0.5);
    float sunsize=7.-waveValue*5.; // responsive sun size based on waves

    float an=atan(dir.x,dir.y)+T*SUN_W; // angle for drawing and rotating sun
    float s=pow(clamp(1.0-length(dir.xy)*sunsize-abs(.2-mod(an,.4)),0.,1.),.1); // sun
    float sb=pow(clamp(1.0-length(dir.xy)*(sunsize-.2)-abs(.2-mod(an,.4)),0.,1.),.1); // sun border
    float sg=pow(clamp(1.0-length(dir.xy)*(sunsize-4.5)-.5*abs(.2-mod(an,.4)),0.,1.),3.); // sun rays
    float y=mix(.45,1.2,pow(smoothstep(0.,1.,.75-dir.y),2.))*(1.-sb*.5); // gradient sky

    // set up background with sky and sun
    vec3 backg=vec3(0.5,0.,1.)*((1.-s)*(1.-sg)*y+(1.-sb)*sg*vec3(1.,.8,0.15)*3.);
         backg+=vec3(1.,.9,.1)*s;
         backg=max(backg,sg*vec3(1.,.9,.5));

    col=mix(vec3(1.,.9,.3),col,exp(-.004*totdist*totdist));// distant fading to sun color
    if (totdist>25.) col=backg; // hit background
    col=pow(col,vec3(iGamma))*BRIGHTNESS;
    col=mix(vec3(length(col)),col,iSaturation);
    if (iShowOnlyEdges) {
        col=1.-vec3(length(col));
    } else {
        col*=vec3(1.,.9,.85);
        if (iHappyFace) {
            dir.yx*=rot(dir.x);
            vec2 facePos=(dir.xy+vec2(-3.+mod(-T*FACE_W,6.),-.27));
            vec4 face=happyFace(facePos*3. + vec2(0., -0.05));  // 50% bigger, shifted up relative to rainbow
            vec4 rain=rainbow(facePos*10.+vec2(.3,.25));  // moved closer to face
            if (totdist>8.) col=mix(col,max(vec3(.2),rain.xyz),rain.a*.9);
            if (totdist>8.) col=mix(col,max(vec3(.2),face.xyz),face.a*.9);
        }
    }
    return col;
}

// get camera position
vec3 move(inout vec3 dir) {
    vec3 go=path(t);
    vec3 adv=path(t+.7);
    // Fold the camera into one fractal z period; the wave phase absorbs the folded offset.
    float zoff=6.*floor(go.z/6.);
    go.z-=zoff;
    adv.z-=zoff;
    wavePhase=mod(WAVE_W*T-zoff,6.2831853);
    float hd=de(adv);
    vec3 advec=normalize(adv-go);
    float an=adv.x-go.x; an*=min(1.,abs(adv.z-go.z))*sign(adv.z-go.z)*.7;
    dir.xy*=mat2(cos(an),sin(an),-sin(an),cos(an));
    an=advec.y*1.7;
    dir.yz*=mat2(cos(an),sin(an),-sin(an),cos(an));
    an=atan(advec.x,advec.z);
    dir.xz*=mat2(cos(an),sin(an),-sin(an),cos(an));
    return go;
}

void mainImage( out vec4 fragColor, in vec2 fragCoord )
{
    T = mod(iTime, LOOP);
    vec2 uv = fragCoord.xy / iResolution.xy*2.-1.;
    vec2 oriuv=uv;
    uv.y*=iResolution.y/iResolution.x;
    float fov=.9-max(0.,.7-iTime*.3);
    vec3 dir=normalize(vec3(uv*fov,1.));
    dir.yz*=rot(-0.05);
    vec3 from=origin+move(dir);
    vec3 color=raymarch(from,dir);
    if (iBorder) {
        color=mix(vec3(0.),color,pow(max(0.,.95-length(oriuv*oriuv*oriuv*vec2(1.05,1.1))),.3));
    }
    fragColor = vec4(color*0.5,1.);
}

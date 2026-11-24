/*! par-term shader metadata
name: universe-within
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
  cubemap: textures/cubemaps/env-outside
  cubemap_enabled: false
  use_background_as_channel0: null
  uniforms:
    iColorCycle: 0.0
    iDriftSpeed: 0.099999994
    iGlowStrength: 1.0
    iLayerScale: 1.0
    iLineCore: 0.010000001
    iLineWidth: 0.040000003
    iNetworkSpeed: 1.0
    iPulseSharpness: 20.0
    iSparkleStrength: 1.0
    iTint: '#ffffff'
    iVignetteStrength: 1.0
*/

// The Universe Within - by Martijn Steinrucken aka BigWings 2018
// Email:countfrolic@gmail.com Twitter:@The_ArtOfCode
// License Creative Commons Attribution-NonCommercial-ShareAlike 3.0 Unported License.
//
// After listening to an interview with Michael Pollan on the Joe Rogan
// podcast I got interested in mystic experiences that people seem to
// have when using certain psycoactive substances.
//
// For best results, watch fullscreen, with music, in a dark room.
//
// I had an unused 'blockchain effect' lying around and used it as
// a base for this effect. Uncomment the SIMPLE define to see where
// this came from.
//
// Use the mouse to get some 3d parallax.
//
// Music - Terrence McKenna Mashup - Jason Burruss Remixes
// https://soundcloud.com/jason-burruss-remixes/terrence-mckenna-mashup
//
// YouTube video of this effect:
// https://youtu.be/GAhu4ngQa48
//
// YouTube Tutorial for this effect:
// https://youtu.be/3CycKKJiwis
// copied from https://www.shadertoy.com/view/lscczl

// control color label="Tint"
uniform vec3 iTint;
// control slider min=0 max=0.5 step=0.01 label="Drift Speed"
uniform float iDriftSpeed;
// control slider min=0 max=4 step=0.01 label="Network Speed"
uniform float iNetworkSpeed;
// control slider min=0.25 max=3 step=0.01 label="Layer Scale"
uniform float iLayerScale;
// control slider min=0.005 max=0.1 step=0.001 label="Line Width"
uniform float iLineWidth;
// control slider min=0.002 max=0.04 step=0.001 label="Line Core"
uniform float iLineCore;
// control slider min=0 max=4 step=0.01 label="Sparkle Strength"
uniform float iSparkleStrength;
// control slider min=2 max=60 step=0.5 label="Pulse Sharpness"
uniform float iPulseSharpness;
// control slider min=0 max=3 step=0.01 label="Color Cycle"
uniform float iColorCycle;
// control slider min=0 max=3 step=0.01 label="Glow Strength"
uniform float iGlowStrength;
// control slider min=0 max=2 step=0.01 label="Vignette Strength"
uniform float iVignetteStrength;

#define S(a, b, t) smoothstep(a, b, t)
#define NUM_LAYERS 4.0

float N21(vec2 p) {
    vec3 a = fract(vec3(p.xyx) * vec3(213.897, 653.453, 253.098));
    a += dot(a, a.yzx + 79.76);
    return fract((a.x + a.y) * a.z);
}

vec2 GetPos(vec2 id, vec2 offs, float t) {
    float n = N21(id+offs);
    float n1 = fract(n*10.);
    float n2 = fract(n*100.);
    float a = t+n;
    return offs + vec2(sin(a*n1), cos(a*n2))*.4;
}

float df_line(in vec2 a, in vec2 b, in vec2 p)
{
    vec2 pa = p - a, ba = b - a;
    // a == b (the p[4] self-line) would be 0/0: the guard keeps h at 0, so d = |p - a|.
    float h = clamp(dot(pa,ba) / max(dot(ba,ba), 1e-8), 0., 1.);
    return length(pa - ba * h);
}

float line(vec2 a, vec2 b, vec2 uv) {
    float r1 = max(iLineWidth, iLineCore + 0.001);
    float r2 = iLineCore;

    float d = df_line(a, b, uv);
    float d2 = length(a-b);
    float fade = S(1.5, .5, d2);

    fade += S(.05, .02, abs(d2-.75));
    return S(r1, r2, d)*fade;
}

float NetLayer(vec2 st, float n, float t) {
    vec2 id = floor(st)+n;

    st = fract(st)-.5;

    vec2 p[9];
    int i=0;
    for(float y=-1.; y<=1.; y++) {
        for(float x=-1.; x<=1.; x++) {
            p[i++] = GetPos(id, vec2(x,y), t);
        }
    }

    float m = 0.;
    float sparkle = 0.;

    for(int i=0; i<9; i++) {
        m += line(p[4], p[i], st);

        float d = length(st-p[i]);

        float s = (.005/(d*d));
        s *= S(1., .7, d);
        float pulse = sin((fract(p[i].x)+fract(p[i].y)+t)*5.)*.4+.6;
        pulse = pow(pulse, iPulseSharpness);

        s *= pulse * iSparkleStrength;
        sparkle += s;
    }

    m += line(p[1], p[3], st);
    m += line(p[1], p[5], st);
    m += line(p[7], p[5], st);
    m += line(p[7], p[3], st);

    float sPhase = (sin(t+n)+sin(t*.1))*.25+.5;
    sPhase += pow(sin(t*.1)*.5+.5, 50.)*5.;
    m += sparkle*sPhase;

    return m;
}

void mainImage(out vec4 fragColor, in vec2 fragCoord)
{
    vec2 uv = (fragCoord - iResolution.xy * 0.5) / iResolution.y;
    uv.y = -uv.y; // the network layout and rotation were tuned with +uv.y pointing down the screen

    float t = iTime * iDriftSpeed;
    float s = sin(t);
    float c = cos(t);
    mat2 rot = mat2(c, -s, s, c);
    vec2 st = uv * rot;

    float m = 0.0;
    for (float i = 0.0; i < 1.0; i += 1.0 / NUM_LAYERS) {
        float z = fract(t + i);
        float size = mix(15.0, 1.0, z) * iLayerScale;
        float fade = S(0.0, 0.6, z) * S(1.0, 0.8, z);
        m += fade * NetLayer(st * size, i, iTime * iNetworkSpeed);
    }

    vec3 animatedCol = vec3(
        sin(t),
        cos(t * 0.4),
        -sin(t * 0.24)
    ) * 0.4 + 0.6;
    vec3 baseCol = mix(iTint, iTint * animatedCol, iColorCycle);
    vec3 col = baseCol * m * iGlowStrength;

    // Vignette (the upstream 230 s music-sync fade to black is dropped: a background must not blank out)
    col *= mix(1.0, 1.0 - dot(uv, uv), iVignetteStrength);

    fragColor = vec4(col, 1.0);
}

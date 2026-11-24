/*! par-term shader metadata
name: fireworks
author: null
description: null
version: 1.0.0
defaults:
  animation_speed: 0.5
  channel0: ''
  channel1: null
  channel2: null
  channel3: null
  cubemap: ''
  cubemap_enabled: false
  use_background_as_channel0: null
  uniforms:
    color_shift_speed: 1.0
    num_explosions: 3
    num_particles: 42
    rainbow_shift: false
*/

// This Ghostty shader is a port of https://www.shadertoy.com/view/lscGRl

// "Fireworks" by Martijn Steinrucken aka BigWings - 2015
// License Creative Commons Attribution-NonCommercial-ShareAlike 3.0 Unported License.
// Email:countfrolic@gmail.com Twitter:@The_ArtOfCode

#define PI 3.141592653589793238
#define TWOPI 6.283185307179586
#define S(x,y,z) smoothstep(x,y,z)
#define B(x,y,z,w) S(x-z, x+z, w)*S(y+z, y-z, w)
#define saturate(x) clamp(x,0.,1.)

// control int min=1 max=8 step=1 label="Explosions"
uniform int num_explosions;
// control int min=1 max=128 step=1 label="Particles"
uniform int num_particles;
// control checkbox label="Rainbow Shift"
uniform bool rainbow_shift;
// control slider min=0 max=4 step=0.01 label="Color Shift Speed"
uniform float color_shift_speed;

// Noise functions by Dave Hoskins
#define MOD3 vec3(.1031,.11369,.13787)
vec3 hash31(float p) {
    vec3 p3 = fract(vec3(p) * MOD3);
    p3 += dot(p3, p3.yzx + 19.19);
    return fract(vec3((p3.x + p3.y) * p3.z, (p3.x + p3.z) * p3.y, (p3.y + p3.z) * p3.x));
}
float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * MOD3);
    p3 += dot(p3, p3.yzx + 19.19);
    return fract((p3.x + p3.y) * p3.z);
}

float circ(vec2 uv, vec2 pos, float size) {
    uv -= pos;

    size *= size;
    return S(size * 1.1, size, dot(uv, uv));
}

float light(vec2 uv, vec2 pos, float size) {
    uv -= pos;

    size *= size;
    return size / max(dot(uv, uv), 1e-10);
}

vec3 explosion(vec2 uv, vec2 p, float seed, float t) {
    vec3 col = vec3(0.);

    vec3 en = hash31(seed);
    vec3 baseCol = en;

    // Per-explosion values, the same for every particle.
    vec2 startP = p + vec2(0., t * t * .1);
    float pt = 1. - pow(t - 1., 2.);
    float baseSize = mix(.01, .005, S(0., .1, pt)) * S(1., .1, pt);
    float sparkleExp = pow(en.x, 3.) * 50.;
    float sparkleGate = B(en.x, en.y, en.z, t);

    for (int i = 0; i < num_particles; i++) {
        vec3 n = hash31(float(i)) - .5;

        vec2 endP = startP + normalize(n.xy) * n.z + vec2(0., t * .2);
        vec2 pos = mix(p, endP, pt);

        float sparkle = (sin((pt + n.z) * 21.) * .5 + .5);
        sparkle = pow(sparkle, sparkleExp) * mix(0.01, .01, en.y * n.y);

        //size += sparkle*B(.6, 1., .1, t);
        float size = baseSize + sparkle * sparkleGate;

        col += baseCol * light(uv, pos, size);
    }

    return col;
}

vec3 Rainbow(vec3 c) {
    float t = iTime * color_shift_speed;

    float avg = (c.r + c.g + c.b) / 3.;
    c = avg + (c - avg) * sin(vec3(0., .333, .666) + t);

    c += sin(vec3(.4, .3, .3) * t + vec3(1.1244, 3.43215, 6.435)) * vec3(.4, .1, .5);

    return c;
}

void mainImage(out vec4 fragColor, in vec2 fragCoord)
{
    // uv.y is 0 at the top edge and 1 at the bottom (the scene was tuned for this).
    vec2 uv = vec2(fragCoord.x / iResolution.x, 1.0 - fragCoord.y / iResolution.y);
    uv.x -= .5;
    uv.x *= iResolution.x / iResolution.y;

    float n = hash12(uv + 10.);
    float t = iTime * .5;

    vec3 c = vec3(0.);

    for (int i = 0; i < num_explosions; i++) {
        float et = t + float(i) * 1234.45235;
        float id = floor(et);
        et -= id;

        vec2 p = hash31(id).xy;
        p.x -= .5;
        p.x *= 1.6;
        c += explosion(uv, p, id, et);
    }
    fragColor = vec4(saturate(rainbow_shift ? Rainbow(c) : c), 1.0);
}

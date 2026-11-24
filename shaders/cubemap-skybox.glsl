/*! par-term shader metadata
name: cubemap-skybox
author: null
description: null
version: 1.0.0
defaults:
  animation_speed: 0.2
  channel0: null
  channel1: null
  channel2: null
  channel3: null
  cubemap: textures/cubemaps/env-outside
  cubemap_enabled: null
  use_background_as_channel0: null
*/

// Cubemap Skybox Shader
// Demonstrates environment mapping with animated rotation
// Uses iCubemap for sampling a 6-face cubemap texture

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    // Normalized coordinates (-1 to 1)
    vec2 uv = (fragCoord - 0.5 * iResolution.xy) / min(iResolution.x, iResolution.y);

    // Create a ray direction from the camera, looking down -Z (screen-up is world +Y)
    vec3 rayDir = normalize(vec3(uv.x, uv.y, -1.0));

    // Rotate the view over time for animation
    float angle = iTime * 0.2; // Slow rotation
    float c = cos(angle);
    float s = sin(angle);

    // Rotate around Y axis
    rayDir = vec3(
        rayDir.x * c - rayDir.z * s,
        rayDir.y,
        rayDir.x * s + rayDir.z * c
    );

    // Sample the cubemap
    vec4 skyColor = texture(iCubemap, rayDir);

    // The bundled faces are LDR and shaders get no HDR signal, so output them
    // directly. For an .hdr cubemap, tonemap instead: c / (c + 1.0).
    fragColor = vec4(skyColor.rgb, 1.0);
}

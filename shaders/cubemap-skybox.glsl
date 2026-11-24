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

    // Create a ray direction from the camera
    // We're looking down -Z; screen-up maps to world -Y because the cubemap
    // loader swaps the py/ny faces (cubemap.rs FACE_SUFFIXES), putting the sky at -Y
    vec3 rayDir = normalize(vec3(uv.x, -uv.y, -1.0));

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

    // HDR tone mapping (Reinhard) for HDR cubemaps
    vec3 tonemapped = skyColor.rgb / (skyColor.rgb + vec3(1.0));

    // Optional: Apply gamma correction if needed
    // tonemapped = pow(tonemapped, vec3(1.0 / 2.2));

    fragColor = vec4(tonemapped, 1.0);
}

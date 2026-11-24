/*! par-term shader metadata
name: cubemap-test
author: null
description: null
version: 1.0.0
defaults:
  animation_speed: 0.5
  full_content: false
  channel0: ''
  channel1: null
  channel2: null
  channel3: null
  cubemap: textures/cubemaps/env-outside
  cubemap_enabled: null
  use_background_as_channel0: null
*/

// Cubemap Test Shader
// Simple skybox with rotating view to test cubemap functionality

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.xy;

    // Convert screen coords to normalized device coords (-1 to 1)
    vec2 ndc = (fragCoord - 0.5 * iResolution.xy) / min(iResolution.x, iResolution.y);

    // Create ray direction from screen position
    // Looking into -Z with slight perspective (screen-up is world +Y)
    vec3 rayDir = normalize(vec3(ndc.x, ndc.y, -1.0));

    // Pitch in camera space first so dragging up looks up at every yaw.
    // Pitch controlled by mouse Y position (iMouse is y-up: higher looks up)
    float pitch = (iMouse.y / iResolution.y - 0.5) * 1.5;
    float cp = cos(pitch);
    float sp = sin(pitch);
    rayDir = vec3(
        rayDir.x,
        rayDir.y * cp - rayDir.z * sp,
        rayDir.y * sp + rayDir.z * cp
    );

    // Rotate the view over time
    float angle = iTime * 0.3;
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

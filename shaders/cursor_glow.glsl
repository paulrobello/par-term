// Cursor Glow Effect - Creates a soft glow around the cursor position
// Radius and intensity come from the cursor_shader_glow_radius and
// cursor_shader_glow_intensity settings (iCursorGlowRadius, iCursorGlowIntensity)
// The glow colour is cursor_shader_color (iCursorShaderColor) when it is set away
// from its default white, and the terminal cursor colour (iCurrentCursorColor) otherwise

// cursor_shader_color defaults to white; left there it means "use the cursor colour".
float usesCursorColor() {
    return step(0.999, iCursorShaderColor.r) * step(0.999, iCursorShaderColor.g) * step(0.999, iCursorShaderColor.b);
}

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.xy;

    // Sample the terminal content
    vec4 terminalColor = texture(iChannel4, uv);

    // Get cursor center position (xy is the cursor rect's top-left corner, y-up:
    // step half a rect right and half a rect down)
    vec2 cursorCenter = iCurrentCursor.xy + vec2(iCurrentCursor.z, -iCurrentCursor.w) * 0.5;

    // Calculate distance from cursor
    float dist = distance(fragCoord, cursorCenter);

    // Create smooth falloff glow
    float glow = 1.0 - smoothstep(0.0, max(iCursorGlowRadius, 1.0), dist);
    glow = pow(glow, 2.0) * iCursorGlowIntensity;

    vec3 glowColor = mix(iCursorShaderColor.rgb, iCurrentCursorColor.rgb, usesCursorColor());

    // Blend glow with terminal content
    vec3 finalColor = terminalColor.rgb + glowColor * glow;

    fragColor = vec4(finalColor, terminalColor.a);
}

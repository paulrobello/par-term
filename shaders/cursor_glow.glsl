// Cursor Glow Effect - Creates a soft glow around the cursor position
// Radius and intensity come from the cursor_shader_glow_radius and
// cursor_shader_glow_intensity settings (iCursorGlowRadius, iCursorGlowIntensity)
// GLOW_COLOR uses iCurrentCursorColor uniform - assigned in mainImage()

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.xy;

    // Sample the terminal content
    vec4 terminalColor = texture(iChannel4, uv);

    // Get cursor center position (xy is the cell's top-left corner, y-up:
    // step half a cell right and half a cell down)
    vec2 cursorCenter = iCurrentCursor.xy + vec2(iCurrentCursor.z, -iCurrentCursor.w) * 0.5;

    // Calculate distance from cursor
    float dist = distance(fragCoord, cursorCenter);

    // Create smooth falloff glow
    float glow = 1.0 - smoothstep(0.0, max(iCursorGlowRadius, 1.0), dist);
    glow = pow(glow, 2.0) * iCursorGlowIntensity;

    // Blend glow with terminal content
    vec3 finalColor = terminalColor.rgb + iCurrentCursorColor.rgb * glow;

    fragColor = vec4(finalColor, terminalColor.a);
}

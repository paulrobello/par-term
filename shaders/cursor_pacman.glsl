/*! par-term shader metadata
name: cursor_pacman
author: null
description: null
version: 1.0.0
defaults:
  animation_speed: null
  brightness: null
  channel0: null
  channel1: null
  channel2: null
  channel3: null
  cubemap: null
  cubemap_enabled: null
  use_background_as_channel0: null
  hides_cursor: true
  glow_radius: null
  glow_intensity: null
  trail_duration: null
  cursor_color: null
*/

// Pac-Man Cursor Shader
// Draws a Pac-Man at the cursor position that faces left or right
// based on cursor movement direction. Defaults to facing right.
//
// Usage: Set in config.yaml:
//   cursor_shader: "cursor_pacman.glsl"
//   cursor_shader_enabled: true
//   cursor_shader_animation: true
//   cursor_shader_hides_cursor: true  # Recommended: hides default cursor

// Signed distance function for a circle
float sdCircle(vec2 p, float r) {
    return length(p) - r;
}

// Pac-Man SDF: circle with a wedge cut out for the mouth
float sdPacman(vec2 p, float r, float mouthAngle, bool facingRight) {
    // Flip horizontally if facing left
    if (!facingRight) {
        p.x = -p.x;
    }

    // Distance to the circle
    float dCircle = length(p) - r;

    // Check if point is in the mouth wedge angular region
    float angle = atan(p.y, p.x);
    bool inMouthAngle = abs(angle) < mouthAngle && p.x > 0.0;

    if (!inMouthAngle) {
        // Not in mouth region - just return circle distance
        return dCircle;
    }

    // We're in the angular region of the mouth
    // Calculate mouth geometry
    float c = cos(mouthAngle);
    float s = sin(mouthAngle);

    // Lip corner positions (where mouth meets circle)
    vec2 upperLip = vec2(r * c, r * s);
    vec2 lowerLip = vec2(r * c, -r * s);

    // Distance to lip corners
    float dUpperLip = length(p - upperLip);
    float dLowerLip = length(p - lowerLip);
    float dLipCorner = min(dUpperLip, dLowerLip);

    if (dCircle > 0.0) {
        // Outside the circle in the mouth area - completely outside Pac-Man
        // Return large distance to prevent any drawing
        return r * 2.0;
    }

    // Inside the circle AND in the mouth wedge
    // Distance to upper mouth line
    float dUpperLine = p.x * s - p.y * c;
    // Distance to lower mouth line
    float dLowerLine = p.x * s + p.y * c;
    // Nearest mouth edge
    float dMouthEdge = min(dUpperLine, dLowerLine);

    // Return distance to nearest mouth edge only (not the back of circle!)
    return dMouthEdge;
}

// Eye position helper
vec2 getEyePos(float r, bool facingRight) {
    float eyeX = r * 0.3;
    float eyeY = r * 0.4;
    if (!facingRight) {
        eyeX = -eyeX;
    }
    return vec2(eyeX, eyeY);
}

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    // Sample the terminal content
    vec2 uv = fragCoord / iResolution.xy;
    vec4 terminal = texture(iChannel4, uv);

    // Get cursor info
    vec2 cursorPos = iCurrentCursor.xy;
    // Bar and underline cursors are thin in one axis; size Pac-Man from their whole cell
    // (cells are about twice as tall as wide). xy is the cursor rect's top-left corner,
    // and an underline is a strip on the cell's bottom edge, so climb back to the
    // estimated cell top.
    vec2 cursorSize = iCurrentCursor.zw;
    if (cursorSize.x < cursorSize.y * 0.25) cursorSize.x = cursorSize.y * 0.5;
    if (cursorSize.y < cursorSize.x * 0.5) {
        cursorPos.y += cursorSize.x * 2.0 - cursorSize.y;
        cursorSize.y = cursorSize.x * 2.0;
    }
    vec2 prevCursorPos = iPreviousCursor.xy;

    // Calculate cursor center (cursor pos is the top-left corner, y-up: the rect spans y-h..y)
    vec2 cursorCenter = cursorPos + vec2(cursorSize.x, -cursorSize.y) * 0.5;

    // Determine facing direction based on movement
    float dx = cursorPos.x - prevCursorPos.x;

    // Use movement direction if there's significant movement
    bool facingRight = true;
    float moveDist = length(cursorPos - prevCursorPos);
    if (moveDist > 1.0) {
        facingRight = (dx >= 0.0);
    }

    // Pac-Man parameters - fit within cell width
    float pacmanRadius = cursorSize.x * 0.45;

    // Animated mouth angle (chomping animation)
    float mouthSpeed = 8.0;
    float mouthAngle = 0.15 + 0.35 * abs(sin(iTime * mouthSpeed));

    // Position relative to cursor center (y-up, matching the SDF's +y = up)
    vec2 p = fragCoord - cursorCenter;

    // Stretch vertically to make Pac-Man taller (ellipse)
    float heightScale = 1.5;
    p.y /= heightScale;

    // Body alpha is zero once d >= aa (2 px), and d >= length(p) - r there; the eye
    // lies inside the body. 1 px of slack covers rounding.
    float reach = pacmanRadius + 3.0;
    if (dot(p, p) > reach * reach) {
        fragColor = terminal;
        return;
    }

    // Calculate distance to Pac-Man
    float d = sdPacman(p, pacmanRadius, mouthAngle, facingRight);

    // Eye
    vec2 eyePos = getEyePos(pacmanRadius, facingRight);
    float eyeRadius = pacmanRadius * 0.15;
    float eyeDist = length(p - eyePos) - eyeRadius;

    // Get cursor color from cursor uniform
    vec3 pacmanColor = iCurrentCursorColor.rgb;
    float cursorOpacity = iCurrentCursorColor.a;

    // Start with terminal content
    vec4 result = terminal;

    // Only draw if cursor is visible (has opacity)
    if (cursorOpacity > 0.01) {
        // Anti-aliased edge
        float aa = 2.0;

        // Draw Pac-Man body - solid color, semi-transparent to show text
        if (d < aa) {
            float bodyAlpha = 1.0 - smoothstep(-aa, aa, d);
            bodyAlpha *= cursorOpacity * 0.6;  // More transparent to show text
            result = mix(result, vec4(pacmanColor, 1.0), bodyAlpha);
        }

        // Draw eye - black
        if (d < 0.0 && eyeDist < aa) {
            float eyeAlpha = 1.0 - smoothstep(-aa, aa, eyeDist);
            eyeAlpha *= cursorOpacity;
            result = mix(result, vec4(0.0, 0.0, 0.0, 1.0), eyeAlpha);
        }
    }

    fragColor = result;
}

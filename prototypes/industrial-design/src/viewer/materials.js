// Turns the material table into three.js materials. The grain is worked out from the position on the part,
// so it needs no image files, has the right size in millimetres, and turns with the part.
import { Color, MeshPhysicalMaterial } from 'three'

const GRAIN = { none: 0, blast: 1, lathe: 2, brush: 3, soft: 4, rubber: 5 }

const shared = /* glsl */ `
  varying vec3 vPart; varying vec3 vRound; varying float vFlat; varying vec2 vPlan;
`
const noise = /* glsl */ `
  uniform float uGrain; uniform sampler2D uShade; uniform vec4 uShadeBox; uniform float uShadeOn;
  float hash3(vec3 p) { p = fract(p * 0.3183099 + vec3(0.71, 0.113, 0.419)); p *= 17.0; return fract(p.x * p.y * p.z * (p.x + p.y + p.z)); }
  float soft3(vec3 p) {
    vec3 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f);
    return mix(mix(mix(hash3(i), hash3(i + vec3(1,0,0)), f.x), mix(hash3(i + vec3(0,1,0)), hash3(i + vec3(1,1,0)), f.x), f.y),
               mix(mix(hash3(i + vec3(0,0,1)), hash3(i + vec3(1,0,1)), f.x), mix(hash3(i + vec3(0,1,1)), hash3(i + vec3(1,1,1)), f.x), f.y), f.z);
  }
  vec3 bumps(vec3 p, float size) { p /= size; float e = 0.35; float c = soft3(p); return vec3(soft3(p + vec3(e,0,0)) - c, soft3(p + vec3(0,e,0)) - c, soft3(p + vec3(0,0,e)) - c) / e; }
`

export function makeMaterial(spec, picture) {
  const m = new MeshPhysicalMaterial({ color: new Color(spec.color), metalness: spec.metal ?? 0, roughness: spec.rough ?? 0.5 })
  if (spec.coat) { m.clearcoat = spec.coat; m.clearcoatRoughness = spec.coatRough ?? 0.04 }
  if (spec.aniso) m.anisotropy = spec.aniso
  if (spec.sheen) { m.sheen = spec.sheen; m.sheenRoughness = 0.6; m.sheenColor = new Color(spec.color) }
  if (spec.glow) { m.emissive = new Color(spec.glow[0]); m.emissiveIntensity = 0 }
  if (spec.picture && picture) { m.emissive = new Color('#ffffff'); m.emissiveMap = picture; m.emissiveIntensity = 1 }
  m.userData.spec = spec
  const uniforms = { uGrain: { value: GRAIN[spec.grain ?? 'none'] }, uShade: { value: null }, uShadeBox: { value: [0, 0, 1, 1] }, uShadeOn: { value: 0 } }
  m.userData.uniforms = uniforms
  m.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, uniforms)
    shader.vertexShader = shader.vertexShader
      .replace('#include <common>', `#include <common>\n${shared}`)
      .replace('#include <begin_vertex>', '#include <begin_vertex>\n vPart = position; vRound = normalMatrix * vec3(position.x, 0.0, position.z); vFlat = abs(normal.y); vPlan = uv;')
    shader.fragmentShader = shader.fragmentShader
      .replace('#include <common>', `#include <common>\n${shared}\n${noise}`)
      .replace('#include <normal_fragment_maps>', /* glsl */ `#include <normal_fragment_maps>
        float pixel = max(length(dFdx(vPart)), length(dFdy(vPart)));
        if (uGrain > 0.5 && uGrain < 1.5) { float near = 1.0 - smoothstep(0.05, 0.2, pixel); if (near > 0.0) normal = normalize(normal + (viewMatrix * vec4(bumps(vPart, 0.16) * 0.10 + bumps(vPart, 0.4) * 0.03, 0.0)).xyz * near); }
        else if (uGrain > 3.5) { float near = 1.0 - smoothstep(0.05, 0.22, pixel); if (near > 0.0) normal = normalize(normal + (viewMatrix * vec4(bumps(vPart, uGrain > 4.5 ? 0.4 : 0.2) * (uGrain > 4.5 ? 0.12 : 0.06), 0.0)).xyz * near); }
        else if (uGrain > 1.5 && uGrain < 2.5) {
          float r = length(vPart.xz); float near = (1.0 - smoothstep(0.06, 0.26, pixel)) * smoothstep(0.6, 0.95, vFlat);
          float groove = sin(r * 15.7) + 0.6 * sin(r * 41.0 + 2.0 * sin(r * 3.1));
          normal = normalize(normal + normalize(vRound + vec3(1e-5)) * groove * 0.035 * near);
          #ifdef USE_ANISOTROPY
            vec3 outward = normalize(vRound + vec3(1e-5)); outward = normalize(outward - normal * dot(outward, normal));
            tbn[0] = outward; tbn[1] = normalize(cross(normal, outward));
          #endif
        }
        else if (uGrain > 2.5 && uGrain < 3.5) {
          float near = 1.0 - smoothstep(0.08, 0.4, pixel);
          float s = soft3(vec3(vPart.x * 0.05, vPart.y * 6.0, vPart.z * 6.0)) + 0.5 * soft3(vec3(vPart.x * 0.2, vPart.y * 14.0, vPart.z * 14.0)) - 0.75;
          normal = normalize(normal + (viewMatrix * vec4(0.0, 0.0, s * 0.14, 0.0)).xyz * near);
        }`)
      // Soft shade around every control. Reflections on metal can't be shadowed by a lamp, so we draw it.
      .replace('#include <opaque_fragment>', /* glsl */ `
        if (uShadeOn > 0.5) { vec2 at = (vPlan - uShadeBox.xy) / uShadeBox.zw + 0.5; float s = texture2D(uShade, vec2(at.x, 1.0 - at.y)).r; outgoingLight *= mix(1.0, s, smoothstep(0.4, 0.9, vFlat)); }
        #include <opaque_fragment>`)
  }
  return m
}

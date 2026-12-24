// Gives draw.py the pictures that steps.ts asks for. A second picture of step 4.5 is called 4.5b.
import { STEPS } from './steps.ts'
import { tall, wide } from './page.ts'
const all: Record<string, number> = {}; for (const s of STEPS) for (const [id, n] of s.take ?? []) all[id] = (all[id] ?? 0) + n
const cover = { id: 'cover', draw: { now: ['@wheel', 'K1', 'K2', 'K3', 'K4', 'K5', 'K6', 'K7', 'K8', 'K9', 'K10'], old: ['@shell', '@back', '@base', '@screen', '@field', '5'], quiet: ['@all'], view: [-28, 38], tall: 0.95 } }
console.log(JSON.stringify([cover, ...STEPS].flatMap((s: any) => [...(s.draw ? [{ id: s.id, draw: s.draw }] : []), ...(typeof s.also === 'object' ? [{ id: `${s.id}b`, draw: s.also }] : [])].map((d) => ({ ...d, high: s.id === 'cover' ? 200 : tall(s), wide: s.id === 'cover' ? 182 : wide(s), count: { ...all, ...Object.fromEntries(s.take ?? []) }, take: Object.fromEntries(s.take ?? []) })))))

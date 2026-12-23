// Bundles the viewer into one file. Used by the page and by the preview shots.
// `only`: ids of the directions to include. A direction that is half finished then can't break the preview of another one.
import { build } from 'esbuild'
const pick = (only) => ({ name: 'pick', setup(b) {
  b.onLoad({ filter: /designs\/index\.js$/ }, () => ({ contents: `${only.map((id, i) => `import d${i} from './${id}.js'`).join('\n')}\nexport default [${only.map((_, i) => `d${i}`)}]`, resolveDir: new URL('../src/designs', import.meta.url).pathname }))
} })
export const bundle = (entry, outfile, { minify = true, only } = {}) => build({ entryPoints: [entry], outfile, bundle: true, format: 'esm', minify, sourcemap: false, loader: { '.json': 'json' }, target: ['es2022', 'safari16.4'], logLevel: 'warning', legalComments: 'none', plugins: only ? [pick(only)] : [] })
/** The directions named on the command line, or all of them. */
export const load = async (ids) => (ids.length ? Promise.all(ids.map(async (id) => (await import(`../src/designs/${id}.js`)).default)) : (await import('../src/designs/index.js')).default)

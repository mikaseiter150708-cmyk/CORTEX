// Forms that are 3D by nature, on their own so the view can read them without loading the worker's
// module into the page: importing a value from viz.worker.ts ran its top level in the main thread
// too — it fetched and kept the 4 MB atlas samples there and took over `window.onmessage` (spec 20 §3.3).
import type { FormName } from './viz.worker'

/** Forms that are 3D by nature (2D flattens them); the rest are 2D (3D lifts them, 09 §3.7). */
export const NATIVE_3D: FormName[] = ['anatomy', 'ribbon', 'spheres', 'shells']

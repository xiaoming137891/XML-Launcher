import { getGlassEngine, type GlassEngine, type GlassPart } from '@/components/liquid-glass/engine';

type Stage = 'actions' | 'navigation' | 'dialog';
type Program = { gl: WebGL2RenderingContext; program: WebGLProgram; status: number };
type Batches = Record<Stage, Program[]>;
const batches = new WeakMap<GlassEngine, Promise<Batches>>();

// prepare() batches links in a microtask and exposes no completion promise.
// Collect the handles of just the initial batches. Keep the hook out of the
// render loop, and restore the API before returning to input or waiting on GPU.
async function start(engine: GlassEngine): Promise<Batches> {
  const proto = WebGL2RenderingContext.prototype;
  const link = proto.linkProgram;
  const result: Batches = { actions: [], navigation: [], dialog: [] };
  let batch = result.actions;
  function observe(this: WebGL2RenderingContext, program: WebGLProgram) {
    link.call(this, program);
    const ext = this.getExtension('KHR_parallel_shader_compile');
    batch.push({ gl: this, program, status: ext?.COMPLETION_STATUS_KHR ?? 0 });
  }
  async function submit(stage: Stage, parts: GlassPart[]) {
    batch = result[stage];
    engine.prepare(parts);
    await Promise.resolve();
  }
  try {
    proto.linkProgram = observe;
    // Keep the small button program independent of the much heavier lenses.
    await submit('actions', []);
    await submit('navigation', ['tab', 'lit']);
    await submit('dialog', ['frame', 'bend', 'pass']);
  } finally {
    if (proto.linkProgram === observe) proto.linkProgram = link;
  }
  return result;
}

export async function prepareGlass(stage: Stage, signal: AbortSignal) {
  const engine = getGlassEngine();
  if (!engine) return; // The kit has a CSS fallback when WebGL2 is unavailable.
  let task = batches.get(engine);
  if (!task) {
    task = start(engine);
    batches.set(engine, task);
  }
  const pending = (await task)[stage];
  const deadline = performance.now() + 60_000;
  while (pending.length && !signal.aborted) {
    const { gl, program, status } = pending[0];
    // Never issue a synchronous LINK_STATUS query on an interactive page.
    if (!status || gl.isContextLost()) throw new Error('Parallel glass rendering unavailable');
    if (gl.getProgramParameter(program, status)) {
      pending.shift();
      continue;
    }
    if (performance.now() >= deadline) throw new Error('Glass preparation timed out');
    await new Promise(resolve => window.setTimeout(resolve, 50));
  }
}

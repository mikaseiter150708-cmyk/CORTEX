// settle(): wait before a still until the page shows its true words (critic 8A X1: a shot caught the
// sidebar mid-scramble, "This list comes lX+L2="). It waits until the page says no text scrambles
// (`window.__cortexSettle`, app/src/lib/settle.ts), the fonts are loaded and two frames have passed.
// `js(expr)` evaluates an expression in the page and returns its value (each script has its own CDP
// helper). Throws when the page does not settle in time, so no garbled picture is ever saved.
// Not for film frames: a film shows the scramble on purpose and steps the clock itself. A still taken
// from a page in film mode (its clock stands until stepped) passes `step`, called while it waits.
export async function settle(js, { timeoutMs = 8000, quietMs = 120, step = null } = {}) {
  const t0 = Date.now();
  let calmSince = null;
  for (;;) {
    const s = await js(
      `(async () => { await document.fonts?.ready; await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))); const f = window.__cortexSettle; return f ? f().scrambling : -1 })()`,
    );
    // -1: a page without the hook (an older build, the launcher window before it loaded) — treat as calm
    const calm = s === 0 || s === -1;
    if (calm) {
      calmSince ??= Date.now();
      if (Date.now() - calmSince >= quietMs) return;
    } else {
      calmSince = null;
      if (step !== null) await step();
    }
    if (Date.now() - t0 > timeoutMs) throw new Error(`settle: ${s} texts still scrambling after ${timeoutMs} ms`);
    await new Promise((r) => setTimeout(r, 40));
  }
}

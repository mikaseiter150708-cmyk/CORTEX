// The edit of the cortex motion film: every shot starts and ends on a beat of the film's own track
// (render.mjs MUSIC: 128 BPM, so one beat = 0.46875 s = 28.125 frames at 60 fps). Shared by the scene
// (browser) and the tests (node).
export const BPM = 128;
export const SPB = 60 / BPM;
export const B = (beats) => beats * SPB;
export const FPS = 60;
export const DURATION = 15.75;

/** Shot name → [first beat, end beat]; the last shot runs to the end of the film. */
export const CUTS = [
  ["vortex", 0, 6],
  ["lockup", 6, 8],
  ["remember", 8, 9],
  ["recall", 9, 10],
  ["rows", 10, 11],
  ["kept", 11, 12],
  ["ask", 12, 20],
  ["tunnel", 20, 22],
  ["marks", 22, 24],
  ["brain", 24, 28],
  ["end", 28, null],
].map(([name, a, b]) => ({
  name,
  a: B(a),
  b: b === null ? DURATION : B(b),
  beat: a,
}));

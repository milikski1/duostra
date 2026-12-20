// Synthesized alert sounds (no audio files to ship, tiny CPU cost).
let ctx: AudioContext | null = null;
export const SOUNDS = ['chime', 'pop', 'bell', 'coin', 'none'] as const;

export function play(sound: string, volume = 0.6) {
  if (sound === 'none' || volume <= 0) return;
  ctx ||= new AudioContext();
  const notes: Record<string, [number, number, OscillatorType][]> = {
    chime: [[880, 0, 'sine'], [1320, 0.09, 'sine']],
    pop: [[620, 0, 'triangle']],
    bell: [[1046, 0, 'sine'], [1568, 0.0, 'sine'], [784, 0.16, 'sine']],
    coin: [[988, 0, 'square'], [1319, 0.08, 'square']]
  };
  const t0 = ctx.currentTime;
  for (const [f, d, type] of notes[sound] || notes.chime) {
    const o = ctx.createOscillator(), g = ctx.createGain();
    o.type = type; o.frequency.value = f;
    g.gain.setValueAtTime(0.0001, t0 + d);
    g.gain.exponentialRampToValueAtTime(0.25 * volume * (type === 'square' ? 0.35 : 1), t0 + d + 0.01);
    g.gain.exponentialRampToValueAtTime(0.0001, t0 + d + 0.45);
    o.connect(g).connect(ctx.destination);
    o.start(t0 + d); o.stop(t0 + d + 0.5);
  }
}

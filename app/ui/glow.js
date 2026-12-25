"use strict";

// Soft neon colour drifting behind the glass panels. Blobs swell with the bass of
// whatever is playing, and strong beats throw a splash of colour. In silence they
// breathe gently at the montage's tempo.
const glow = (() => {
  const canvas = document.getElementById("glow");
  const paint = canvas.getContext("2d");
  // colour, size, and the two speeds and phases of its wandering path
  const BLOBS = [
    ["124,108,255", 0.55, 0.071, 0.053, 0.0, 1.9],
    ["255,92,138", 0.45, 0.059, 0.083, 2.1, 0.4],
    ["39,211,195", 0.42, 0.047, 0.067, 4.2, 3.3],
    ["190,70,255", 0.36, 0.089, 0.041, 1.3, 5.0],
    ["255,160,90", 0.28, 0.037, 0.061, 5.4, 2.6],
  ];
  // The picture is drawn small and stretched, which softens it for free.
  const SHRINK = 6;
  const still = window.matchMedia("(prefers-reduced-motion: reduce)");

  let players = [];
  let tempo = () => 0.6;
  let audio = null;
  let analyser = null;
  let spectrum = null;
  const sources = new WeakMap();
  let level = 0;
  let phase = 0;
  let last = 0;
  let splashed = 0;
  const splashes = { count: 0, list: [] };
  // Where the pointer is, and a light that trails after it.
  const pointer = { x: 0, y: 0, seen: false };
  const trail = { x: 0, y: 0, energy: 0 };
  let dropped = 0;
  window.addEventListener("pointermove", (e) => {
    const x = e.clientX / window.innerWidth;
    const y = e.clientY / window.innerHeight;
    if (pointer.seen) trail.energy = Math.min(1, trail.energy + Math.hypot(x - pointer.x, y - pointer.y) * 3);
    else Object.assign(trail, { x, y });
    Object.assign(pointer, { x, y, seen: true });
  });
  document.documentElement.addEventListener("pointerleave", () => (pointer.seen = false));

  /** Routes a player through the analyser the first time it plays. */
  function listenTo(player) {
    if (!audio) {
      audio = new AudioContext();
      analyser = audio.createAnalyser();
      analyser.fftSize = 512;
      analyser.smoothingTimeConstant = 0.6;
      spectrum = new Uint8Array(analyser.frequencyBinCount);
      analyser.connect(audio.destination);
    }
    if (!sources.has(player)) {
      const source = audio.createMediaElementSource(player);
      source.connect(analyser);
      sources.set(player, source);
    }
    audio.resume();
  }

  /** Bass energy from 0 to 1. */
  function bass(now) {
    if (analyser && players.some((p) => !p.paused && !p.ended)) {
      analyser.getByteFrequencyData(spectrum);
      let sum = 0;
      // The lowest bins: up to roughly 500 Hz.
      for (let i = 1; i < 7; i++) sum += spectrum[i];
      return Math.pow(sum / 6 / 255, 2);
    }
    const beat = (now / 1000 / tempo()) % 1;
    return 0.07 * Math.exp(-4 * beat);
  }

  function blob(x, y, radius, colour, alpha) {
    const fill = paint.createRadialGradient(x, y, 0, x, y, radius);
    fill.addColorStop(0, `rgba(${colour},${alpha})`);
    fill.addColorStop(0.55, `rgba(${colour},${alpha * 0.4})`);
    fill.addColorStop(1, `rgba(${colour},0)`);
    paint.fillStyle = fill;
    paint.fillRect(x - radius, y - radius, radius * 2, radius * 2);
  }

  function draw(now) {
    const width = Math.ceil(window.innerWidth / SHRINK);
    const height = Math.ceil(window.innerHeight / SHRINK);
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    const step = Math.min(0.1, (now - last) / 1000);
    last = now;
    const heard = bass(now);
    const kick = heard - level;
    // Rise fast, fall slowly, so beats read as kicks rather than flicker.
    level += kick * (kick > 0 ? 0.55 : 0.1);
    phase += step * (1 + level * 2);

    paint.clearRect(0, 0, width, height);
    paint.globalCompositeOperation = "lighter";
    const reach = Math.max(width, height);
    BLOBS.forEach(([colour, size, sx, sy, px, py]) => {
      let x = width * (0.5 + 0.48 * Math.sin(phase * sx * 6 + px));
      let y = height * (0.5 + 0.46 * Math.sin(phase * sy * 6 + py));
      // Colours part around the pointer, like water around a hand.
      const dx = x - trail.x * width;
      const dy = y - trail.y * height;
      const distance = Math.hypot(dx, dy) || 1;
      const push = pointer.seen && !still.matches ? reach * 0.12 * Math.exp(-distance / (reach * 0.25)) : 0;
      x += (dx / distance) * push;
      y += (dy / distance) * push;
      blob(x, y, reach * size * (0.75 + level * 0.5), colour, 0.2 + level * 0.14);
    });

    if (kick > 0.12 && now - splashed > 240 && !still.matches) {
      splashed = now;
      const [colour] = BLOBS[splashes.count % BLOBS.length];
      // Steps of the golden ratio spread splashes without repeating a pattern.
      const spot = (splashes.count * 0.618) % 1;
      const edge = splashes.count % 2 ? 0.82 : 0.16;
      splashes.count += 1;
      splashes.list.push({ x: spot, y: edge, born: now, colour });
    }
    if (pointer.seen && !still.matches) {
      trail.x += (pointer.x - trail.x) * 0.2;
      trail.y += (pointer.y - trail.y) * 0.2;
      blob(trail.x * width, trail.y * height, reach * (0.09 + trail.energy * 0.08 + level * 0.05), "120,220,255", 0.3 + trail.energy * 0.35);
      if (trail.energy > 0.25 && now - dropped > 90) {
        dropped = now;
        const [colour] = BLOBS[Math.floor(now / 900) % BLOBS.length];
        splashes.list.push({ x: trail.x, y: trail.y, born: now, colour, size: 0.4, strength: trail.energy });
      }
    }
    trail.energy *= 0.9;

    splashes.list = splashes.list.filter((s) => now - s.born < 1600);
    for (const s of splashes.list) {
      const age = (now - s.born) / 1600;
      const radius = reach * (0.06 + 0.26 * Math.sqrt(age)) * (s.size ?? 1);
      blob(s.x * width, s.y * height, radius, s.colour, 0.5 * (s.strength ?? 1) * (1 - age) ** 2);
    }
  }

  function frame(now) {
    // Half the display rate is plenty for slow water, and leaves the GPU to encode.
    if (now - last >= 32) draw(now);
    if (!still.matches) requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);

  return {
    follow(elements, period) {
      players = elements;
      tempo = period;
      for (const player of elements) player.addEventListener("play", () => listenTo(player));
    },
    level: () => level,
  };
})();

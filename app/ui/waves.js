"use strict";

// Layered waves behind the glass panels. While something plays they follow its
// bass; otherwise they pulse gently at the montage's tempo.
const waves = (() => {
  const canvas = document.getElementById("waves");
  const paint = canvas.getContext("2d");
  // colour, height on screen, size, wavelength, speed
  const LAYERS = [
    ["124,108,255", 0.46, 30, 1.3, 0.35],
    ["255,92,138", 0.6, 44, 1.0, -0.5],
    ["39,211,195", 0.7, 36, 1.6, 0.65],
    ["255,180,87", 0.8, 24, 2.1, -0.8],
    ["124,108,255", 0.88, 40, 0.8, 0.45],
  ];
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
    return 0.16 * Math.exp(-5 * beat);
  }

  function draw(now) {
    const width = window.innerWidth;
    const height = window.innerHeight;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    const step = Math.min(0.1, (now - last) / 1000);
    last = now;
    const heard = bass(now);
    // Rise fast, fall slowly, so beats read as kicks rather than flicker.
    level += (heard - level) * (heard > level ? 0.55 : 0.1);
    phase += step * (1 + level * 3.5);

    paint.clearRect(0, 0, width, height);
    paint.globalCompositeOperation = "lighter";
    LAYERS.forEach(([colour, at, size, length, speed], n) => {
      const swell = size * (1 + level * 3.2);
      paint.beginPath();
      paint.moveTo(0, height);
      for (let x = 0; x <= width + 12; x += 12) {
        const u = (x / width) * Math.PI * 2 * length;
        const y =
          at * height +
          Math.sin(u + phase * speed * 2 + n) * swell +
          Math.sin(u * 2.3 - phase * speed * 3.1) * swell * 0.35;
        paint.lineTo(x, y);
      }
      paint.lineTo(width, height);
      paint.closePath();
      const fill = paint.createLinearGradient(0, at * height - swell, 0, height);
      fill.addColorStop(0, `rgba(${colour},${0.3 + level * 0.25})`);
      fill.addColorStop(1, `rgba(${colour},0.02)`);
      paint.fillStyle = fill;
      paint.fill();
      paint.strokeStyle = `rgba(${colour},${0.65 + level * 0.35})`;
      paint.lineWidth = 2;
      paint.stroke();
    });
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

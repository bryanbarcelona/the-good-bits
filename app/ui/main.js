"use strict";

const tauri = window.__TAURI__;
const invoke = tauri.core.invoke;
const $ = (id) => document.getElementById(id);

const SWATCHES = {
  clean: "linear-gradient(90deg,#8ecbff,#d7f0ff)",
  minimal: "linear-gradient(90deg,#f2f2f2,#bfc3c9)",
  modern: "linear-gradient(90deg,#27d3c3,#7c6cff)",
  happy: "linear-gradient(90deg,#ffd23f,#ff7a59)",
  dark: "linear-gradient(90deg,#3b3f66,#111322)",
  vintage: "linear-gradient(90deg,#d9b382,#8a5a3b)",
  cinematic: "linear-gradient(90deg,#0f8b8d,#f4a259)",
  energetic: "linear-gradient(90deg,#ff2e63,#ffde59)",
  mono: "linear-gradient(90deg,#ffffff,#222222)",
};

const state = {
  clips: new Map(),
  skipped: [],
  unused: [],
  favorites: new Set(),
  excluded: new Set(),
  timeline: null,
  musicSeconds: null,
  selected: -1,
  undo: [],
  redo: [],
  transitions: [],
  theme: "clean",
  aspect: "wide",
  size: 1080,
  music: null,
  lastVideo: null,
  busy: false,
};

/* ---------- small helpers ---------- */

function el(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attributes)) {
    if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
    else if (key in node) node[key] = value;
    else node.setAttribute(key, value);
  }
  node.append(...children.filter((c) => c !== null && c !== undefined));
  return node;
}

const baseName = (path) => path.split(/[\\/]/).pop();
const clock = (seconds) => `${Math.floor(seconds / 60)}:${String(Math.round(seconds) % 60).padStart(2, "0")}`;

function showError(error) {
  $("toast-text").textContent = String(error);
  $("toast").hidden = false;
}

function setBusy(text, cancellable) {
  state.busy = text !== null;
  $("busy").hidden = !state.busy;
  if (state.busy) {
    $("busy-text").textContent = text;
    $("busy-bar").style.width = "0";
    $("busy-cancel").hidden = !cancellable;
    $("busy-cancel").disabled = false;
  }
}

/** Runs one slow job at a time, showing progress and reporting failures. */
async function job(text, cancellable, work) {
  if (state.busy) return;
  $("toast").hidden = true;
  setBusy(text, cancellable);
  try {
    await work();
  } catch (error) {
    showError(error);
  } finally {
    setBusy(null);
    render();
  }
}

function request() {
  return {
    theme: state.theme,
    music: state.music,
    title: $("title").value,
    length: $("limit").checked ? Number($("length").value) : null,
    aspect: state.aspect,
    size: state.size,
    clipVolume: Number($("volume").value),
  };
}

/* ---------- timeline editing ---------- */

/** Every change to the timeline goes through here so it can be undone. */
function change(edit) {
  state.undo.push(JSON.stringify(state.timeline));
  if (state.undo.length > 200) state.undo.shift();
  state.redo = [];
  edit(state.timeline.shots);
  if (state.timeline.shots.length === 0) state.selected = -1;
  state.selected = Math.min(state.selected, state.timeline.shots.length - 1);
  render();
}

function step(from, to) {
  if (!from.length) return;
  to.push(JSON.stringify(state.timeline));
  state.timeline = JSON.parse(from.pop());
  state.selected = Math.min(state.selected, state.timeline.shots.length - 1);
  render();
}

const seconds = (shot) => shot.beats * state.timeline.period;
const totalSeconds = () =>
  state.timeline.offset + state.timeline.shots.reduce((sum, s) => sum + seconds(s), 0);

function select(index) {
  state.selected = index;
  showTab("shot");
  render();
}

function move(from, to) {
  if (from === to || to < 0 || to >= state.timeline.shots.length) return;
  change((shots) => shots.splice(to, 0, ...shots.splice(from, 1)));
  state.selected = to;
  render();
}

function startDrag(event, index, node) {
  if (event.button !== 0) return;
  event.preventDefault();
  const resizing = event.target.classList.contains("grip");
  const startX = event.clientX;
  const shot = state.timeline.shots[index];
  const pxPerBeat = Number($("zoom").value);
  let target = index;
  let beats = shot.beats;
  let moved = false;

  const onMove = (e) => {
    const dx = e.clientX - startX;
    moved = moved || Math.abs(dx) > 4;
    if (!moved) return;
    if (resizing) {
      beats = Math.max(1, Math.min(64, shot.beats + Math.round(dx / pxPerBeat)));
      node.style.width = `${width(beats)}px`;
      node.querySelector(".length").textContent = `${(beats * state.timeline.period).toFixed(1)} s`;
      return;
    }
    node.classList.add("dragging");
    const others = [...$("track").children];
    others.forEach((o) => o.classList.remove("drop-before", "drop-after"));
    const over = others.findIndex((o) => {
      const box = o.getBoundingClientRect();
      return e.clientX >= box.left && e.clientX <= box.right;
    });
    if (over >= 0) {
      target = over;
      if (over !== index) others[over].classList.add(over < index ? "drop-before" : "drop-after");
    }
  };
  const onUp = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    if (!moved) select(index);
    else if (resizing) {
      if (beats !== shot.beats) change((shots) => (shots[index].beats = beats));
      else render();
    } else if (target !== index) move(index, target);
    else render();
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

const width = (beats) => Math.max(34, beats * Number($("zoom").value));

/* ---------- drawing ---------- */

function renderTimeline() {
  const track = $("track");
  const scroll = track.parentElement.scrollLeft;
  track.replaceChildren();
  const timeline = state.timeline;
  $("undo").disabled = !state.undo.length;
  $("redo").disabled = !state.redo.length;
  if (!timeline) {
    $("timeline-info").textContent = "Press “Make my video” and fine-tune the result here.";
    return;
  }
  timeline.shots.forEach((shot, i) => {
    const node = el("div", { className: `shot${i === state.selected ? " selected" : ""}` });
    node.style.width = `${width(shot.beats)}px`;
    for (const source of shot.sources) {
      const clip = state.clips.get(source.item);
      if (clip?.thumb) node.append(el("img", { src: clip.thumb, alt: clip.name }));
    }
    node.append(el("span", { className: "length" }, `${seconds(shot).toFixed(1)} s`));
    if (shot.transition && i + 1 < timeline.shots.length) {
      node.append(el("span", { className: "blend" }, shot.transition));
    }
    node.append(el("div", { className: "grip", title: "Drag to change the length" }));
    node.title = shot.sources.map((s) => state.clips.get(s.item)?.name).join(" + ");
    node.addEventListener("pointerdown", (e) => startDrag(e, i, node));
    track.append(node);
  });
  track.parentElement.scrollLeft = scroll;
  const short = state.musicSeconds !== null && totalSeconds() > state.musicSeconds + 0.5;
  $("timeline-info").textContent =
    `${timeline.shots.length} shots · ${clock(totalSeconds())} · ${Math.round(60 / timeline.period)} BPM` +
    (short ? ` · the music ends at ${clock(state.musicSeconds)}, the rest will be silent` : "");
}

function toggle(set, id) {
  if (set.has(id)) set.delete(id);
  else set.add(id);
  render();
}

function renderClips() {
  const used = new Map();
  for (const shot of state.timeline?.shots ?? []) {
    for (const s of shot.sources) used.set(s.item, (used.get(s.item) ?? 0) + 1);
  }
  const clips = [...state.clips.values()].sort((a, b) => a.taken - b.taken || a.id - b.id);
  $("clips").replaceChildren(
    ...clips.map((clip) => {
      const count = used.get(clip.id);
      const badge = count ? `in video${count > 1 ? ` ×${count}` : ""}` : clip.photo ? "photo" : clock(clip.duration);
      return el(
        "div",
        { className: `clip${state.excluded.has(clip.id) ? " excluded" : ""}`, title: clip.name },
        el(
          "div",
          { className: "picture" },
          clip.thumb ? el("img", { src: clip.thumb, alt: "" }) : null,
          el("span", { className: `badge${count ? " used" : ""}` }, badge),
        ),
        el("div", { className: "name" }, clip.name),
        el(
          "div",
          { className: "tools" },
          el("button", { className: state.favorites.has(clip.id) ? "on" : "", title: "Favorite: always included, shown longer", onclick: () => toggle(state.favorites, clip.id) }, "★"),
          el("button", { className: state.excluded.has(clip.id) ? "on" : "", title: "Leave out of the next automatic edit", onclick: () => toggle(state.excluded, clip.id) }, "⊘"),
          el("button", { title: "Add to the timeline", disabled: !state.timeline, onclick: () => addShot(clip.id) }, "+"),
        ),
      );
    }),
  );
}

function addShot(id) {
  const at = state.selected < 0 ? state.timeline.shots.length : state.selected + 1;
  const beats = Math.max(1, Math.round(2.4 / state.timeline.period));
  change((shots) => shots.splice(at, 0, { sources: [{ item: id, start: 0 }], beats, transition: null }));
  state.selected = at;
  render();
}

function problem(title, reason, tooltip) {
  return el("div", { className: "problem", title: tooltip ?? "" }, el("b", {}, title), el("span", {}, reason));
}

function renderLeftOut() {
  const used = new Set((state.timeline?.shots ?? []).flatMap((s) => s.sources.map((x) => x.item)));
  const reasons = new Map(state.unused.map((u) => [u.id, u.reason]));
  const unused = state.timeline ? [...state.clips.keys()].filter((id) => !used.has(id)) : [];
  const nodes = [];
  if (state.skipped.length) {
    nodes.push(el("h2", {}, `Could not be used (${state.skipped.length})`));
    nodes.push(...state.skipped.map((s) => problem(s.name, s.reason, s.path)));
  }
  if (unused.length) {
    nodes.push(el("h2", {}, `Not in this video (${unused.length})`));
    nodes.push(...unused.map((id) => problem(state.clips.get(id).name, reasons.get(id) ?? "You removed it from the timeline")));
  }
  if (!nodes.length) nodes.push(el("p", { className: "muted" }, "Nothing has been left out."));
  $("leftout").replaceChildren(...nodes);
  const count = state.skipped.length + unused.length;
  document.querySelector('[data-tab="leftout"]').textContent = count ? `Left out (${count})` : "Left out";

  const found = state.clips.size + state.skipped.length;
  $("summary").textContent = found
    ? `${found} files · ${state.clips.size} usable` +
      (state.skipped.length ? ` · ${state.skipped.length} could not be used` : "") +
      (state.timeline ? ` · ${used.size} in the video` : "")
    : "";
}

let frameTimer = 0;

function loadFrame(image, id, time) {
  invoke("frame", { id, time }).then((url) => (image.src = url), showError);
}

function renderInspector() {
  const box = $("inspector");
  const shot = state.timeline?.shots[state.selected];
  if (!shot) {
    box.replaceChildren(el("p", { className: "muted" }, "Select a shot in the timeline to fine-tune it."));
    return;
  }
  const index = state.selected;
  const clips = [...state.clips.values()].sort((a, b) => a.taken - b.taken || a.id - b.id);
  const picker = (current, onpick, first) =>
    el(
      "select",
      { onchange: (e) => e.target.value !== "" && onpick(Number(e.target.value)) },
      first ? el("option", { value: "" }, first) : null,
      ...clips.map((c) => el("option", { value: c.id, selected: c.id === current }, c.name)),
    );

  const sources = shot.sources.map((source, n) => {
    const clip = state.clips.get(source.item);
    const image = el("img", { className: "frame", alt: clip.name });
    loadFrame(image, source.item, source.start);
    const parts = [image, el("div", { className: "field" }, el("span", {}, "Clip"), picker(source.item, (id) => change((shots) => (shots[index].sources[n] = { item: id, start: 0 }))))];
    if (!clip.photo) {
      const label = el("output", {}, `${source.start.toFixed(1)} s`);
      parts.push(
        el(
          "label",
          { className: "slider" },
          "Moment ",
          label,
          el("input", {
            type: "range",
            min: 0,
            max: Math.max(0, clip.duration - 0.2).toFixed(1),
            step: 0.1,
            value: source.start,
            oninput: (e) => {
              const time = Number(e.target.value);
              label.textContent = `${time.toFixed(1)} s`;
              clearTimeout(frameTimer);
              frameTimer = setTimeout(() => loadFrame(image, source.item, time), 120);
            },
            onchange: (e) => change((shots) => (shots[index].sources[n].start = Number(e.target.value))),
          }),
        ),
      );
    }
    if (shot.sources.length > 1) {
      parts.push(el("button", { className: "wide", onclick: () => change((shots) => shots[index].sources.splice(n, 1)) }, "Take out of this shot"));
    }
    return el("div", { className: "source" }, ...parts);
  });

  const transition = el(
    "select",
    { onchange: (e) => change((shots) => (shots[index].transition = e.target.value || null)) },
    el("option", { value: "" }, "follow the style"),
    ...state.transitions.map((t) => el("option", { value: t, selected: t === shot.transition }, t)),
  );
  const length = (delta) => change((shots) => (shots[index].beats = Math.max(1, Math.min(64, shots[index].beats + delta))));

  box.replaceChildren(
    el("h2", {}, `Shot ${index + 1} of ${state.timeline.shots.length}`),
    ...sources,
    shot.sources.length < 3
      ? el("div", { className: "field" }, el("span", {}, "Side by side"), picker(null, (id) => change((shots) => shots[index].sources.push({ item: id, start: 0 })), "add a clip…"))
      : "",
    el("div", { className: "field" }, el("span", {}, "Length"), el("button", { className: "icon", onclick: () => length(-1) }, "−"), el("span", {}, `${shot.beats} beats · ${seconds(shot).toFixed(1)} s`), el("button", { className: "icon", onclick: () => length(1) }, "+")),
    el("div", { className: "field" }, el("span", {}, "Then"), transition),
    el(
      "div",
      { className: "row" },
      el("button", { disabled: index === 0, onclick: () => move(index, index - 1) }, "← Earlier"),
      el("button", { disabled: index + 1 === state.timeline.shots.length, onclick: () => move(index, index + 1) }, "Later →"),
      el("button", { onclick: () => change((shots) => shots.splice(index, 1)) }, "Remove"),
    ),
  );
}

function renderChrome() {
  const hasClips = state.clips.size > 0;
  const hasShots = Boolean(state.timeline?.shots.length);
  const playing = !$("player").hidden;
  $("empty").hidden = hasClips || playing;
  $("ready").hidden = !hasClips || playing;
  $("ready-title").textContent = hasShots ? "Your edit is ready" : `${state.clips.size} clips loaded`;
  $("ready-text").textContent = hasShots
    ? "Preview it, or fine-tune the timeline below."
    : "Pick a style and music, then press “Make my video”.";
  $("make").disabled = !hasClips;
  $("make").textContent = hasShots ? "Redo the automatic edit" : "Make my video";
  $("preview").disabled = !hasShots;
  $("export").disabled = !hasShots;
  $("reveal").hidden = !state.lastVideo;
}

function render() {
  renderChrome();
  renderClips();
  renderLeftOut();
  renderInspector();
  renderTimeline();
}

function showTab(name) {
  for (const button of document.querySelectorAll(".tabs button")) {
    button.classList.toggle("on", button.dataset.tab === name);
    $(`tab-${button.dataset.tab}`).hidden = button.dataset.tab !== name;
  }
}

/* ---------- actions ---------- */

async function importPaths(paths) {
  if (!paths?.length) return;
  await job("Looking for clips", true, async () => {
    const result = await invoke("import_paths", { paths });
    for (const clip of result.clips) state.clips.set(clip.id, clip);
    const known = new Set(state.skipped.map((s) => s.path));
    state.skipped.push(...result.skipped.filter((s) => !known.has(s.path)));
    if (result.skipped.length) showTab("leftout");
  });
}

async function addFolder() {
  const folder = await tauri.dialog.open({ directory: true });
  if (folder) await importPaths([folder]);
}

async function addFiles() {
  const files = await tauri.dialog.open({ multiple: true });
  if (files) await importPaths(files);
}

function makeEdit() {
  return job("Choosing the good bits", false, async () => {
    const edit = await invoke("auto_edit", {
      request: request(),
      favorites: [...state.favorites],
      excluded: [...state.excluded],
    });
    if (state.timeline) state.undo.push(JSON.stringify(state.timeline));
    state.redo = [];
    state.timeline = edit.timeline;
    state.unused = edit.unused;
    state.musicSeconds = edit.music_seconds;
    state.selected = -1;
    $("player").hidden = true;
  });
}

/** New music keeps the edit and moves its cuts onto the new beat. */
async function setMusic(path) {
  const previous = state.music;
  state.music = path;
  $("music-row").hidden = !path;
  $("music-name").textContent = path ? baseName(path) : "";
  $("music-pick").textContent = path ? "Change the track" : "Choose a track";
  if (!state.timeline) return;
  await job("Listening to the music", false, async () => {
    try {
      const tempo = await invoke("tempo", { request: request() });
      const ratio = state.timeline.period / tempo.period;
      change((shots) => shots.forEach((s) => (s.beats = Math.max(1, Math.min(64, Math.round(s.beats * ratio))))));
      Object.assign(state.timeline, { period: tempo.period, offset: tempo.offset });
      state.musicSeconds = tempo.music_seconds;
    } catch (error) {
      state.music = previous;
      $("music-name").textContent = previous ? baseName(previous) : "";
      $("music-row").hidden = !previous;
      throw error;
    }
  });
}

async function exportVideo(preview) {
  let output = null;
  if (!preview) {
    output = await tauri.dialog.save({ defaultPath: "goodbits-montage.mp4", filters: [{ name: "MP4 video", extensions: ["mp4"] }] });
    if (!output) return;
  }
  await job(preview ? "Making a preview" : "Exporting your video", true, async () => {
    const result = await invoke("export", { request: request(), timeline: state.timeline, output });
    const player = $("player");
    player.src = tauri.core.convertFileSrc(result.path);
    player.hidden = false;
    player.play().catch(() => {});
    if (!preview) state.lastVideo = result.path;
  });
}

/* ---------- wiring ---------- */

function segmented(id, apply) {
  $(id).addEventListener("click", (e) => {
    const button = e.target.closest("button");
    if (!button) return;
    for (const b of $(id).children) b.classList.toggle("on", b === button);
    apply(button.dataset.value);
  });
}

async function start() {
  const windowHandle = tauri.window.getCurrentWindow();
  $("win-min").onclick = () => windowHandle.minimize();
  $("win-max").onclick = () => windowHandle.toggleMaximize();
  $("win-close").onclick = () => windowHandle.close();

  for (const id of ["add-folder", "add-folder-big"]) $(id).onclick = addFolder;
  for (const id of ["add-files", "add-files-big"]) $(id).onclick = addFiles;
  $("clear").onclick = async () => {
    await invoke("clear_library");
    state.clips.clear();
    Object.assign(state, { skipped: [], unused: [], timeline: null, selected: -1, undo: [], redo: [], lastVideo: null });
    state.favorites.clear();
    state.excluded.clear();
    $("player").hidden = true;
    $("player").removeAttribute("src");
    render();
  };
  $("make").onclick = makeEdit;
  $("preview").onclick = () => exportVideo(true);
  $("export").onclick = () => exportVideo(false);
  $("reveal").onclick = () => invoke("reveal", { path: state.lastVideo }).catch(showError);
  $("undo").onclick = () => step(state.undo, state.redo);
  $("redo").onclick = () => step(state.redo, state.undo);
  $("zoom").oninput = renderTimeline;
  $("toast-close").onclick = () => ($("toast").hidden = true);
  $("busy-cancel").onclick = () => {
    $("busy-cancel").disabled = true;
    invoke("cancel");
  };
  $("music-pick").onclick = async () => {
    const file = await tauri.dialog.open({ filters: [{ name: "Audio", extensions: ["mp3", "m4a", "wav", "flac", "ogg", "aac"] }] });
    if (file) await setMusic(file);
  };
  $("music-clear").onclick = () => setMusic(null);
  $("volume").oninput = (e) => {
    const value = Number(e.target.value);
    $("volume-out").textContent = value ? `${Math.round(value * 100)}%` : "off";
  };
  $("limit").onchange = (e) => {
    $("length-row").hidden = !e.target.checked;
    $("length-hint").textContent = e.target.checked
      ? "The strongest moments are chosen to fit."
      : "Every usable clip goes in.";
  };
  $("length").oninput = (e) => ($("length-out").textContent = clock(Number(e.target.value)));
  segmented("aspect", (v) => (state.aspect = v));
  segmented("size", (v) => (state.size = Number(v)));
  document.querySelector(".tabs").addEventListener("click", (e) => {
    const button = e.target.closest("button");
    if (button) showTab(button.dataset.tab);
  });

  window.addEventListener("keydown", (e) => {
    if (state.busy || !state.timeline || e.target.matches("input, select")) return;
    const key = e.key.toLowerCase();
    if (e.ctrlKey && key === "z") step(state.undo, state.redo);
    else if (e.ctrlKey && key === "y") step(state.redo, state.undo);
    else if (key === "delete" && state.selected >= 0) change((shots) => shots.splice(state.selected, 1));
    else if (key === "arrowleft" && state.selected > 0) select(state.selected - 1);
    else if (key === "arrowright" && state.selected + 1 < state.timeline.shots.length) select(state.selected + 1);
  });
  window.addEventListener("contextmenu", (e) => e.preventDefault());

  await tauri.event.listen("progress", ({ payload }) => {
    $("busy-text").textContent = payload.text;
    $("busy-bar").style.width = `${Math.round(payload.fraction * 100)}%`;
  });
  await tauri.event.listen("tauri://drag-drop", ({ payload }) => importPaths(payload.paths));

  const info = await invoke("app_info");
  state.transitions = info.transitions;
  $("version").textContent = info.version + (info.encoder === "Nvenc" ? " · NVIDIA encoder" : "");
  $("themes").replaceChildren(
    ...info.themes.map((theme) => {
      const button = el("button", {
        className: theme.name === state.theme ? "on" : "",
        title: theme.description,
        onclick: () => {
          state.theme = theme.name;
          for (const b of $("themes").children) b.classList.toggle("on", b === button);
        },
      }, theme.name);
      button.style.setProperty("--swatch", SWATCHES[theme.name] ?? "#888");
      return button;
    }),
  );
  if (!info.ffmpeg) {
    $("ffmpeg").hidden = false;
    showError("FFmpeg was not found. Use “Locate FFmpeg” to choose its folder.");
    $("ffmpeg").onclick = async () => {
      const dir = await tauri.dialog.open({ directory: true });
      if (!dir) return;
      await invoke("locate_ffmpeg", { dir }).then(() => {
        $("ffmpeg").hidden = true;
        $("toast").hidden = true;
      }, showError);
    };
  }
  render();
}

start().catch(showError);

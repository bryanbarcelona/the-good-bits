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
  neon: "linear-gradient(90deg,#ff3fb4,#35e0ff)",
  dreamy: "linear-gradient(90deg,#f7c6ff,#bcd7ff)",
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
  musicTitle: "",
  tracks: [],
  mood: "",
  shown: 60,
  lastVideo: null,
  busy: false,
  newTempo: null,
  datesTouched: false,
  titlePlace: "middle",
};

const BLENDS = {
  cut: "Hard cut", fade: "Crossfade", fadeblack: "Through black", fadewhite: "White flash", fadegrays: "Through grey",
  dissolve: "Film dissolve", slideleft: "Slide left", slideright: "Slide right", slideup: "Slide up", slidedown: "Slide down",
  smoothleft: "Soft wipe left", smoothright: "Soft wipe right", smoothup: "Soft wipe up", wipeleft: "Wipe", wipetl: "Corner wipe",
  coverleft: "Cover sideways", coverup: "Cover up", revealleft: "Reveal", circleopen: "Circle open", circleclose: "Circle close",
  horzopen: "Split open", vertopen: "Curtain", diagtl: "Diagonal", hlslice: "Slices", vuslice: "Blinds", hlwind: "Wind",
  squeezeh: "Squeeze", radial: "Clock sweep", zoomin: "Zoom in", hblur: "Blur", distance: "Melt", pixelize: "Pixels",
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
  $("busy-found").replaceChildren();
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
    subtitle: $("subtitle").value,
    titleLow: state.titlePlace === "low",
    titleScale: Number($("title-size").value),
    length: $("limit").checked ? Number($("length").value) : null,
    pastMusic: $("past-music").checked,
    aspect: state.aspect,
    size: state.size,
    clipVolume: Number($("volume").value),
    credit: state.music ? $("credit").value : "",
    showCredit: $("show-credit").checked,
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
  if (document.querySelector("main").classList.contains("side-closed")) $("fold-side").click();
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
      node.append(el("span", { className: "blend" }, BLENDS[shot.transition] ?? shot.transition));
    }
    if (shot.caption) node.append(el("span", { className: "place" }, shot.caption));
    node.append(el("div", { className: "grip", title: "Drag to change the length" }));
    node.title = shot.sources.map((s) => state.clips.get(s.item)?.name).join(" + ");
    node.addEventListener("pointerdown", (e) => startDrag(e, i, node));
    track.append(node);
  });
  track.parentElement.scrollLeft = scroll;
  const short = state.musicSeconds !== null && totalSeconds() > state.musicSeconds + 0.5;
  const paired = timeline.shots.filter((s) => s.sources.length > 1).length;
  $("timeline-info").textContent =
    `${timeline.shots.length} shots${paired ? ` (${paired} with clips side by side)` : ""} · ${clock(totalSeconds())} · ${Math.round(60 / timeline.period)} BPM` +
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
  change((shots) => shots.splice(at, 0, { sources: [{ item: id, start: 0 }], beats, transition: null, caption: null }));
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
    ...state.transitions.map((t) => el("option", { value: t, selected: t === shot.transition }, BLENDS[t] ?? t)),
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
    el("div", { className: "field" }, el("span", {}, "Caption"), el("input", { type: "text", value: shot.caption ?? "", maxLength: 80, placeholder: "none", onchange: (e) => editCaption(index, e.target.value.trim()) })),
    el(
      "div",
      { className: "row" },
      el("button", { disabled: index === 0, onclick: () => move(index, index - 1) }, "← Earlier"),
      el("button", { disabled: index + 1 === state.timeline.shots.length, onclick: () => move(index, index + 1) }, "Later →"),
      el("button", { onclick: () => change((shots) => shots.splice(index, 1)) }, "Remove"),
    ),
  );
}

/** The span of days the clips were taken on, in the system's own wording. */
function clipDates() {
  const times = [...state.clips.values()].filter((c) => !state.excluded.has(c.id) && c.taken > 0).map((c) => c.taken * 1000);
  if (!times.length) return "";
  const format = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
  const first = Math.min(...times);
  const last = Math.max(...times);
  return format.format(first) === format.format(last) ? format.format(first) : format.formatRange(first, last);
}

/** Clips that go into the video, in the order they were taken. */
const chosenClips = () => [...state.clips.values()].filter((c) => !state.excluded.has(c.id)).sort((a, b) => a.taken - b.taken || a.id - b.id);

/** A place as the person wants it written; empty once they have removed it. */
const placeName = (place) => (place ? (state.timeline?.placeNames?.[place] ?? place) : "");

/** The cities in the video, in order, without repeats. */
function tripPlaces() {
  const ids = state.timeline
    ? state.timeline.shots.flatMap((s) => s.sources.map((x) => x.item))
    : chosenClips().map((c) => c.id);
  return [...new Set(ids.map((id) => placeName(state.clips.get(id)?.place)).filter(Boolean))];
}

/** What the second title line says unless the person writes their own. */
function suggestedSubtitle() {
  const places = $("places").checked ? tripPlaces() : [];
  return [places.join(" · "), clipDates()].filter(Boolean).join(" — ");
}

/** The captions that name each new place: one per shot, mostly empty. */
function placeLabels(shots) {
  let last = "";
  return shots.map((shot) => {
    const name = placeName(state.clips.get(shot.sources[0].item)?.place);
    if (!name || name === last) return null;
    last = name;
    return name;
  });
}

/** Labels the first shot of each new place, or removes those labels. */
function labelPlaces(shots) {
  const labels = placeLabels(shots);
  shots.forEach((shot, i) => (shot.caption = $("places").checked ? labels[i] : null));
}

/** Rewriting or removing a place name applies to that place everywhere. */
function editCaption(index, value) {
  change((shots) => {
    const place = state.clips.get(shots[index].sources[0].item)?.place;
    const old = shots[index].caption;
    if ($("places").checked && old && old === placeName(place)) {
      const before = placeLabels(shots);
      state.timeline.placeNames = { ...state.timeline.placeNames, [place]: value };
      const after = placeLabels(shots);
      shots.forEach((s, i) => {
        if (s.caption === before[i]) s.caption = after[i];
      });
    }
    shots[index].caption = value || null;
  });
}

function renderPlaces() {
  const located = chosenClips().filter((c) => c.place).length;
  $("places").disabled = !located;
  $("places-hint").textContent = !state.clips.size
    ? "Uses the GPS position your camera saved."
    : located
      ? `${located} of ${chosenClips().length} clips have a location.`
      : "None of your clips carry a location.";
}

function renderChrome() {
  renderPlaces();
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
  const tempo = state.newTempo;
  $("refit-box").hidden = !(
    tempo && state.timeline && (Math.abs(tempo.period - state.timeline.period) > 0.001 || Math.abs(tempo.offset - state.timeline.offset) > 0.02)
  );
  const dates = suggestedSubtitle().slice(0, 200);
  if (!state.datesTouched) $("subtitle").value = dates;
  $("use-dates").hidden = !dates || $("subtitle").value === dates;
  $("text-options").hidden = !$("title").value && !$("subtitle").value;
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
    state.timeline = { ...edit.timeline, placeNames: state.timeline?.placeNames };
    labelPlaces(state.timeline.shots);
    state.unused = edit.unused;
    state.musicSeconds = edit.music_seconds;
    state.newTempo = null;
    state.selected = -1;
    $("player").hidden = true;
  });
}

function showMusic(path, title, credit) {
  state.music = path;
  state.musicTitle = title;
  $("music-row").hidden = !path;
  $("credit-box").hidden = !path;
  $("past-row").hidden = !path;
  $("past-hint").hidden = !path || !$("past-music").checked;
  $("music-name").textContent = title;
  $("credit").value = credit;
  const listen = $("listen");
  listen.pause();
  if (path) listen.src = tauri.core.convertFileSrc(path);
  else listen.removeAttribute("src");
}

/** New music keeps every cut where it is, so the preview only has to remix. */
async function setMusic(path, title = path ? baseName(path) : "", credit = "") {
  const previous = [state.music, state.musicTitle, $("credit").value];
  if (path) await invoke("allow_music", { path }).catch(showError);
  showMusic(path, title, credit);
  if (!state.timeline) return render();
  await job("Listening to the music", false, async () => {
    try {
      const tempo = await invoke("tempo", { request: request() });
      state.newTempo = path ? tempo : null;
      state.musicSeconds = tempo.music_seconds;
    } catch (error) {
      showMusic(...previous);
      throw error;
    }
  });
}

/** Moves the cuts onto the new track's beat, keeping the shots. */
function refit() {
  const tempo = state.newTempo;
  const ratio = state.timeline.period / tempo.period;
  change((shots) => shots.forEach((s) => (s.beats = Math.max(1, Math.min(64, Math.round(s.beats * ratio))))));
  Object.assign(state.timeline, { period: tempo.period, offset: tempo.offset });
  render();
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

/* ---------- stock music ---------- */

/** Downloads the track if needed and returns where it is. */
async function fetchTrack(track) {
  if (!track.path) {
    await job(`Downloading ${track.title}`, false, async () => {
      track.path = await invoke("fetch_track", { id: track.id });
    });
    renderTracks();
  }
  return track.path;
}

const length = (s) => (s ? clock(s) : "");

function matching() {
  const words = $("track-search").value.trim().toLowerCase().split(/\s+/);
  return state.tracks.filter(
    (t) =>
      (!state.mood || (state.mood === "Downloaded" ? t.path : t.moods.includes(state.mood))) &&
      words.every((w) => `${t.title} ${t.artist}`.toLowerCase().includes(w)),
  );
}

/** Plays a track, streaming it from the composer if it is not on disk yet. */
async function listenTo(track) {
  const playing = state.listening === track.id;
  stopListening();
  if (playing) return renderTracks();
  // Some sites only serve whole downloads, so those are fetched before playing.
  if (!track.path && !track.stream && !(await fetchTrack(track))) return;
  state.listening = track.id;
  const player = $(track.path ? "listen" : "stream");
  state.sampling = player;
  $("now").hidden = false;
  $("now-title").textContent = `${track.title} · ${track.artist}`;
  $("seek").value = 0;
  $("now-time").textContent = "";
  player.src = track.path ? tauri.core.convertFileSrc(track.path) : track.url;
  await player.play().catch((error) => {
    // Stopping a track before it starts is not a failure.
    if (error.name !== "AbortError") showError(`Could not play “${track.title}”. Check your internet connection.`);
  });
  renderTracks();
}

function showPosition() {
  const player = state.sampling;
  $("now-play").textContent = player.paused ? "▶" : "❚❚";
  if (!Number.isFinite(player.duration) || !player.duration) return;
  if (!state.seeking) $("seek").value = Math.round((player.currentTime / player.duration) * 1000);
  $("now-time").textContent = `${clock(Math.floor(player.currentTime))} / ${clock(player.duration)}`;
}

function stopListening() {
  state.listening = null;
  $("now").hidden = true;
  $("listen").pause();
  $("stream").pause();
}

function trackRow(track) {
  const playing = state.listening === track.id;
  return el(
    "div",
    { className: "track-row" },
    el("button", { className: "icon", title: "Listen", onclick: () => listenTo(track) }, playing ? "❚❚" : "▶"),
    el("div", {}, el("b", {}, track.title), el("span", { className: "muted" }, [track.artist, length(track.seconds), track.moods.join(", "), track.path ? "downloaded" : ""].filter(Boolean).join(" · "))),
    el("button", {
      className: state.music && state.music === track.path ? "primary" : "ghost",
      onclick: async () => {
        stopListening();
        const path = await fetchTrack(track);
        if (!path) return;
        $("library").hidden = true;
        await setMusic(path, `${track.title} · ${track.artist}`, track.credit);
      },
    }, "Use"),
  );
}

function renderTracks() {
  const found = matching();
  $("track-count").textContent = `${found.length} of ${state.tracks.length} tracks`;
  const rows = found.slice(0, state.shown).map(trackRow);
  if (found.length > state.shown) {
    rows.push(el("button", { className: "ghost wide", onclick: () => { state.shown += 60; renderTracks(); } }, "Show more"));
  }
  $("tracks").replaceChildren(...rows);
}

const MOODS = ["Travel", "Acoustic", "Happy", "Uplifting", "Calm", "Nostalgic", "Energetic", "Cinematic", "Electronic", "Groovy", "Dark", "Downloaded"];

function renderMoods() {
  $("moods").replaceChildren(
    ...["", ...MOODS].map((mood) =>
      el("button", {
        className: state.mood === mood ? "on" : "",
        onclick: () => {
          state.mood = mood;
          state.shown = 60;
          renderMoods();
          renderTracks();
        },
      }, mood || "All"),
    ),
  );
}

async function openAbout() {
  $("about").hidden = false;
  showStorage();
  $("about-version").textContent = `Version ${state.version}`;
  try {
    if (!state.tracks.length) state.tracks = await invoke("stock_music");
    const artists = [...new Set(state.tracks.map((t) => t.artist))].sort();
    $("about-tracks").replaceChildren(
      ...artists.map((artist) => {
        const titles = state.tracks.filter((t) => t.artist === artist).map((t) => t.title);
        return el("details", {}, el("summary", {}, `${artist}: all ${titles.length} titles`), el("p", { className: "titles" }, titles.join("\n")));
      }),
    );
  } catch (error) {
    showError(error);
  }
}

async function showStorage() {
  const size = (bytes) => `${(bytes / 1048576).toFixed(bytes < 10485760 ? 1 : 0)} MB`;
  try {
    const used = await invoke("storage");
    $("storage-text").textContent = `Temporary files: ${size(used.temporary)} (old ones are removed automatically). Downloaded music: ${size(used.music)}.`;
  } catch (error) {
    showError(error);
  }
}

async function clearStorage(music) {
  // The player and the music may be using files that are about to go.
  $("player").pause();
  $("player").removeAttribute("src");
  $("player").load();
  $("player").hidden = true;
  stopListening();
  if (music) {
    if (state.tracks.some((t) => t.path && t.path === state.music)) showMusic(null, "", "");
    state.tracks = [];
  }
  await invoke("clear_storage", { music }).catch(showError);
  await showStorage();
  render();
}

async function openLibrary() {
  try {
    state.tracks = await invoke("stock_music");
    renderMoods();
    renderTracks();
    $("library").hidden = false;
  } catch (error) {
    showError(error);
  }
}

function closeLibrary() {
  $("library").hidden = true;
  stopListening();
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

const isMac = navigator.userAgent.includes("Mac");

/** Mac keyboards and window controls differ; the rest of the window does not. */
function adaptToMac() {
  document.documentElement.classList.add("mac");
  $("undo").title = "Undo (⌘Z)";
  $("redo").title = "Redo (⇧⌘Z)";
  $("reveal").textContent = "Show in Finder";
}

async function start() {
  if (isMac) adaptToMac();
  const windowHandle = tauri.window.getCurrentWindow();
  $("win-min").onclick = () => windowHandle.minimize();
  $("win-max").onclick = () => windowHandle.toggleMaximize();
  $("win-close").onclick = () => windowHandle.close();

  for (const id of ["add-folder", "add-folder-big"]) $(id).onclick = addFolder;
  for (const id of ["add-files", "add-files-big"]) $(id).onclick = addFiles;
  $("clear").onclick = async () => {
    await invoke("clear_library");
    state.clips.clear();
    Object.assign(state, { datesTouched: false, newTempo: null, skipped: [], unused: [], timeline: null, selected: -1, undo: [], redo: [], lastVideo: null });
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
  $("stock-open").onclick = openLibrary;
  $("library-close").onclick = closeLibrary;
  for (const player of [$("listen"), $("stream")]) {
    for (const event of ["timeupdate", "play", "pause", "durationchange"]) {
      player.addEventListener(event, () => player === state.sampling && state.listening && showPosition());
    }
  }
  $("now-play").onclick = () => (state.sampling.paused ? state.sampling.play().catch(showError) : state.sampling.pause());
  $("seek").oninput = () => (state.seeking = true);
  $("seek").onchange = () => {
    state.seeking = false;
    const player = state.sampling;
    if (Number.isFinite(player.duration)) player.currentTime = (Number($("seek").value) / 1000) * player.duration;
  };
  $("past-music").onchange = (e) => ($("past-hint").hidden = !e.target.checked);
  $("track-search").oninput = () => {
    state.shown = 60;
    renderTracks();
  };
  $("about-open").onclick = openAbout;
  $("about-close").onclick = () => ($("about").hidden = true);
  const listen = $("listen");
  const playState = () => {
    $("music-play").textContent = listen.paused ? "▶" : "❚❚";
    if (!$("library").hidden) renderTracks();
  };
  listen.addEventListener("play", playState);
  listen.addEventListener("pause", playState);
  for (const player of [listen, $("stream")]) {
    player.addEventListener("ended", () => {
      state.listening = null;
      if (!$("library").hidden) renderTracks();
    });
  }
  $("music-play").onclick = () => {
    if (!listen.paused) return listen.pause();
    stopListening();
    const source = tauri.core.convertFileSrc(state.music);
    if (listen.src !== source) listen.src = source;
    listen.play().catch(showError);
  };
  $("player").addEventListener("play", stopListening);
  $("copy-credit").onclick = () =>
    navigator.clipboard.writeText(`Music: ${$("credit").value}`).then(
      () => ($("copy-credit").textContent = "Copied"),
      showError,
    ).then(() => setTimeout(() => ($("copy-credit").textContent = "Copy for the description"), 1500));
  glow.follow([listen, $("player")], () => state.timeline?.period ?? 0.6);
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
  segmented("title-place", (v) => (state.titlePlace = v));
  $("title").oninput = renderChrome;
  $("subtitle").oninput = () => {
    state.datesTouched = true;
    renderChrome();
  };
  $("places").onchange = () => {
    if (state.timeline) change(labelPlaces);
    else renderChrome();
  };
  $("use-dates").onclick = () => {
    state.datesTouched = false;
    renderChrome();
  };
  $("title-size").oninput = (e) => ($("title-size-out").textContent = `${Math.round(e.target.value * 100)}%`);
  $("refit").onclick = refit;
  $("clear-temp").onclick = () => clearStorage(false);
  $("clear-music").onclick = () => clearStorage(true);
  $("fold-side").onclick = () => {
    const closed = document.querySelector("main").classList.toggle("side-closed");
    $("fold-side").textContent = closed ? "‹" : "›";
  };
  segmented("aspect", (v) => (state.aspect = v));
  segmented("size", (v) => (state.size = Number(v)));
  document.querySelector(".tabs").addEventListener("click", (e) => {
    const button = e.target.closest("button");
    if (button) showTab(button.dataset.tab);
  });

  window.addEventListener("keydown", (e) => {
    if (state.busy || !state.timeline || e.target.matches("input, select")) return;
    const key = e.key.toLowerCase();
    const command = isMac ? e.metaKey : e.ctrlKey;
    const redo = command && (key === "y" || (isMac && e.shiftKey && key === "z"));
    // Otherwise the Mac's own Edit menu acts on the same keys.
    if (command && (redo || key === "z")) e.preventDefault();
    if (redo) step(state.redo, state.undo);
    else if (command && key === "z") step(state.undo, state.redo);
    // The key marked "delete" on a Mac reports Backspace.
    else if ((key === "delete" || (isMac && key === "backspace")) && state.selected >= 0) change((shots) => shots.splice(state.selected, 1));
    else if (key === "arrowleft" && state.selected > 0) select(state.selected - 1);
    else if (key === "arrowright" && state.selected + 1 < state.timeline.shots.length) select(state.selected + 1);
  });
  window.addEventListener("contextmenu", (e) => e.preventDefault());

  await tauri.event.listen("progress", ({ payload }) => {
    $("busy-text").textContent = payload.text;
    $("busy-bar").style.width = `${Math.round(payload.fraction * 100)}%`;
  });
  await tauri.event.listen("found", ({ payload }) => {
    const box = $("busy-found");
    box.append(el("figure", {}, el("img", { src: payload.thumb, alt: "" }), el("figcaption", {}, payload.name)));
    while (box.children.length > 8) box.firstChild.remove();
  });
  await tauri.event.listen("tauri://drag-drop", ({ payload }) => importPaths(payload.paths));

  const info = await invoke("app_info");
  state.transitions = info.transitions;
  state.version = info.version;
  const encoder = { Nvenc: " · NVIDIA encoder", VideoToolbox: " · Apple encoder" }[info.encoder] ?? "";
  $("version").textContent = info.version + encoder;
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

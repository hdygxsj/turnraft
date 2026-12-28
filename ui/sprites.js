"use strict";
// The preview and the transparent window use the same player. Never insert
// markup from a pet package or execute its build scripts.
const companionRequest = (req) =>
  window.__TAURI__.core.invoke("pet_command", { req });
async function spritePlayer(id) {
  const { meta, src } = await companionRequest({ op: "load", id });
  const sheet = new Image();
  sheet.src = src;
  await sheet.decode();
  const w = sheet.naturalWidth / meta.columns,
    h = sheet.naturalHeight / meta.rows;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  canvas.className = "pet-sprite";
  if (w <= 96) canvas.classList.add("pixel");
  const ctx = canvas.getContext("2d");
  let timer;
  function play(name, onFrame) {
    clearTimeout(timer);
    const fallback = { eat: "success", wash: "pet", walkLeft: "walk" };
    const state =
      meta.states[name] || meta.states[fallback[name]] || meta.states.idle;
    let frame = 0;
    const paint = () => {
      ctx.clearRect(0, 0, w, h);
      ctx.drawImage(sheet, frame * w, state.row * h, w, h, 0, 0, w, h);
      onFrame?.();
      frame = (frame + 1) % state.frames;
      if (
        state.frames > 1 &&
        !matchMedia("(prefers-reduced-motion: reduce)").matches
      )
        timer = setTimeout(() => {
          if (canvas.isConnected) paint();
        }, 1000 / state.fps);
    };
    paint();
  }
  play("idle");
  return { canvas, play, meta, stop: () => clearTimeout(timer) };
}

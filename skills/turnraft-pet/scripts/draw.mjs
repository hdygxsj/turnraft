// Editable pixel animation example. Run with Node.js 18+ and an unused output directory.
import { deflateSync } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const out = process.argv[2];
if (!out) throw Error("Usage: node draw.mjs <new-output-directory>");
const size = 48,
  columns = 6;
const states = ["idle", "work", "success", "error", "reply", "pet", "hang"];
const width = size * columns,
  height = size * states.length;
const pixels = Buffer.alloc(width * height * 4);
const palette = {
  ink: "30283B",
  white: "FFFBED",
  cream: "F4DABF",
  toast: "D59462",
  cocoa: "935838",
  coral: "FA8B7C",
  gold: "FFBD38",
  lemon: "FFF69B",
  teal: "1F837E",
  mint: "65D6B1",
  shadow: "1F5463",
};
function draw(state, t, ox, oy) {
  const wave = [0, -1, -2, -2, -1, 0][t],
    bob = [0, 0, 1, 1, 0, 0][t];
  function rect(x, y, w, h, c) {
    for (let i = x; i < x + w; i++)
      for (let j = y; j < y + h; j++) {
        if (i < 0 || i >= size || j < 0 || j >= size) continue;
        const pos = 4 * ((oy + j) * width + ox + i);
        pixels.writeUInt32BE(parseInt(palette[c] + "FF", 16), pos);
      }
  }
  function oval(x, y, a, b, c) {
    for (let j = -b; j <= b; j++) {
      const r = Math.round(a * Math.sqrt(1 - (j * j) / (b * b)));
      rect(x - r, y + j, 2 * r + 1, 1, c);
    }
  }
  function shape(x, y, a, b, c) {
    oval(x, y, a + 1, b + 1, "ink");
    oval(x, y, a, b, c);
  }
  function sparkle(x, y) {
    rect(x - 2, y, 5, 1, "gold");
    rect(x, y - 2, 1, 5, "gold");
    rect(x, y, 1, 1, "lemon");
  }
  const hang = state === "hang",
    happy = state === "success" || state === "pet",
    busy = state === "work",
    sad = state === "error";
  const y = hang ? 18 + bob : 22 + (happy ? wave * 2 : bob);
  const x = sad ? 24 + [0, -1, 1, 0, -1, 0][t] : 24;
  if (hang) {
    rect(10, 0, 2, 13, "shadow");
    rect(36, 0, 2, 13, "shadow");
  }
  shape(x - 10, y + 10, 7, 4, "cocoa");
  for (const i of [-1, 1]) shape(x + 6 * i, y + 16, 3, 2, "gold");
  shape(x, y + 4, 13, 13, "cream");
  oval(x, y + 5, 12, 10, "white");
  shape(x - 11, y + 8, 3, 5, "toast");
  const wingY = happy || state === "reply" ? y + wave * 3 : y + 8;
  shape(x + 12, wingY, 3, 5, "toast");
  if (happy || state === "reply") rect(x + 12, wingY - 3, 2, 3, "cream");
  shape(x + 6, y + 11, 2, 4, "teal");
  shape(x, y + 7, 12, 3, "teal");
  rect(x - 10, y + 6, 18, 2, "mint");
  rect(x + 4, y + 11, 5, 1, "mint");
  shape(x, y - 3, 14, 10, "toast");
  oval(x, y - 1, 13, 8, "white");
  rect(x - 4, y - 14, 5, 2, "ink");
  rect(x - 2, y - 13, 3, 3, "toast");
  for (const i of [-1, 1]) {
    const eye = x + 6 * i;
    oval(x + 9 * i, y + 1, 2, 1, "coral");
    if (happy || (t === 4 && !busy && !sad)) {
      rect(eye - 2, y - 2, 5, 1, "ink");
      if (happy) rect(eye - 1, y - 3, 3, 1, "ink");
    } else {
      oval(eye, y - 2, 1, 2, "ink");
      rect(eye, y - 3, 1, 1, "white");
    }
    if (sad) {
      rect(eye - i, y - 6, 2, 1, "ink");
      rect(eye, y, 2, 3 + bob, "mint");
    }
    if (hang) shape(x + i * 13, 10, 2, 2, "gold");
  }
  shape(x, y, 2, 1, "gold");
  rect(x - 1, y + 1, 3, 1, "toast");
  if (happy) {
    sparkle(4, 12 - wave);
    sparkle(43, 8 + wave);
  }
  if (state === "reply") {
    rect(40, 2 - wave, 3, 7, "ink");
    rect(40, 11 - wave, 3, 2, "ink");
  }
  if (busy) {
    rect(12, 29, 24, 12, "ink");
    rect(13, 30, 22, 9, "shadow");
    rect(16, 32, 6 + t, 1, "mint");
    rect(16, 35, 4 + 2 * t, 1, "cream");
    rect(9, 40, 30, 2, "ink");
  }
}
states.forEach((s, r) => {
  for (let f = 0; f < columns; f++) draw(s, f, f * size, r * size);
});
function int(n) {
  const b = Buffer.alloc(4);
  b.writeUInt32BE(n >>> 0);
  return b;
}
function chunk(tag, bytes) {
  const part = Buffer.concat([Buffer.from(tag), bytes]);
  let crc = 0xffffffff;
  for (const byte of part) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++)
      crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
  }
  return Buffer.concat([int(bytes.length), part, int(~crc)]);
}
const raw = Buffer.alloc((1 + 4 * width) * height);
for (let j = 0; j < height; j++)
  pixels.copy(raw, j * (1 + 4 * width) + 1, j * width * 4, (j + 1) * width * 4);
const png = Buffer.concat([
  Buffer.from("89504e470d0a1a0a", "hex"),
  chunk(
    "IHDR",
    Buffer.concat([int(width), int(height), Buffer.from([8, 6, 0, 0, 0])]),
  ),
  chunk("IDAT", deflateSync(raw)),
  chunk("IEND", Buffer.alloc(0)),
]);
mkdirSync(out, { recursive: true });
writeFileSync(join(out, "spritesheet.png"), png, { flag: "wx" });
writeFileSync(
  join(out, "pet.json"),
  JSON.stringify(
    {
      displayName: "小团雀",
      spritesheetPath: "spritesheet.png",
      columns,
      rows: states.length,
      states: Object.fromEntries(
        states.map((s, row) => [
          s,
          { row, frames: columns, fps: s === "idle" || s === "hang" ? 3 : 7 },
        ]),
      ),
    },
    null,
    2,
  ) + "\n",
  { flag: "wx" },
);

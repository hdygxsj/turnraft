"use strict";

// One unit is 1% of the toy. Keep all artwork local to the supplied layer.
// A static group places each sprite; its child animates about that local origin.
(() => {
  const active = new WeakMap();
  const ink = "#233f47", cream = "#fff9df", gold = "#ffc94c", coral = "#ff7468";
  const sea = "#258fa6", mint = "#68e4c7", lilac = "#a796fc";
  const sides = [-1, 1];

  function svg(parent, tag, attrs) {
    const el = parent.ownerDocument.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const [name, value] of Object.entries(attrs)) el.setAttribute(name, value);
    parent.append(el);
    return el;
  }
  const at = (p, x, y, scale = 1, angle = 0) =>
    svg(p, "g", { transform: `translate(${x} ${y}) rotate(${angle}) scale(${scale})` });
  const mirror = (p, sign) => svg(p, "g", { transform: `scale(${sign} 1)` });
  const move = (p, motion, delay = 0) =>
    svg(p, "g", { class: `tr-fx-${motion} tr-fx-d${delay}` });
  const path = (p, d, fill = "none", stroke = ink, width = 3) =>
    svg(p, "path", { d, fill, stroke, "stroke-width": width });
  const line = (p, d, stroke, width) => path(p, d, "none", stroke, width);
  const oval = (p, cx, cy, rx, ry, fill, stroke = "none", width = 3) =>
    svg(p, "ellipse", { cx, cy, rx, ry, fill, stroke, "stroke-width": width });

  function face(p, x, y) {
    const g = at(p, x, y);
    line(g, "M-12-3v4m24-4v4", ink, 5);
    line(g, "M-4 3q4 6 8 0", ink);
    line(g, "M-21 4h3m36 0h3", "#fc8980", 5);
  }
  function glint(p, x, y, delay = 0, color = gold) {
    const g = move(at(p, x, y), "glint", delay);
    path(g, "M0-16Q2-3 13 0Q2 3 0 16Q-2 3-13 0Q-2-3 0-16Z", color, "#995536", 2.5);
  }
  function bubble(p, x, y, scale, delay) {
    const g = move(at(p, x, y, scale), "float", delay);
    oval(g, 0, 0, 17, 17, "#b5faff66", sea);
    line(g, "M-11-3q2-7 9-8", "#fff", 4);
    line(g, "M6 10l4-4", "#fda3c8", 3);
  }
  function heart(p, x, y, scale, delay) {
    path(move(at(p, x, y, scale), "float", delay),
      "M0 14Q-25-3-13-11Q-6-16 0-7Q6-16 13-11Q25-3 0 14Z", coral);
  }
  function ring(p, y, width, color, delay = 0) {
    const g = move(at(p, 0, y), "ripple", delay);
    oval(g, 0, 0, width, 11, "none", cream, 7);
    oval(g, 0, 0, width, 11, "none", color, 4);
  }
  function shower(p, colors) {
    for (const sign of sides) {
      const half = mirror(p, sign);
      for (let i = 0; i < 5; i++) {
        const g = move(at(half, 58 + 18 * i, -142 + 27 * i), "fall", (i + sign + 1) % 3);
        const paper = at(g, 0, 0, 1, 28 + 49 * i);
        path(paper, "M-4-9Q1-6 5-9L4 8Q0 11-5 8Z", colors[(i + sign + 1) % colors.length], ink, 2);
      }
    }
  }

  const draw = {
    shell(p) {
      const pearl = move(at(p, 0, -88), "pop");
      oval(pearl, 0, 0, 27, 27, "#f9b7cd", ink, 4);
      oval(pearl, -2, -5, 23, 20, "#fff0d7");
      line(pearl, "M-16-6q3-8 10-10", "#fff", 7);
      line(pearl, "M8 18q7-2 10-10", "#ffebe2", 4);
      glint(pearl, 23, -20, 1);
      glint(p, -53, -52, 2);
      bubble(p, -79, -81, 0.86, 0);
      bubble(p, 64, -35, 0.62, 2);
    },
    crab(p) {
      for (const sign of sides) {
        const g = mirror(p, sign);
        const snap = move(at(g, 28, -29), "snap", sign + 1);
        const rays = "M6-18L16-48M22-10L49-28M28 4L58 3";
        line(snap, rays, ink, 10);
        line(snap, rays, gold, 5);
        bubble(g, 68, 13, 0.77, sign + 1);
      }
    },
    starfish(p) {
      const wheel = move(p, "spin");
      for (let i = 0; i < 5; i++) {
        const arm = at(wheel, 0, 0, 1, i * 72);
        line(arm, "M-60-39Q-47-58-23-64", "#ed9540", 6);
        line(arm, "M-50-48l16-9", "#ffe88e", 3);
        glint(arm, 0, -69, i % 3, i % 2 ? cream : gold);
      }
    },
    daisy(p) {
      const wheel = move(at(p, 0, -14), "spin");
      for (let i = 0; i < 9; i++) {
        const arm = at(wheel, 0, 0, 1, i * 40);
        const petal = move(at(arm, 0, -71), "bloom", i % 3);
        path(petal, "M0 16C-26-2-4-29 4-14C22-14 16 10 0 16Z", i % 2 ? "#ffd2df" : cream);
        line(petal, "M0 9l4-11", "#f4bc5d");
        oval(arm, 18, -55, 4, 4, gold, "#b2742e", 2);
      }
    },
    cone(p) {
      for (const sign of sides) {
        const tree = move(at(p, sign * 76, 35, sign < 0 ? 0.88 : 1.08), "grow", sign + 1);
        path(tree, "M-8 0v-34H8V0Z", "#ac683c");
        path(tree, "M0-104L24-67H14L32-42H19L39-15H-39L-19-42H-32L-14-67H-24Z", "#46bb8e", ink, 4);
        path(tree, "M0-104L24-67Q0-58-24-67Z", "#92df7d");
        line(tree, "M-19-42Q0-36 19-42", "#257056");
        glint(tree, 0, -105, 2);
      }
    },
    ladybug(p) {
      const trail = line(p, "M-32 0C-140 11-107-129-40-69C-10-42-79-23-45-84Q-23-121 36-103", "#37866a", 5);
      trail.setAttribute("class", "tr-fx-trail");
      trail.setAttribute("stroke-dasharray", "3 12");
      heart(p, 58, -104, 1.36, 1);
      heart(p, 90, -71, 0.88, 2);
      glint(p, 34, -62, 2);
    },
    bottle(p) {
      const mail = move(at(p, -9, -91, 1, -12), "pop");
      path(mail, "M-38-23H38V23H-38Z", cream, ink, 4);
      line(mail, "M-37 22L-9-2M37 22L9-2", "#ba8649");
      path(mail, "M-38-23L0 7L38-23Z", "#ffdfa4");
      heart(mail, 0, 4, 0.7, 0);
      glint(p, 66, -72, 1);
      bubble(p, -75, -43, 0.74, 1);
      bubble(p, 51, -28, 0.85, 2);
    },
    boat(p) {
      for (let i = 0; i < 2; i++) {
        const wave = move(at(p, 0, 36 + i * 17), "drift", i * 2);
        const crest = "M-106 0q13 14 26 0t26 0t26 0t26 0t26 0t26 0t26 0t26 0";
        line(wave, crest, cream, 10);
        line(wave, crest, i ? sea : "#59d9d6", 6);
        const bird = move(at(p, i ? 41 : -39, i ? -101 : -70, i ? 1 : 0.7, -8), "drift", i * 2);
        const wings = "M-26-6Q-10-9 0 8Q10-9 26-6";
        line(bird, wings, ink, 10);
        line(bird, wings, cream, 5);
      }
    },
    lighthouse(p) {
      const beam = move(at(p, 0, -19), "sweep");
      for (const sign of sides) {
        const side = mirror(beam, sign);
        path(side, "M10 0L134-33Q150 0 134 33Z", "#ffde568c", "#f5b547", 2);
        path(side, "M10 0L134-12V12Z", "#fffad2aa", "none");
      }
      glint(p, -94, -81, 1);
      glint(p, 119, -67, 2);
    },
    nuke(p) {
      ring(p, 37, 107, "#fa906a");
      const plume = move(at(p, 0, -12), "grow");
      path(plume, "M-32 0Q-1-14-23-59H23Q1-14 32 0Q0-9-32 0Z", "#ffae66", ink, 4);
      oval(plume, 0, -27, 38, 7, "#ffda90", ink);
      line(plume, "M-20-28h30", cream, 4);
      const cap = move(at(plume, 0, -80), "bloom");
      path(cap, "M-54 22C-88 28-91-19-62-20Q-54-48-27-41C-17-63 23-59 32-39Q58-46 66-17C96-10 80 31 53 23Q33 43 6 29Q-17 42-31 27Q-46 35-54 22Z", "#ff9573", ink, 4);
      path(cap, "M-73-5Q-71-17-58-16Q-50-42-23-35Q2-66 28-34Q55-42 61-13Q75-10 72 4Q65 15 51 9Q38 23 22 14Q0 25-20 15Q-42 23-50 10Q-71 15-73-5Z", "#ffda84", "none");
      line(cap, "M-50-20q5-11 18-10M-17-33q11-13 26-8", cream, 6);
      face(cap, 0, -6);
      shower(p, [gold, mint, lilac, coral, "#ffb9d3"]);
    },
    hole(p) {
      const sky = at(p, 0, 0, 0.9, -16);
      const disc = svg(sky, "g", { transform: "scale(1 .54)" });
      const spiral = move(disc, "vortex");
      for (const sign of sides) {
        const arm = at(spiral, 0, 0, 1, sign * 90);
        path(arm, "M-121 6C-124-149 82-135 87-30C58-119-103-106-121 6Z", sign > 0 ? lilac : "#53d9d6", "#6555ad");
        line(arm, "M-121-46Q-94-116-26-122", sign > 0 ? "#f6a6da" : "#879bff", 5);
      }
      for (let i = 0; i < 3; i++) {
        const arm = at(p, 0, 0, 0.8, 120 * i);
        const star = move(arm, "pull", i);
        path(star, "M0-113L5-103L16-102L8-94L10-82L0-88L-10-82L-8-94L-16-102L-5-103Z", i === 1 ? mint : gold, "#493e86");
      }
    },
    ufo(p) {
      const beam = move(at(p, 0, 15), "grow");
      path(beam, "M-18 0L-60 58Q0 84 60 58L18 0Z", "#5dfcee80", "#4faaa8", 2.5);
      path(beam, "M-7 1L-27 66Q0 75 27 66L7 1Z", "#e3ffccaa", "none");
      for (let i = 0; i < 3; i++) {
        const halo = move(at(p, 0, 74 - i * 20, 1 - i * 0.2), "lift", i);
        oval(halo, 0, 0, 59, 9, "none", "#259baa", 7);
        oval(halo, 0, 0, 59, 9, "none", "#e0fff4", 4);
      }
      glint(p, -66, -12, 0, mint);
      glint(p, 69, -31, 2);
    },
    duck(p) {
      ring(p, 38, 108, sea);
      for (const sign of sides) {
        const duck = move(at(mirror(p, sign), -74, 6), "bob", sign + 1);
        path(duck, "M-19 7Q-34-9-9 0C-21-26 24-30 19-4Q27 25-5 21Q-17 21-19 7Z", "#ffe065");
        path(duck, "M18-7L29-3L19 1Z", "#ff9272");
        oval(duck, 10, -8, 3, 3, ink);
        line(duck, "M-11 6q6 9 13 1", "#dc9232");
      }
      const note = move(at(p, 35, -66, 1, 14), "float");
      path(note, "M0 0V-33Q3-28 17-25L17-14L5-19V0Z", mint);
      oval(note, -5, 2, 10, 8, mint, ink);
    },
    ghost(p) {
      const spirit = move(at(p, -6, -83), "float");
      path(spirit, "M-32 28V-8C-32-53 33-51 33-6Q32 23 47 19Q42 40 21 31L10 22L0 33L-15 24Z", "#e3daff", "#4f4b79", 4);
      path(spirit, "M-28 14V-10C-28-46 26-42 27-10Q22 17-3 17L-14 13L-22 19Z", "#fffaff", "none");
      face(spirit, -2, -8);
      glint(p, 63, -89, 1, lilac);
      glint(p, -66, -57, 2, mint);
    },
    clock(p) {
      for (const sign of sides) {
        const sound = mirror(p, sign);
        for (let i = 0; i < 3; i++) {
          const arc = move(at(sound, 49 + 18 * i, -16, 1 + i * 0.28), "chime", i);
          line(arc, "M0-21Q18 0 0 21", ink, 9);
          line(arc, "M0-21Q18 0 0 21", i === 1 ? coral : gold, 5);
        }
      }
      const bell = move(at(p, 0, -81), "rock");
      oval(bell, 0, 17, 7, 7, coral, ink);
      path(bell, "M-23 14Q-16 6-16-5C-15-28 15-28 16-5Q16 6 23 14Z", gold, ink, 4);
      line(bell, "M-9-3q0-7 6-9", cream, 5);
    },
    egg(p) {
      const baby = move(at(p, 0, -75), "pop");
      for (const sign of sides) {
        const ear = mirror(baby, sign);
        path(ear, "M13-15Q14-36 31-42L27-12Z", gold);
        path(ear, "M18-9Q47-31 50-21Q45 1 22 3Z", mint);
      }
      path(baby, "M-32-3Q-32-25 0-25Q32-25 32-3Q42 32 0 32Q-42 32-32-3Z", "#8cecc1", ink, 4);
      oval(baby, 0, 14, 25, 14, "#fff5c3");
      line(baby, "M-13-2v2m26-2v2", ink, 6);
      line(baby, "M-5 12v1m10-1v1", ink, 4);
      line(baby, "M-10 20q10 6 20 0", ink);
      bubble(p, -74, -56, 0.86, 2);
      bubble(p, 66, -32, 1.08, 0);
      bubble(p, 90, -89, 0.54, 1);
    },
    glove(p) {
      const punch = move(at(p, 0, -74, 1, -9), "punch");
      const burst = "M-67 20L-45-2L-78-29L-29-22L-28-54L1-29L24-60L31-23L75-35L52-5L80 14L35 15L20 39L-4 18L-41 34L-32 13Z";
      path(punch, burst, coral, ink, 4);
      path(at(punch, 0, 0, 0.73), burst, gold, "none");
      line(punch, "M5-28L1-7M-2 5h0", ink, 10);
      for (const sign of sides) {
        const side = mirror(p, sign);
        glint(side, 105, -48, sign + 1);
        glint(side, 72, 3, 2, coral);
      }
    },
    toast(p) {
      const arch = move(at(p, 0, 5), "grow");
      [coral, gold, mint, "#75bfff", lilac].forEach((color, i) => {
        const r = 113 - 10 * i;
        line(arch, `M-${r} 0a${r} ${r} 0 0 1 ${2 * r} 0`, color, 10);
      });
      const slice = move(at(p, 0, -110, 1, 12), "pop");
      const bread = "M-31-3C-55-28-9-43 0-35C26-44 55-20 31-3V27Q31 34 24 34H-24Q-31 34-31 27Z";
      path(slice, bread, "#e08a4c", ink, 4);
      path(at(slice, 0, 0, 0.82), bread, "#ffe6b0", "none");
      face(slice, 0, 3);
      glint(p, -121, -42, 2);
      glint(p, 92, -74, 1);
    },
  };

  window.findEffect = (layer, key) => {
    active.get(layer)?.remove();
    if (!Object.hasOwn(draw, key)) {
      active.delete(layer);
      return () => {};
    }
    const scene = svg(layer, "svg", {
      class: "tr-find-fx", viewBox: "0 0 100 100", "aria-hidden": true, focusable: false,
    });
    active.set(layer, scene);
    draw[key](at(scene, 50, 50));
    return () => {
      scene.remove();
      if (active.get(layer) === scene) active.delete(layer);
    };
  };
})();

"use strict";
// Small props are drawn separately so even an imported, single-frame pet can play.
const Pastimes = (() => {
  const care = {
    wash: ["洗澡", "Bath"],
    snack: ["吃鱼", "Fish"],
    meal: ["吃饭", "Rice"],
  };
  const games = {
    ball: ["拍皮球", "Bounce"],
    butterfly: ["逗蝴蝶", "Butterfly"],
    music: ["听音乐", "Music"],
    book: ["看书", "Reading"],
    nap: ["打盹", "Nap"],
    plane: ["纸飞机", "Paper plane"],
    bubbles: ["吹泡泡", "Bubbles"],
    stars: ["萤火灯", "Fireflies"],
    fireworks: ["放烟花", "Fireworks"],
  };
  const names = {
    ...games,
    ...care,
    shift: ["值班", "On duty"],
    sprout: ["园艺", "Gardening"],
  };
  const duration = (key) =>
    key === "wash" ? 4800 : Object.hasOwn(care, key) ? 3800 : 5600;
  const poses = {
    shift: "work",
    sprout: "work",
    wash: "wash",
    snack: "eat",
    meal: "eat",
    ball: "pet",
    butterfly: "reply",
    music: "success",
    book: "work",
    nap: "idle",
    plane: "reply",
    bubbles: "pet",
    stars: "idle",
    fireworks: "success",
  };
  const tau = 2 * Math.PI;
  function show(host, key) {
    const canvas = document.createElement("canvas");
    canvas.className = "pet-props";
    canvas.setAttribute("aria-hidden", "true");
    canvas.width = 360;
    const caring = Object.hasOwn(care, key);
    if (caring) canvas.classList.add("care-props");
    canvas.height = caring ? 240 : 324;
    const c = canvas.getContext("2d");
    c.scale(2, 2);
    c.lineCap = "round";
    c.lineJoin = "round";
    function oval(x, y, w, h, color, outline) {
      c.beginPath();
      c.ellipse(x, y, w, h, 0, 0, tau);
      c.fillStyle = color;
      c.fill();
      if (outline) {
        c.strokeStyle = outline;
        c.lineWidth = 1.3;
        c.stroke();
      }
    }
    function path(d, fill, stroke, width = 1.4) {
      const shape = new Path2D(d);
      if (fill) {
        c.fillStyle = fill;
        c.fill(shape);
      }
      if (stroke) {
        c.strokeStyle = stroke;
        c.lineWidth = width;
        c.stroke(shape);
      }
    }
    function at(x, y, angle, scale, fn) {
      c.save();
      c.translate(x, y);
      c.rotate(angle);
      c.scale(scale, scale);
      fn();
      c.restore();
    }
    const spark = (x, y, size, color) =>
      at(x, y, 0, size, () =>
        path(
          "M0 -7 Q1 -1 6 0 Q1 1 0 7 Q-1 1 -6 0 Q-1 -1 0 -7",
          color,
          "#fff9df",
          0.8,
        ),
      );
    // Care props share a 180 × 120 drawing area anchored at the pet's feet.
    const clamp = (n) => Math.min(1, Math.max(0, n));
    function ease(n) {
      const u = clamp(n);
      return u * u * (3 - 2 * u);
    }
    function bath(t) {
      const enter = ease(t / 0.36),
        exit = ease((t - 3.9) / 0.48);
      // Hide feet behind the tub even for full-height imported sprites.
      host.style.setProperty("--bath-cut", 16 * (enter - exit) + "%");
      const bob = Math.sin(5 * t);
      const rim = "#2f788b";
      c.save();
      c.globalAlpha = enter * (1 - exit);
      c.translate(0, 36 * (1 - enter + exit));
      // The shower swings in, sprays in arcs and turns off before the rinse.
      at(33, 16 + 2 * bob, -0.48 + 0.12 * Math.sin(3 * t), 1, () => {
        path("M-16 14V-4Q-16 -12 -8 -12H-6Q0 -12 0 -6V0", null, rim, 6);
        path("M-16 14V-4Q-16 -12 -8 -12H-6Q0 -12 0 -6V0", null, "#a6e1ee", 3);
        path("M-11 3Q-10 -5 0 -5T11 3Z", "#83ccda", rim);
        path("M-12 3H12", null, "#225869", 3);
        for (let j = -8; j <= 8; j += 4) oval(j, 3, 1, 0.7, "#f3ffff");
      });
      for (let i = 0; i < 18; i++) {
        const age = t - 0.2 - i * 0.035;
        if (age < 0) continue;
        const u = (age % 0.63) / 0.63;
        if (t - 0.63 * u > 3.16) continue;
        const x = 26 + 4 * (i % 5) + (14 + (i % 4) * 5) * u;
        const y = 22 + 22 * u + 36 * u * u + 2 * bob;
        at(x, y, -0.46 + 0.28 * u, 1, () => {
          path("M0 -3V2", null, "#52bce5", 2.4);
          path("M-.4 -2V0", null, "#e9fcff", 1);
        });
      }
      oval(90, 116, 52, 3, "#17495836");
      for (const x of [57, 123]) oval(x, 111, 6, 5, "#73b5c2", rim);
      path("M34 86Q37 111 59 112H121Q143 111 146 86Z", "#9ce2e6", rim, 1.8);
      path("M40 89Q45 107 63 107H117Q135 107 140 89Z", "#dbfcfa");
      path(
        "M35 91H145A4 4 0 0 0 145 83H35A4 4 0 0 0 35 91Z",
        "#f3ffff",
        rim,
        1.6,
      );
      // Two layers of lather and a floating rubber duck.
      for (const color of ["#92d4ea", "#f6ffff"]) {
        for (let i = 0; i < 15; i++) {
          const x = 38 + i * 7.4;
          const r = 6 + 2 * Math.sin(2.4 * i + t) + (i % 4 === 1 ? 3 : 0);
          const y = 83 - 2 * Math.sin(i * 1.7 + 4 * t);
          oval(x, y, r + (color === "#f6ffff" ? 0 : 1.2), r, color);
        }
      }
      at(130, 74 + bob * 2, bob * 0.12, 1, () => {
        path(
          "M-6 -1Q-14 -4 -10 -10Q-4 -16 1 -9Q3 -5 0 -2Q7 1 12 -4Q13 8 1 8Q-9 8 -6 -1Z",
          "#ffda55",
          "#bb7724",
        );
        path("M-10 -7L-16 -5L-10 -3Z", "#ff8e31", "#c56721");
        oval(-7, -8, 1, 1.4, "#3c3742");
        path("M-2 2Q2 6 7 1", null, "#e59c26");
      });
      for (let i = 0; i < 10; i++) {
        const u = (t * 0.5 + i / 10) % 1;
        const x = (i % 2 ? 138 : 42) + Math.sin(5 * u + 2 * i) * 13;
        const y = 84 - u * 73;
        const r = (4 + (i % 4)) * Math.sin(Math.PI * u);
        if (u > 0.89) spark(x, y, (1 - u) * 8, "#84eafa");
        else {
          oval(x, y, r, r, "#cefbff91", "#72bdd6");
          oval(x - r * 0.3, y - r * 0.4, 0.35 * r, 0.2 * r, "#fff");
        }
      }
      c.restore();
      if (t > 3.45)
        for (let i = 0; i < 6; i++) {
          const a = (t - 3.45 - i * 0.1) / 0.84;
          if (a > 0 && a < 1)
            spark(
              [48, 132, 70, 110, 42, 141][i],
              74 - 17 * (i % 3) - 34 * a,
              1.3 * Math.sin(Math.PI * a),
              "#ffcf42",
            );
        }
    }
    function feed(t) {
      const fish = key === "snack";
      const phase = (t - 0.25) / 0.95;
      const bite = Math.max(0, Math.floor(phase + 0.4));
      const approach = ease(t / 0.4);
      const lift = Math.pow(Math.max(0, Math.cos((phase - 0.55) * tau)), 2);
      const x = 119 + 32 * (1 - approach) - 16 * lift;
      const y = 83 + 16 * (1 - approach) - 18 * lift;
      if (bite < 3)
        at(x, y, -0.16 + 0.35 * lift, approach * (1 - bite * 0.13), () => {
          if (bite) {
            c.beginPath();
            c.rect(-26, -26, 52, 52);
            c.arc(-22 + 13 * (bite - 1), -10, 14, 0, tau);
            c.clip("evenodd");
          }
          if (fish) {
            path(
              "M-21 0Q-7 -19 9 -5L21 -12L18 0L21 12L9 5Q-7 19 -21 0Z",
              "#ffac59",
              "#934d31",
              1.8,
            );
            path("M-19 2Q-5 6 9 2Q-5 15 -19 2Z", "#ffe2a5");
            path(
              "M-9 -7Q-4 0 -9 8M-1 -5L2 -1L-1 3M5 -4L8 0L5 4",
              null,
              "#c56d31",
            );
            oval(-13, -2, 2, 2, "#44312a");
            oval(-13.5, -2.5, 0.65, 0.65, "white");
          } else {
            path(
              "M-17 3L-7 -13Q0 -22 7 -13L17 3Q23 15 11 16H-11Q-23 15 -17 3Z",
              "#fffdf0",
              "#604735",
              1.8,
            );
            path("M-17 7Q-9 14 17 8Q18 15 10 15H-11Q-17 15 -17 7Z", "#f4dfbf");
            path("M-7 2H7V16H-7Z", "#23554b", "#173a32");
            path(
              "M-3 6V12M-10 -1L-8 -3M1 -10L3 -8M9 -3L10 -1",
              null,
              "#b1ad81",
              1.8,
            );
          }
        });
      for (let i = 0; i < 3; i++) {
        const f = (t - 0.82 - 0.95 * i) / 0.56;
        if (f < 0 || f > 1) continue;
        for (let j = 0; j < 5; j++) {
          oval(
            103 + (j - 2) * 16 * f,
            65 - (18 + (j % 3) * 7) * f + 48 * f * f,
            2 * (1 - f),
            2.5 * (1 - f),
            fish ? "#ffbd63" : "#fffbea",
            "#c88848",
          );
        }
      }
      if (t > 2.78) {
        const u = clamp((t - 2.78) / 1.02);
        at(
          127 + 6 * Math.sin(u * 5),
          65 - 43 * u,
          0.14,
          Math.sin(Math.PI * u),
          () => {
            path(
              "M0 10C-24 -5 -7 -15 0 -6C8 -15 23 -4 0 10Z",
              "#ff7581",
              "#fff5df",
              1.8,
            );
            oval(-5, -5, 2, 1.2, "#fff");
          },
        );
        spark(52, 50 - 19 * u, Math.sin(u * Math.PI), "#ffd259");
      }
    }
    const hues = ["#ff855e", "#299f97", "#a47aec", "#ffbf42"];
    function paint(t) {
      c.clearRect(0, 0, 180, 162);
      if (key === "wash") bath(t);
      else if (key === "snack" || key === "meal") feed(t);
      else if (key === "ball") {
        const x = 137 + 14 * Math.sin(t * 2.1),
          h = 76 * Math.abs(Math.sin((t * Math.PI) / 0.77));
        oval(x, 154, 12 - h / 13, 2.2, "#24483b42");
        at(x, 141 - h, t * 3, 1, () => {
          oval(0, 0, 12, 12, "#ff785c", "#8d432b");
          path(
            "M-11 0 Q0 -7 11 0 Q0 7 -11 0M0 -11 Q-7 0 0 11 Q7 0 0 -11",
            "#fff4ce",
          );
          oval(-4, -5, 2.6, 1.7, "#fff9");
        });
        if (h < 22) spark(x - 16, 143, 1 - h / 24, "#ffbf42");
      } else if (key === "butterfly") {
        const point = (a) => [
          90 + 64 * Math.sin(a * 1.85),
          54 + 22 * Math.sin(a * 3.7) + 6 * Math.cos(a * 5),
        ];
        for (let i = 1; i < 6; i++)
          oval(
            ...point(t - 0.075 * i),
            2.2 - i * 0.28,
            2.2 - i * 0.28,
            "#ebad52",
          );
        at(...point(t), 0.42 * Math.cos(t * 3.7), 1, () => {
          c.scale(0.35 + 0.65 * Math.abs(Math.cos(t * 12)), 1);
          for (const sign of [1, -1]) {
            c.save();
            c.scale(sign, 1);
            path(
              "M0 0 C16 -24 24 -5 9 1 C19 9 3 16 0 3Z",
              "#ffaf46",
              "#754027",
            );
            oval(10, -6, 3, 2, "#fff0ad");
            oval(6, 6, 2, 2, "#f5735d");
            path("M0 -4 Q3 -10 5 -9", null, "#724734");
            c.restore();
          }
          oval(0, 1, 1.9, 6, "#684235");
        });
      } else if (key === "music" || key === "nap") {
        for (let i = 0; i < 4; i++) {
          const f = (t * 0.48 + i / 4) % 1;
          const x =
            (key === "nap" || i % 2 ? 135 : 45) + 10 * Math.sin(7 * f + i);
          c.globalAlpha = Math.sin(Math.PI * f);
          at(x, 104 - f * 82, 0.25 * Math.sin(i + 5 * t), 0.6 + f, () => {
            if (key === "nap") path("M-5 -6H5L-5 6H5", null, "#9388ec", 3);
            else {
              path("M-4 4V-7L6 -10V2", null, hues[i], 2.5);
              oval(-7, 5, 4, 3, hues[i]);
              oval(3, 3, 4, 3, hues[i]);
            }
          });
        }
        c.globalAlpha = 1;
        if (key === "nap")
          at(40, 60 + 3 * Math.cos(2 * t), -0.3, 1, () =>
            path("M0 -15A15 15 0 1 0 14 5Q-3 6 0 -15", "#ffdc72", "#cd923a"),
          );
      } else if (key === "shift") {
        oval(90, 144, 33, 4, "#24483b42");
        at(90, 125 + Math.sin(t * 11) * 0.6, 0, 1, () => {
          path(
            "M-28 -12Q-28 -16 -24 -16H24Q28 -16 28 -12L24 14H-24Z",
            "#9bd7ea",
            "#315672",
          );
          path("M-30 14H30L27 18H-27Z", "#e5f7ff", "#315672");
          path("M-10 -3L-3 0L3 -7L9 -3L2 6L-3 7Z", "#fff", "#4f96b0");
        });
        for (let i = 0; i < 3; i++) {
          const f = (t * 0.78 + i / 3) % 1;
          at(
            122 + Math.sin(f * 5) * 7,
            110 - 48 * f,
            -0.2,
            Math.sin(f * Math.PI),
            () => {
              path("M-7 -5H7V5H-7Z", "#fff9da", "#b6864c");
              path("M-7 -5L0 0L7 -5", null, "#b6864c");
            },
          );
        }
      } else if (key === "sprout") {
        at(114, 126, 0, 1, () => {
          oval(0, 19, 16, 3, "#24483b42");
          path("M-12 0H12L9 17H-9Z", "#ee9164", "#954e3c");
          path("M-14 -3H14V2H-14Z", "#ffc090", "#954e3c");
          at(
            0,
            -3,
            0.15 * Math.sin(t * 3),
            0.9 + 0.12 * Math.sin(t * 2),
            () => {
              path("M0 0V-15", null, "#277856", 2);
              path(
                "M0 -10Q-15 -8 -16 -21Q-5 -23 0 -10M0 -14Q0 -27 15 -27Q14 -14 0 -14",
                "#7ccc65",
                "#29724f",
              );
            },
          );
        });
        spark(135, 94, Math.abs(Math.sin(t * 3)), "#ffb82b");
      } else if (key === "book") {
        at(90, 118 + 2 * Math.sin(t * 3), 0, 1, () => {
          path("M-25 -9L0 -4L25 -9V13L0 18L-25 13Z", "#218976", "#174638");
          for (const sign of [-1, 1]) {
            c.save();
            c.scale(sign, 1);
            path("M0 -6Q9 -13 22 -12V8Q10 8 0 14Z", "#fff7de", "#886748");
            path("M5 -3L17 -6M5 1L17 -2M5 5L14 3", null, "#bb9b69");
            c.restore();
          }
          const x = 21 * Math.cos(t * 3);
          path("M0 -6L" + x + " -15V7L0 14Z", "#fffdfa", "#ba9263");
        });
      } else if (key === "plane") {
        const pos = (a) => [
          90 + 68 * Math.sin(a * 1.65),
          56 + 29 * Math.cos(a * 1.65),
        ];
        for (let i = 1; i < 9; i++)
          oval(...pos(t - i * 0.065), 1.7, 1.7, "#52a99d");
        at(...pos(t), -1.65 * t, 1, () => {
          path("M18 0L-14 -11L-8 0L-14 10Z", "#e5faff", "#3e7392");
          path("M17 0L-8 0L-10 9Z", "#77c9f5", "#3e7392");
        });
      } else if (key === "bubbles") {
        for (let i = 0; i < 9; i++) {
          const f = (i / 9 + t * 0.37) % 1;
          const x = (i % 2 ? 134 : 46) + 15 * Math.sin(f * 6 + i),
            y = 132 - f * 114,
            r = 4 + (i % 4) * 2.9;
          if (f > 0.9) {
            spark(x, y, (1 - f) * 16, "#73cbe6");
            continue;
          }
          oval(x, y, r, r, "#a7deff63", "#61b5d7");
          oval(x - r * 0.35, y - r * 0.44, r * 0.32, r * 0.21, "#fff");
        }
      } else if (key === "stars") {
        for (let i = 0; i < 11; i++) {
          const a = i * 2.4 + t * 0.86,
            x = 90 + 64 * Math.cos(a),
            y = 86 + 55 * Math.sin(a);
          c.shadowBlur = 14;
          c.shadowColor = "#ffb02c";
          spark(x, y, 0.75 + 0.51 * Math.sin(i + t * 4), "#ffba36");
        }
        c.shadowBlur = 0;
      } else if (key === "fireworks") {
        for (let i = 0; i < 3; i++) {
          const f = (t * 0.66 + i / 3) % 1;
          c.globalAlpha = 1 - f;
          for (let j = 0; j < 12; j++) {
            const a = (j * tau) / 12,
              r = 34 * Math.sqrt(f);
            spark(
              35 + 55 * i + Math.cos(a) * r,
              40 + (i % 2) * 24 + Math.sin(a) * r + f * f * 17,
              0.6,
              hues[(i + j) % 4],
            );
          }
        }
        c.globalAlpha = 1;
      }
    }
    host.dataset.fun = key;
    host.append(canvas);
    const start = performance.now();
    let timer;
    const tick = () => {
      if (!canvas.isConnected) return;
      const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
      paint(
        reduced && caring
          ? 0.48
          : (performance.now() - start) / 1000 + (caring ? 0 : 0.32),
      );
      if (!reduced) timer = setTimeout(tick, 40);
    };
    tick();
    return () => {
      clearTimeout(timer);
      canvas.remove();
      if (key === "wash") host.style.removeProperty("--bath-cut");
      delete host.dataset.fun;
    };
  }
  return { games, care, names, poses, duration, show };
})();

"use strict";

// Original two-tone illustrations. The rest of the app uses smaller outline
// icons so that a command and a navigation destination remain easy to tell apart.
const navigationArt = {
  projects: [
    ["honey", "M2.5 8V6Q2.5 4 5 4H9L12 7H19Q21.5 7 21.5 9.5V18Q21.5 20 19 20H5Q2.5 20 2.5 18Z"],
    ["cream", "M3 9.5H21V15H3Z"],
    ["gold", "M3 12Q3 11 5 11H19Q21 11 21 13L20.5 18Q20 20 18 20H6Q4 20 3.5 18Z"],
    ["none", "M8 14.5H12"],
  ],
  teams: [
    ["blue", "M9 13Q8 9 12 7T20 8Q23 10 21 15L22 18L18 17Q12 19 9 15Z"],
    ["pool", "M2 10Q2 4 9 4Q16 4 16 10T9 16H8L3 19L4 14Q2 13 2 10Z"],
    ["none", "M6.5 10v.5m5-.5v.5"],
  ],
  find: [
    ["peach", "M14 16L16 14L21 19Q22 20 21 21T18 21Z"],
    ["blue", "M18 10.5A7.5 7.5 0 1 1 3 10.5A7.5 7.5 0 1 1 18 10.5Z"],
    ["none", "M7 10Q7.5 7.5 10 7"],
  ],
  skills: [
    ["iris", "M3 13L12 8L21 13V16L12 21L3 16Z"],
    ["cream", "M3 10L12 5L21 10V13L12 18L3 13Z"],
    ["iris", "M3 8L12 3L21 8L12 13Z"],
    ["none", "M10 7.8H14"],
  ],
  mcp: [
    ["none", "M12 16Q12 21 17 21H20M8 4V8M16 4V8"],
    ["pool", "M5 10V12A7 6 0 0 0 19 12V10Z"],
    ["cream", "M5 7H19Q21 7 21 9T19 11H5Q3 11 3 9T5 7Z"],
    ["none", "M11 14.5H13"],
  ],
  rules: [
    ["cream", "M6 4H18Q20 4 20 6V19Q20 21 18 21H6Q4 21 4 19V6Q4 4 6 4Z"],
    ["peach", "M9 3H15L16 7H8Z"],
    ["none", "M8 11H16M8 15H13"],
  ],
  usage: [
    ["pool", "M3 12Q3 11 4 11H7Q8 11 8 12V20H3Z"],
    ["gold", "M9.5 5Q9.5 4 11 4H13Q14.5 4 14.5 5V20H9.5Z"],
    ["peach", "M16 9Q16 8 17 8H20Q21 8 21 9V20H16Z"],
    ["none", "M2 20H22"],
  ],
  api: [
    ["gold", "M10 10A6 6 0 1 1 14 14L12 16H9V19H6V21H3V17Z"],
    ["cream", "M18 8A1.6 1.6 0 1 1 14.8 8A1.6 1.6 0 1 1 18 8Z"],
  ],
  history: [
    ["blue", "M4 11Q4 4 12 4A8.5 8.5 0 1 1 5 17"],
    ["none", "M2 8L4 12L8 10M12 8V13L15 14.5"],
  ],
  storage: [
    ["iris", "M4 6H20V17Q20 21 12 21T4 17Z"],
    ["cream", "M4 6C4 1.5 20 1.5 20 6S4 10.5 4 6Z"],
    ["none", "M4 12C4 16 20 16 20 12M8 17.4v.1"],
  ],
  pets: [
    ["honey", "M3.5 10Q3 6 4 3L9 6Q12 5 15 6L20 3Q21 5 20.5 10Q24 20 12 20T3.5 10Z"],
    ["none", "M8 11V12M16 11V12M10.5 15Q12 16 13.5 15"],
  ],
  inbox: [
    ["gold", "M9 17Q9 21 12 21T15 17Z"],
    ["peach", "M5.5 11Q5.5 4 12 4T18.5 11Q18.5 13 21 16Q21 18 19 18H5Q3 18 3 16Q5.5 13 5.5 11Z"],
    ["none", "M12 2V4M9 10Q9 8 11 8"],
  ],
};

function navigationIcon(view, fallback) {
  const layers = navigationArt[view];
  if (!layers) return icon(fallback);
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  for (const [color, d] of layers) {
    const shape = document.createElementNS(ns, "path");
    shape.setAttribute("fill", color === "none" ? "none" : "var(--nav-" + color + ")");
    shape.setAttribute("d", d);
    svg.append(shape);
  }
  return svg;
}

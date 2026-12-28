# Turnraft visual design

Turnraft helps developers find, read and copy long conversations across coding agents. The orange kitten in a paper boat identifies Turnraft. Keep agent logos intact so people can quickly tell which agent owns a conversation.

## Interface

- Use the system font for messages and controls. Reserve the rounded display face for the wordmark. Keep code selectable, monospaced and free of decorative overlays.
- Use the existing color variables in `ui/app.css` for light and dark mode. The teal accent marks active controls. Pair selected states with a border or a change of weight and expose them to assistive technology.
- Draw navigation icons on a 24-unit grid in `ui/navigation.js`. Use the shared ink outline and flat fills from `ui/harbor.css`. Commands inside a view use simple line icons.
- Keep the illustrated harbor in spare space below projects. A long project list gets the full height. All destinations should fit at 820 × 540 with accessible names and hover titles. Respect reduced motion and forced colors.

## Rebuilding icons

Edit `ui/mark.svg` and regenerate the tracked desktop icons with Tauri CLI 2. Inspect the 32 px output and the full-size icon before committing.

```sh
out=$(mktemp -d)
cargo tauri icon ui/mark.svg -o "$out"
for name in 32x32.png 128x128.png 128x128@2x.png icon.png icon.icns icon.ico
do
  cp "$out/$name" src-tauri/icons/
done
```

## Previewing changes

After the browser test setup in [CONTRIBUTING.md](CONTRIBUTING.md), run `node scripts/check_brand.cjs target/release/turnraft`. It uses a temporary home with synthetic conversations and writes four previews to `target/brand-*.png`. Review the compact and dark variants too. Copy the overview and English previews to `docs/project-overview.png` and `docs/project-overview-en.png` for the two READMEs. Keep private session content out of documentation.

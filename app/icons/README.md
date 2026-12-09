# App icons

Source: `Noesis.svg`, the Noesis logo (vector, 573 × 745, GPL-3.0-or-later like the rest of Noesis).

`tauri icon` needs a square image, so a wrapper SVG puts the logo's paths centred into a square `viewBox`; the
desktop sizes generated from it are kept (`32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.png`, `icon.ico`,
`icon.icns`):

```sh
node -e 'const s=require("fs").readFileSync("app/icons/Noesis.svg","utf8");
  const inner=s.replace(/^[\s\S]*?<svg[^>]*>/,"").replace(/<\/svg>\s*$/,"");
  require("fs").writeFileSync("noesis-square.svg", `<svg xmlns="http://www.w3.org/2000/svg" width="1024"
  height="1024" viewBox="-123.5 -37.5 820 820">${inner}</svg>`)'
pnpm -C ui exec tauri icon ../noesis-square.svg -o <temporary folder>
```

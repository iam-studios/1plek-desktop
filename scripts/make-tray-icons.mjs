// The Mac menu-bar icon: a small calendar with today's date (like
// Fantastical). 31 template images (black on transparent; macOS colours them
// for light and dark menu bars). Run once after changing the design:
//   NODE_PATH=../1plek/node_modules node scripts/make-tray-icons.mjs
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const sharp = require('sharp');
const out = new URL('../src-tauri/icons/tray/', import.meta.url).pathname;
mkdirSync(out, { recursive: true });

const S = 64;
for (let day = 1; day <= 31; day++) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${S}" height="${S}" viewBox="0 0 64 64">
  <defs><clipPath id="c"><rect x="5" y="8" width="54" height="51" rx="11"/></clipPath></defs>
  <rect x="5" y="8" width="54" height="51" rx="11" fill="none" stroke="#000" stroke-width="5"/>
  <rect x="5" y="8" width="54" height="14" fill="#000" clip-path="url(#c)"/>
  <text x="32" y="51.5" text-anchor="middle" font-family="Helvetica Neue, Helvetica, Arial" font-weight="700"
    font-size="27" fill="#000">${day}</text>
</svg>`;
  await sharp(Buffer.from(svg)).png().toFile(`${out}day-${day}.png`);
}
console.log('ok', out);

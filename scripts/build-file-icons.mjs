// Copies only the icons named in fileIconMap.json out of the Material Icon Theme pack (MIT,
// https://github.com/material-extensions/vscode-material-icon-theme), so the app doesn't carry
// the whole pack. Run with `bun run icons` after changing the map.
import { readFileSync, writeFileSync } from 'node:fs';

const pack = JSON.parse(readFileSync('node_modules/@iconify-json/material-icon-theme/icons.json', 'utf8'));
const map = JSON.parse(readFileSync('src/lib/utils/fileIconMap.json', 'utf8'));

const GRAY = '#90a4ae';

// The pack's plain folder is brown with a bar across it, and it has no plain file, so these
// use the folder outlines it gives every other folder, in a quieter color.
function plainFolder(packName) {
  const outline = pack.icons[packName].body.match(/ d="([^"]+)"/)[1];
  return { body: `<path fill="${GRAY}" d="${outline}"/>` };
}
const plain = {
  folder: plainFolder('folder-base'),
  'folder-open': plainFolder('folder-base-open'),
  file: {
    body:
      `<path fill="${GRAY}" d="M4 1.5h5a1 1 0 0 1 .7.3l3.5 3.5a1 1 0 0 1 .3.7V13.5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-11a1 1 0 0 1 1-1"/>` +
      `<path fill="#cfd8dc" d="M9 1.5a1 1 0 0 1 .7.3l3.5 3.5a1 1 0 0 1 .3.7H10a1 1 0 0 1-1-1z"/>`,
  },
};

const wanted = new Set([...Object.values(map.fileNames), ...Object.values(map.extensions)]);
for (const icon of Object.values(map.folders)) {
  wanted.add(icon);
  wanted.add(`${icon}-open`);
}

const icons = { ...plain };
const missing = [];
for (const name of [...wanted].sort()) {
  if (!pack.icons[name]) {
    missing.push(name);
    continue;
  }
  // Some have a version for light backgrounds, which the app picks by adding "-light".
  for (const variant of [name, `${name}-light`]) {
    const icon = pack.icons[variant];
    if (!icon) continue;
    const { body, left = 0, top = 0, width = 16, height = 16 } = icon;
    const viewBox = `${left} ${top} ${width} ${height}`;
    icons[variant] = viewBox === '0 0 16 16' ? { body } : { body, viewBox };
  }
}
if (missing.length) throw new Error(`Not in the icon pack: ${missing.join(', ')}`);

writeFileSync('src/lib/utils/fileIconData.json', `${JSON.stringify(icons)}\n`);
console.log(`${Object.keys(icons).length} icons`);

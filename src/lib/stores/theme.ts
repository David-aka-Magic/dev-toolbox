import { derived, get, writable } from 'svelte/store';
import { browser } from '$app/environment';
import { newId, uniqueName } from '$lib/devutils/palettes';
import { palettes } from '$lib/stores/paletteStore';
import {
  BUILT_IN_THEMES,
  MAIN_SLOTS,
  THEME_VARS,
  cleanThemes,
  isDarkColor,
  linkedColor,
  opaqueHex,
  parseColor,
  resolveTheme,
  type ColorRef,
  type CustomTheme,
} from '$lib/themes/themeModel';

const THEME_KEY = 'theme';
const CUSTOM_KEY = 'custom-themes';
/** Read by src/app.html, to have the right background before the app has loaded. */
const BACKGROUND_KEY = 'theme-background';

function loadCustomThemes(): CustomTheme[] {
  if (!browser) return [];
  try {
    return cleanThemes(JSON.parse(localStorage.getItem(CUSTOM_KEY) ?? '[]'));
  } catch {
    return [];
  }
}

/** A built-in theme's name, or a custom theme's id. */
export const theme = writable<string>((browser && localStorage.getItem(THEME_KEY)) || 'dark');
export const customThemes = writable<CustomTheme[]>(loadCustomThemes());

/** The custom theme in use, or null when a built-in one is. */
export const activeCustomTheme = derived([theme, customThemes], ([$theme, $themes]) => $themes.find((t) => t.id === $theme) ?? null);

/** The CSS variables of the custom theme in use, or null when a built-in one is. */
export const activeThemeColors = derived([activeCustomTheme, palettes], ([$active, $palettes]) =>
  $active ? resolveTheme($active, $palettes) : null,
);

/** Whether things drawn for a light background should be used, like file icons. */
export const isLightTheme = derived([theme, activeThemeColors], ([$theme, $colors]) => {
  if (!$colors) return $theme === 'light';
  const background = parseColor($colors['--bg-main']);
  return !!background && !isDarkColor(background);
});

/** Dropdown options for every theme. */
export const themeOptions = derived(customThemes, ($themes) => [
  ...BUILT_IN_THEMES,
  ...$themes.map((t) => ({ value: t.id, label: t.name })),
]);

/** Keeps the background for the next start. Does nothing before the page has its styles. */
export function saveBackground() {
  const background = getComputedStyle(document.documentElement).getPropertyValue('--bg-main').trim();
  if (background) localStorage.setItem(BACKGROUND_KEY, background);
}

if (browser) {
  const root = document.documentElement;

  theme.subscribe((value) => localStorage.setItem(THEME_KEY, value));
  customThemes.subscribe((list) => localStorage.setItem(CUSTOM_KEY, JSON.stringify(list)));

  const apply = () => {
    const colors = get(activeThemeColors);
    for (const cssVar of THEME_VARS) root.style.removeProperty(cssVar);
    if (colors) {
      root.setAttribute('data-theme', 'custom');
      for (const [cssVar, value] of Object.entries(colors)) root.style.setProperty(cssVar, value);
    } else {
      // A custom theme that's gone looks like the default rather than showing nothing.
      const name = get(theme);
      root.setAttribute('data-theme', BUILT_IN_THEMES.some((t) => t.value === name) ? name : 'dark');
    }
    saveBackground();
  };
  theme.subscribe(apply);
  activeThemeColors.subscribe(apply);

  // Keeps each color's fallback up to date, so that deleting a palette color changes nothing.
  palettes.subscribe((list) => {
    const themes = get(customThemes);
    let changed = false;
    const next = themes.map((t) => {
      const colors = { ...t.colors };
      for (const [cssVar, ref] of Object.entries(colors)) {
        const value = linkedColor(ref, list)?.color.value;
        if (value && value !== ref.value) {
          colors[cssVar] = { ...ref, value };
          changed = true;
        }
      }
      return { ...t, colors };
    });
    if (changed) customThemes.set(next);
  });

  // Another window of the app changed them: follow along.
  window.addEventListener('storage', (e) => {
    if (e.key === THEME_KEY && e.newValue && e.newValue !== get(theme)) theme.set(e.newValue);
    if (e.key === CUSTOM_KEY) customThemes.set(loadCustomThemes());
  });
}

export function toggleTheme() {
  theme.update((current) => (current === 'dark' ? 'light' : 'dark'));
}

/** Makes a theme from the colors on screen right now, and starts using it. */
export function createTheme(): string {
  const style = getComputedStyle(document.documentElement);
  const colors: Record<string, ColorRef> = {};
  for (const { cssVar } of MAIN_SLOTS) colors[cssVar] = { value: opaqueHex(style.getPropertyValue(cssVar)) };
  return addTheme('My theme', colors);
}

export function duplicateTheme(id: string): string | null {
  const original = get(customThemes).find((t) => t.id === id);
  return original ? addTheme(`${original.name} copy`, structuredClone(original.colors)) : null;
}

function addTheme(name: string, colors: Record<string, ColorRef>): string {
  const list = get(customThemes);
  const created: CustomTheme = { id: `custom-${newId()}`, name: uniqueName(name, list.map((t) => t.name)), colors };
  customThemes.set([...list, created]);
  theme.set(created.id);
  return created.id;
}

export function renameTheme(id: string, name: string) {
  const trimmed = name.trim();
  if (!trimmed) return;
  customThemes.update((list) => list.map((t) => (t.id === id ? { ...t, name: trimmed } : t)));
}

export function deleteTheme(id: string) {
  customThemes.update((list) => list.filter((t) => t.id !== id));
  if (get(theme) === id) theme.set('dark');
}

/** Sets one of a theme's colors. Null takes an advanced color back to being worked out. */
export function setThemeColor(id: string, cssVar: string, ref: ColorRef | null) {
  customThemes.update((list) =>
    list.map((t) => {
      if (t.id !== id) return t;
      const colors = { ...t.colors };
      if (ref) colors[cssVar] = ref;
      else delete colors[cssVar];
      return { ...t, colors };
    }),
  );
}

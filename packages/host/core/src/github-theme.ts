// GitHub's look for pages GitHub itself shows, such as a pull request's Artifacts tab: GitHub's own colours as a theme
// seed, the app theme (app-theme.ts) derives the rest from, and GitHub's corner radii.

import type {ColorMode, ThemeTokenName} from '@githubnext/projections-renderer-sdk/protocol'
import {githubRadii} from './constants.js'
import {themeSeedTokens, type ThemeSeed} from './theme-seed.js'

const sans =
  '-apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"'
const mono = 'ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace'

/**
 * GitHub's light and dark default themes, by their design-token names: `bgColor-default`, `fgColor-default`,
 * `fgColor-muted`, `borderColor-default`, `fgColor-accent` and `borderColor-accent-emphasis` (the focus outline), and its
 * sans-serif and monospace stacks without Mona Sans, which a page without GitHub's fonts doesn't have.
 */
export const githubThemeSeed: ThemeSeed = {
  light: {
    background: '#ffffff',
    text: '#1f2328',
    muted: '#59636e',
    border: '#d1d9e0',
    accent: '#0969da',
    focus: '#0969da',
    sans,
    mono,
  },
  dark: {
    background: '#0d1117',
    text: '#f0f6fc',
    muted: '#9198a1',
    border: '#3d444d',
    accent: '#4493f8',
    focus: '#1f6feb',
    sans,
    mono,
  },
}

/** Renderer theme token overrides for GitHub's look in `colorMode`: the seed's, and GitHub's corner radii. */
export function githubThemeTokens(colorMode: ColorMode): Partial<Record<ThemeTokenName, string>> {
  return {...themeSeedTokens(githubThemeSeed, colorMode), ...githubRadii}
}

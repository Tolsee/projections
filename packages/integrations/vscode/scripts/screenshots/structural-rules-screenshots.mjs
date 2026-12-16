// Screenshots of structural rules in real VS Code, Dark Modern and Light Modern (1440×900), for
// docs/design/images/desktop-surfaces/: the Testing view after a run, with the projection's Rules check, its rule
// tests (one expecting the wrong thing, its diff in the peek) and their coverage check (rules-testing-*); Problems
// after Enforce Structural Rules, with the rules file open on a required rule's violation and an advisory rule's
// (rules-problems-*); a projection tab on Current state with the summary bar's figure and the verification's panel
// open (rules-panel-*), with the Definition view's Rules row and its icon (rules-definition-*); and the tab's notice
// once the rules file doesn't load (rules-notice-*).
//   node scripts/screenshots/structural-rules-screenshots.mjs [output directory] [rules-testing-dark,…]
import {writeFile} from 'node:fs/promises'
import {createRequire} from 'node:module'
import {join} from 'node:path'
import {fileURLToPath} from 'node:url'
import {createDemoRepository} from '../../test/smoke/demo-repo.mjs'
import {cli, command, inspectorFrame, launch} from './electron.mjs'

const require = createRequire(import.meta.url)
const {rulesPath, testsPath, rules, testsFile} = require('../../test/smoke/rules-fixture.cjs')

const noop = () => undefined
const wait = ms =>
  new Promise(resolve => {
    setTimeout(resolve, ms)
  })

const output = process.argv[2] || fileURLToPath(new URL('../../../../../docs/design/images/desktop-surfaces/', import.meta.url))
const only = process.argv[3]?.split(',')
const repository = await createDemoRepository(cli)
await writeFile(join(repository, rulesPath), rules)
// The second case expects a violation the rule doesn't report, so the run shows a failure and its diff.
await writeFile(
  join(repository, testsPath),
  testsFile({
    'web-skips-billing': "{outcome: violation, violations: [{from: 'workspace:./packages/web', to: 'workspace:./packages/api'}]}",
  }),
)
const themes = [
  {suffix: 'dark', theme: 'Default Dark Modern', kind: 'dark'},
  {suffix: 'light', theme: 'Default Light Modern', kind: 'light'},
]
const wanted = name => !only || only.includes(name)

/** Drags the side bar's edge so it is `width` px wide. */
async function sideBarWidth(window, width) {
  const box = await window.locator('.part.sidebar').boundingBox()
  if (!box || Math.abs(box.width - width) < 2) return
  const y = box.y + box.height / 2
  await window.mouse.move(box.x + box.width - 1, y)
  await window.mouse.down()
  await window.mouse.move(box.x + width - 1, y, {steps: 8})
  await window.mouse.up()
  await wait(300)
}

/** Opens a workspace file in the editor with Quick Open. */
async function open(window, name) {
  await window.keyboard.press(process.platform === 'darwin' ? 'Meta+P' : 'Control+P')
  await window.locator('.quick-input-widget input').fill(name)
  await window.locator('.quick-input-list .monaco-list-row', {hasText: name}).first().waitFor()
  await window.keyboard.press('Enter')
  await window.locator('.monaco-editor .view-lines').first().waitFor()
}

for (const {suffix, theme, kind} of themes) {
  const {app, window} = await launch({repository, theme, kind})
  try {
    if (wanted(`rules-testing-${suffix}`)) {
      // The Testing view after a run: Packages with its checks, Rules among them, its rule tests' cases and coverage.
      await command(window, 'View: Show Testing')
      await sideBarWidth(window, 380)
      const tests = window.locator('.part.sidebar')
      const projection = tests.locator('.monaco-list-row', {hasText: 'Packages'}).first()
      await projection.waitFor({timeout: 60_000})
      if ((await projection.getAttribute('aria-expanded')) === 'false') await projection.locator('.monaco-tl-twistie').click()
      await tests.locator('.monaco-list-row', {hasText: 'Every rule fires'}).first().waitFor({timeout: 60_000})
      // Run once the view lists them.
      await command(window, 'Test: Run All Tests')
      await tests
        .locator('.monaco-list-row', {hasText: 'the web app through the API conforms'})
        .locator('.codicon-testing-failed-icon')
        .waitFor({timeout: 240_000})
      await tests.locator('.monaco-list-row', {hasText: 'Rules'}).locator('[class*="codicon-testing-"]').first().waitFor({timeout: 240_000})
      await wait(2000)
      // The failed case's message, its expectation beside what the rule found, peeked in the tests file.
      await tests.locator('.monaco-list-row', {hasText: 'the web app through the API conforms'}).first().dblclick()
      await window.locator('.monaco-editor .peekview-widget, .test-output-peek').first().waitFor({timeout: 30_000}).catch(noop)
      await wait(2500)
      await window.mouse.move(900, 450)
      await window.screenshot({path: join(output, `rules-testing-${suffix}.png`)})
      console.log(`rules-testing-${suffix}`)
      await window.keyboard.press('Escape')
    }
    if (wanted(`rules-problems-${suffix}`)) {
      // Problems after Enforce Structural Rules, the rules file open on what they found.
      await command(window, 'Projections: Enforce Structural Rules')
      await window.locator('.notifications-toasts .notification-toast', {hasText: 'packages:'}).first().waitFor({timeout: 240_000})
      await command(window, 'Notifications: Clear All Notifications')
      await command(window, 'View: Close All Editors')
      await open(window, 'rules.yaml')
      await command(window, 'View: Focus Problems (Errors, Warnings, Infos)')
      await window.locator('.markers-panel .monaco-list-row', {hasText: 'web-skips-billing'}).first().waitFor({timeout: 30_000})
      await wait(1500)
      await window.mouse.move(900, 300)
      await window.screenshot({path: join(output, `rules-problems-${suffix}.png`)})
      console.log(`rules-problems-${suffix}`)
      await command(window, 'View: Close Panel')
    }
    if (wanted(`rules-panel-${suffix}`)) {
      // A projection tab on Current state, one revision, which its rules judge: its figure, and the panel opened.
      await command(window, 'View: Close All Editors')
      await command(window, 'View: Show Projections')
      await sideBarWidth(window, 300)
      const sidebar = window.locator('.part.sidebar')
      await sidebar.locator('.monaco-list-row', {hasText: 'Current state'}).first().click()
      await sidebar.locator('.monaco-list-row', {hasText: 'Packages'}).first().click()
      const frame = await inspectorFrame(window)
      await frame.locator('[data-host-ui="vscode"] .phv-root[data-renderer-status="ready"]').first().waitFor({timeout: 120_000})
      const figure = frame.locator('.phv-verification-open').first()
      await figure.waitFor({timeout: 120_000})
      await wait(3000)
      await figure.click()
      await frame.locator('.phv-verification-popover [data-item-violations]').first().waitFor({timeout: 10_000})
      await wait(800)
      await window.screenshot({path: join(output, `rules-panel-${suffix}.png`)})
      console.log(`rules-panel-${suffix}`)
      await window.keyboard.press('Escape')
    }
    if (wanted(`rules-definition-${suffix}`)) {
      // The Definition view following the tab: its Rules row, the rules' icon beside the parts', with its tests under it.
      const sidebar = window.locator('.part.sidebar')
      const header = title => sidebar.locator('.pane-header', {hasText: new RegExp(`^\\s*${title}`)}).first()
      for (const [title, expanded] of [
        ['Viewing', false],
        ['Projections', false],
        ['Suggested', false],
        ['Definition', true],
      ]) {
        const found = header(title)
        await found.waitFor({timeout: 30_000})
        if (((await found.getAttribute('aria-expanded')) === 'true') !== expanded) await found.click()
        await wait(300)
      }
      await sidebar.locator('.monaco-list-row', {hasText: 'rules.test.yaml'}).first().waitFor({timeout: 30_000})
      await window.mouse.move(900, 450)
      await wait(1000)
      const box = await sidebar.boundingBox()
      const top = (await header('Definition').boundingBox()).y
      // To just under the last row, the rules' tests.
      const last = await sidebar.locator('.monaco-list-row', {hasText: 'rules.test.yaml'}).first().boundingBox()
      const bottom = last.y + last.height + 8
      await window.screenshot({
        path: join(output, `rules-definition-${suffix}.png`),
        clip: {x: box.x, y: top, width: box.width, height: bottom - top},
      })
      console.log(`rules-definition-${suffix}`)
    }
    if (wanted(`rules-notice-${suffix}`)) {
      // Rules that don't load: the tab still shows the extraction, and its notice says why they couldn't be enforced.
      await writeFile(join(repository, rulesPath), 'format: projections.rules\nversion: 0\nrules: nope\n')
      await command(window, 'Projections: Refresh Projection')
      const frame = await inspectorFrame(window)
      await frame.locator('.phv-notices', {hasText: "couldn't be enforced"}).first().waitFor({timeout: 120_000})
      await wait(1500)
      await window.screenshot({path: join(output, `rules-notice-${suffix}.png`)})
      console.log(`rules-notice-${suffix}`)
      await writeFile(join(repository, rulesPath), rules)
    }
  } catch (error) {
    // What the window showed when it failed, for debugging (not committed).
    await window.screenshot({path: `failed-rules-${suffix}.png`}).catch(noop)
    throw error
  } finally {
    await app.close()
  }
}

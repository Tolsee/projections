// Runs inside VS Code's extension host, in order with the other workflows (see ../suite.cjs). It adds structural rules
// to the demo repository's `packages` projection, and takes them away again at its end, so the workflows after it see
// the repository as it was.
/* eslint-disable @typescript-eslint/no-require-imports -- VS Code loads extension tests with require() */
const assert = require('node:assert/strict')
const vscode = require('vscode')
const {until} = require('../helpers.cjs')

const {rulesPath, testsPath, rules, ruleTests, testsFile} = require('../rules-fixture.cjs')

module.exports = async function structuralRules({tests, rulesProblems}) {
  const root = vscode.workspace.workspaceFolders[0].uri
  const at = path => vscode.Uri.joinPath(root, ...path.split('/'))
  const write = (path, text) => vscode.workspace.fs.writeFile(at(path), Buffer.from(text))
  await write(rulesPath, rules)
  await write(testsPath, ruleTests)
  try {
    // The projection lists its Rules check (at its rules file), its rule tests' cases at their lines, and their coverage.
    const projection = await until('the rule tests in the Testing view', async () =>
      tests.items().find(item => item.id.endsWith('|projection:packages') && item.children.some(child => child.kind === 'coverage')),
    )
    // The defaults, then Rules at its file (then any step an earlier run reported), then the cases and coverage.
    const labels = projection.children.map(item => item.label)
    assert.deepEqual(labels.slice(0, 6), ['Definition valid', 'Extraction', 'Determinism', 'Scope', 'Renderer checks', 'Rules'])
    assert.deepEqual(
      projection.children
        .filter(item => item.kind !== 'check' || item.label === 'Rules')
        .map(item => [item.label, item.path ?? null, item.line ?? null]),
      [
        ['Rules', rulesPath, 1],
        ['web on billing is reported', testsPath, 4],
        ['the web app through the API conforms', testsPath, 10],
        ['Every rule fires and has a conforming witness', testsPath, null],
      ],
    )
    const ran = await tests.run({path: testsPath})
    assert.equal(
      ran['packages/case:.github/projections/packages/rules.test.yaml#web on billing is reported']?.state,
      'passed',
      JSON.stringify(ran),
    )
    assert.equal(ran['packages/case:.github/projections/packages/rules.test.yaml#the web app through the API conforms']?.state, 'passed')
    assert.equal(ran['packages/coverage:.github/projections/packages/rules.test.yaml']?.state, 'passed', JSON.stringify(ran))

    // A case that expects the wrong thing fails at its expectation, with what it expected and what the rule found.
    await write(
      testsPath,
      testsFile({
        'web-skips-billing': "{outcome: violation, violations: [{from: 'workspace:./packages/web', to: 'workspace:./packages/api'}]}",
      }),
    )
    const failing = await until('the wrong expectation failing', async () => {
      const outcome = (await tests.run({path: testsPath}))[
        'packages/case:.github/projections/packages/rules.test.yaml#the web app through the API conforms'
      ]
      return outcome?.state === 'failed' ? outcome : undefined
    })
    assert.equal(failing.messages[0].path, testsPath)
    assert.equal(failing.messages[0].line, 13)
    assert.deepEqual(JSON.parse(failing.messages[0].actual), {outcome: 'pass', violations: []})
    await write(testsPath, ruleTests)

    // The Rules check enforces them: a required rule's violation is an error at the code its evidence cites (the
    // dependency in the web app's package.json), an advisory rule's a warning, and the excepted one is no problem at all.
    const checked = await tests.run({projection: 'packages', checks: ['rules']})
    assert.equal(checked['packages/check:rules']?.state, 'failed', JSON.stringify(checked))
    const problems = () => rulesProblems().map(problem => [problem.path, problem.line, problem.severity, problem.code])
    assert.deepEqual(problems(), [
      ['packages/web/package.json', 7, 'error', 'packages/web-skips-billing'],
      ['packages/api/package.json', 7, 'warning', 'packages/auth-stays-leaf'],
    ])
    const shown = path =>
      vscode.languages
        .getDiagnostics(at(path))
        .filter(item => item.source === 'projections enforce')
        .map(item => [item.severity, item.range.start.line, item.code])
    assert.deepEqual(shown('packages/web/package.json'), [[vscode.DiagnosticSeverity.Error, 6, 'packages/web-skips-billing']])
    assert.deepEqual(shown('packages/api/package.json'), [[vscode.DiagnosticSeverity.Warning, 6, 'packages/auth-stays-leaf']])

    // Enforce Structural Rules says the same, and rules that don't load are an error where they are wrong.
    const enforced = await vscode.commands.executeCommand('projections.enforceRules', root)
    assert.equal(enforced.failed, true)
    assert.deepEqual(enforced.sentences, ['packages: 1 error, 1 advisory warning'])
    await write(rulesPath, 'format: projections.rules\nversion: 0\nrules: nope\n')
    const invalid = await vscode.commands.executeCommand('projections.enforceRules', root)
    assert.match(invalid.sentences[0], /couldn't be enforced/u)
    assert.deepEqual(
      problems().map(([path, line, severity, code]) => [path, line, severity, code]),
      [[rulesPath, 3, 'error', 'unenforceable-rules']],
    )
  } finally {
    await vscode.workspace.fs.delete(at(rulesPath))
    await vscode.workspace.fs.delete(at(testsPath))
  }
  await until('the rule tests gone', async () =>
    tests.items().find(item => item.id.endsWith('|projection:packages') && !item.children.some(child => child.label === 'Rules')),
  )
  await vscode.commands.executeCommand('projections.enforceRules', root)
  assert.deepEqual(rulesProblems(), [])
}

// Unit tests of the structural rules' findings as Problems, loaded from source with Node's type stripping; one test
// enforces a repository's rules through the real CLI: a passing projection, a violating one, an invalid rules file and
// an advisory-only violation, and lists and runs their rule tests.
import {test} from 'node:test'
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {existsSync} from 'node:fs'
import {mkdir, mkdtemp, rm, writeFile} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import path from 'node:path'
import {fileURLToPath} from 'node:url'
import {outcomes} from '../src/comparator-tests/outcomes.ts'
import {parseListing, parseResults, parseRulesFiles} from '../src/comparator-tests/parse.ts'
import {ruleTestsListPath, ruleTestsRunPath} from '../src/comparator-tests/wire.ts'
import {
  diagnosticsByFile,
  enforcementSentence,
  parseEnforcement,
  parseProblems,
  problemDiagnostic,
  stepProblems,
} from '../src/rules-problems-model.ts'
import {startRunner} from '../src/runner.ts'
import {finishedJob} from '../src/folder-model/requests.ts'

const noop = () => undefined
const cli = fileURLToPath(new URL(`../../../cli/dist/projections${process.platform === 'win32' ? '.exe' : ''}`, import.meta.url))

test("problems keep their file, line and rule; required rules' violations are errors, advisory ones warnings", () => {
  const problems = parseProblems([
    {rule: 'deps/ui-never-uses-db', level: 'error', message: '`ui` depends on `db`', location: {path: 'src/ui.ts', line: 3}},
    {rule: 'deps/small', level: 'warning', message: '`ui` is large', location: {path: '.github/projections/deps/rules.yaml', line: 12}},
    {rule: 'deps/complete', level: 'note', message: 'Inconclusive', location: {path: '.github/projections/deps/rules.yaml'}},
    {rule: 'deps/bad', level: 'fatal', message: 'x', location: {path: 'a'}},
    {rule: 'deps/outside', level: 'error', message: 'x', location: {path: '../a'}},
    {level: 'error', message: 'no rule', location: {path: 'a'}},
  ])
  assert.equal(problems.length, 3)
  assert.deepEqual(problems.map(problemDiagnostic), [
    {path: 'src/ui.ts', line: 2, column: 0, severity: 'error', message: '`ui` depends on `db`', code: 'deps/ui-never-uses-db'},
    {path: '.github/projections/deps/rules.yaml', line: 11, column: 0, severity: 'warning', message: '`ui` is large', code: 'deps/small'},
    // A problem with no line is at its file's start.
    {
      path: '.github/projections/deps/rules.yaml',
      line: 0,
      column: 0,
      severity: 'information',
      message: 'Inconclusive',
      code: 'deps/complete',
    },
  ])
  assert.deepEqual([...diagnosticsByFile(problems).keys()], ['src/ui.ts', '.github/projections/deps/rules.yaml'])
  // A check run's problems are its Rules and Rule tests steps'.
  assert.deepEqual(
    stepProblems([
      {id: 'extract', problems: [{rule: 'x', level: 'error', message: 'no', location: {path: 'a'}}]},
      {id: 'rules', problems: [{rule: 'deps/small', level: 'warning', message: 'large', location: {path: 'a', line: 1}}]},
      {id: 'rule-tests'},
    ]).map(problem => problem.rule),
    ['deps/small'],
  )
})

test("an enforcement says each projection's errors and advisory warnings apart, or why it couldn't be enforced", () => {
  const results = parseEnforcement({
    enforcement: 'fail',
    projections: [
      {projection: 'passing', rules: 'a/rules.yaml', enforcement: 'pass', problems: []},
      {
        projection: 'mixed',
        rules: 'b/rules.yaml',
        enforcement: 'fail',
        problems: [
          {rule: 'mixed/r', level: 'error', message: 'one', location: {path: 'b/rules.yaml', line: 4}},
          {rule: 'mixed/a', level: 'warning', message: 'two', location: {path: 'b/rules.yaml', line: 9}},
          {rule: 'mixed/a', level: 'warning', message: 'three', location: {path: 'b/rules.yaml', line: 9}},
        ],
      },
      {projection: 'broken', rules: 'c/rules.yaml', enforcement: 'fail', error: {message: 'c/rules.yaml is invalid'}, problems: []},
      {rules: 'no projection'},
    ],
  })
  assert.deepEqual(results.map(enforcementSentence), [
    'passing: the structural rules pass',
    'mixed: 1 error, 2 advisory warnings',
    "broken: the structural rules couldn't be enforced: c/rules.yaml is invalid",
  ])
  assert.throws(() => parseEnforcement({}), /unexpected shape/u)
})

/** A projection whose command extractor writes `extraction.json` from its folder. */
async function projection(root, id, extraction, rules, tests) {
  const folder = path.join(root, '.github/projections', id)
  await mkdir(folder, {recursive: true})
  await writeFile(
    path.join(folder, 'projection.json'),
    JSON.stringify({id, renderer: 'graph', extractor: {command: ['node', `.github/projections/${id}/extract.mjs`]}}),
  )
  await writeFile(path.join(folder, 'extract.mjs'), `process.stdout.write(${JSON.stringify(JSON.stringify(extraction))})\n`)
  await writeFile(path.join(folder, 'rules.yaml'), rules)
  if (tests) await writeFile(path.join(folder, 'rules.test.yaml'), tests)
}

const graph = entities => ({protocolVersion: 0, schema: 'graph/v0', entities, relationships: []})
const item = (id, label) => ({id, kind: 'item', label})
const rule = (id, enforcement, expression) =>
  [
    `  - id: ${id}`,
    `    description: ${id}.`,
    `    enforcement: ${enforcement}`,
    '    must:',
    '      select: {kind: item}',
    `      expression: ${expression}`,
    `      message: prose.code(item.id) + ' breaks ${id}'`,
  ].join('\n')
const rulesFile = (...rules) => ['format: projections.rules', 'version: 0', 'rules:', ...rules, ''].join('\n')

test(
  'the real backend enforces rules: a pass, a required violation, an invalid rules file and an advisory-only violation',
  {skip: !existsSync(cli)},
  async () => {
    const root = await mkdtemp(path.join(tmpdir(), 'projections-vscode-rules-'))
    try {
      await projection(root, 'passing', graph([item('a', 'A')]), rulesFile(rule('labelled', 'required', "item.label != ''")))
      await projection(
        root,
        'violating',
        graph([item('a', 'A'), item('legacy', 'Legacy')]),
        rulesFile(rule('no-legacy', 'required', "item.id != 'legacy'")),
        [
          'format: projections.rule-tests',
          'version: 0',
          'cases:',
          '  - name: legacy is reported',
          `    extraction: ${JSON.stringify(graph([item('legacy', 'Legacy')]))}`,
          '    expect:',
          '      no-legacy: {outcome: violation, violations: [{entity: legacy}]}',
          '  - name: others conform',
          `    extraction: ${JSON.stringify(graph([item('a', 'A')]))}`,
          '    expect:',
          '      no-legacy: {outcome: violation, violations: [{entity: a}]}',
          '',
        ].join('\n'),
      )
      await projection(root, 'invalid', graph([item('a', 'A')]), 'format: projections.rules\nversion: 0\nrules: nope\n')
      await projection(root, 'advisory', graph([item('big', 'Big')]), rulesFile(rule('small', 'advisory', "item.id != 'big'")))
      execFileSync('git', ['init', '--quiet'], {cwd: root})
      execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@example.com', 'add', '.'], {cwd: root})
      execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@example.com', 'commit', '--quiet', '-m', 'Start'], {cwd: root})
      const runner = await startRunner({executable: cli, repository: root, trust: true, log: noop})
      try {
        // Enforcing is a job, followed until it finishes.
        const job = await finishedJob(runner, '/api/enforce', {}, new AbortController().signal)
        assert.equal(job.status, 'completed')
        const results = new Map(parseEnforcement(job.enforcement).map(result => [result.projection, result]))
        assert.equal(results.get('passing').enforcement, 'pass')
        assert.deepEqual(results.get('passing').problems, [])
        assert.equal(results.get('violating').enforcement, 'fail')
        assert.deepEqual(results.get('violating').problems.map(problemDiagnostic), [
          {
            path: '.github/projections/violating/rules.yaml',
            line: 3,
            column: 0,
            severity: 'error',
            message: '`legacy` breaks no-legacy',
            code: 'violating/no-legacy',
          },
        ])
        // Rules that don't load can't be enforced: the notice says why, and Problems says where.
        assert.equal(results.get('invalid').enforcement, 'fail')
        assert.match(results.get('invalid').error, /is invalid/u)
        assert.equal(results.get('invalid').problems[0].rule, 'unenforceable-rules')
        assert.equal(results.get('invalid').problems[0].location.line, 3)
        // An advisory rule warns, and doesn't fail.
        assert.equal(results.get('advisory').enforcement, 'warn')
        assert.deepEqual(
          results.get('advisory').problems.map(problem => problemDiagnostic(problem).severity),
          ['warning'],
        )

        const listing = (await runner.request({method: 'GET', path: ruleTestsListPath})).body
        const files = parseListing(listing, 'rules')
        assert.deepEqual(
          files.map(file => [file.path, file.cases.map(entry => [entry.id, entry.location.line])]),
          [
            [
              '.github/projections/violating/rules.test.yaml',
              [
                ['legacy is reported', 4],
                ['others conform', 8],
              ],
            ],
          ],
        )
        assert.deepEqual([...parseRulesFiles(listing).keys()].toSorted(), ['advisory', 'invalid', 'passing', 'violating'])
        const ran = outcomes(parseResults((await runner.request({method: 'POST', path: ruleTestsRunPath, body: {}})).body))
        const cases = ran.get('.github/projections/violating/rules.test.yaml').cases
        assert.equal(cases.get('legacy is reported').status, 'passed')
        const failed = cases.get('others conform')
        assert.equal(failed.status, 'failed')
        assert.equal(failed.messages[0].location.line, 11)
        assert.deepEqual(JSON.parse(failed.messages[0].expected), {outcome: 'violation', violations: [{entity: 'a'}]})
        assert.deepEqual(JSON.parse(failed.messages[0].actual), {outcome: 'pass', violations: []})
        // Rule tests have no snapshots: updating them is refused.
        const update = await runner.request({method: 'POST', path: ruleTestsRunPath, body: {update: true}})
        assert.equal(update.status, 400)
      } finally {
        runner.stop()
        await runner.exited
      }
    } finally {
      await rm(root, {recursive: true, force: true})
    }
  },
)

// The demo repository's structural rules, for the smoke test's structural-rules workflow and the screenshots: rules for
// its `packages` projection and their tests. The working tree's web app depends on billing (a required rule's
// violation), the API on auth (an advisory rule's), and auth on shared, which its exception accepts.
/* eslint-disable @typescript-eslint/no-require-imports -- loaded by VS Code's extension host and by Node scripts */
const folder = '.github/projections/packages'
const rulesPath = `${folder}/rules.yaml`
const testsPath = `${folder}/rules.test.yaml`

const rules = `format: projections.rules
version: 0
rules:
  - id: web-skips-billing
    description: The web app reaches billing only through the API.
    enforcement: required
    never:
      select: {from: {name: '@demo/web'}, to: {name: '@demo/billing'}}
      reach: direct
  - id: auth-stays-leaf
    description: Nothing depends on auth directly yet.
    enforcement: advisory
    never:
      select: {to: {name: '@demo/auth'}}
      reach: direct
  - id: shared-through-api
    description: Only the API reads shared directly.
    enforcement: required
    never:
      select: {from: {not: {name: '@demo/api'}}, to: {name: '@demo/shared'}}
      reach: direct
    exceptions:
      - {from: 'workspace:./packages/auth', to: 'workspace:./packages/shared', reason: Auth predates the API.}
`

const workspace = name =>
  `{id: 'workspace:./packages/${name}', kind: package, label: '@demo/${name}', data: {name: '@demo/${name}', path: packages/${name}}}`
const dependency = (from, to) =>
  `{id: '${from}-${to}', kind: dependencies, from: 'workspace:./packages/${from}', to: 'workspace:./packages/${to}'}`
const extraction = (names, edges) =>
  `{protocolVersion: 0, schema: graph/v0, entities: [${names.map(workspace).join(', ')}], relationships: [${edges.map(([from, to]) => dependency(from, to)).join(', ')}]}`
const testCase = (name, names, edges, expect) =>
  `  - name: ${name}\n    extraction: ${extraction(names, edges)}\n    expect:\n${Object.entries(expect)
    .map(([rule, value]) => `      ${rule}: ${value}`)
    .join('\n')}\n`

const everyRule = {
  'web-skips-billing': 'pass',
  'auth-stays-leaf': 'pass',
  'shared-through-api': 'pass',
}
const pass = expect =>
  Object.fromEntries(Object.entries({...everyRule, ...expect}).map(([rule, value]) => [rule, value === 'pass' ? '{outcome: pass}' : value]))
const all = ['web', 'billing', 'api', 'auth', 'shared']
const conforming = [
  ['web', 'api'],
  ['api', 'billing'],
  ['api', 'shared'],
]
const testsFile = (second = {}) => `format: projections.rule-tests
version: 0
cases:
${testCase(
  'web on billing is reported',
  ['web', 'billing', 'api', 'auth', 'shared'],
  [
    ['web', 'billing'],
    ['web', 'api'],
    ['api', 'auth'],
    ['api', 'shared'],
    ['auth', 'shared'],
  ],
  pass({
    'web-skips-billing': "{outcome: violation, violations: [{from: 'workspace:./packages/web', to: 'workspace:./packages/billing'}]}",
    'auth-stays-leaf': "{outcome: violation, violations: [{from: 'workspace:./packages/api', to: 'workspace:./packages/auth'}]}",
    'shared-through-api': "{outcome: violation, violations: [{from: 'workspace:./packages/auth', to: 'workspace:./packages/shared'}]}",
  }),
)}${testCase('the web app through the API conforms', all, conforming, pass(second))}`
const tests = testsFile()

module.exports = {rulesPath, testsPath, rules, ruleTests: tests, testsFile}
